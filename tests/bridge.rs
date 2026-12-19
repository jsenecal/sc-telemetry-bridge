//! `sc-bridge run` end to end: mock game -> bridge -> in-process MQTT broker -> observer.

mod support;

use std::time::Duration;

use sc_telemetry_bridge::{
    bridge::{self, BridgeOptions},
    fields::select,
    game::Game,
    mqtt::MqttSettings,
};
use sc_telemetry_client::Passphrase;
use sc_telemetry_mock::{MockServer, sample_frames};
use support::{Observer, start_broker};
use tokio::sync::oneshot;

const PASSPHRASE: &str = "test-passphrase";
const TIMEOUT: Duration = Duration::from_secs(10);

fn settings(broker: std::net::SocketAddr) -> MqttSettings {
    MqttSettings {
        host: broker.ip().to_string(),
        port: broker.port(),
        username: None,
        password: None,
        client_id: format!("sc-bridge-test-{}", support::free_port()),
        base: "sc".into(),
    }
}

async fn mock_game() -> MockServer {
    MockServer::builder()
        .frames(sample_frames(10_000))
        .interval(Duration::from_millis(20))
        .actions([
            ("v_toggle_landing_system", "spaceship_movement"),
            ("v_lights", "lights_controller"),
        ])
        .passphrase(PASSPHRASE)
        .start()
        .await
}

fn options() -> BridgeOptions {
    BridgeOptions {
        fields: select(&[], &[]),
        min_interval: Duration::from_millis(50),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn publishes_status_state_and_actions_then_goes_offline() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "sc/#").await;

    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let bridge = tokio::spawn({
        let settings = settings(broker);
        let addr = mock.addr().to_string();
        async move {
            let mut game = Game::connect(&addr, Passphrase::parse(PASSPHRASE).unwrap());
            bridge::run(&mut game, &settings, options(), async {
                let _ = stop_rx.await;
            })
            .await
        }
    });

    observer
        .wait_until(TIMEOUT, "online status and heart rate", |last| {
            last.get("sc/bridge/status").map(String::as_str) == Some("online")
                && last
                    .get("sc/state/heart_rate")
                    .is_some_and(|v| v.parse::<f64>().is_ok())
        })
        .await;

    // Sample frames carry only actor vitals: vehicle fields are explicitly none.
    observer
        .wait_until(TIMEOUT, "shields none", |last| {
            last.contains_key("sc/state/shields")
        })
        .await;
    assert_eq!(observer.get("sc/state/shields"), Some("none"));
    // oxygen has limits, so an alert topic; sample frames have no oxygen reading.
    assert_eq!(observer.get("sc/alert/oxygen"), Some("none"));
    // Force feedback is excluded by default.
    assert!(!observer.last.keys().any(|t| t.starts_with("sc/state/ff_")));

    observer
        .wait_until(TIMEOUT, "action list", |last| {
            last.contains_key("sc/actions")
        })
        .await;
    let actions: serde_json::Value =
        serde_json::from_str(observer.get("sc/actions").unwrap()).unwrap();
    assert_eq!(actions.as_array().map(Vec::len), Some(2));
    assert!(
        actions
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["action"] == "v_lights"
                && a["category"] == "lights_controller"
                && a["holdable"] == false)
    );

    // Heart rate changes every frame (60 + index), but the rate limit caps the topic.
    let before = observer
        .log
        .iter()
        .filter(|(t, ..)| t == "sc/state/heart_rate")
        .count();
    tokio::time::sleep(Duration::from_millis(500)).await;
    observer
        .wait_until(Duration::from_secs(1), "more heart rate", |_| true)
        .await;

    stop_tx.send(()).unwrap();
    observer
        .wait_until(TIMEOUT, "offline status", |last| {
            last.get("sc/bridge/status").map(String::as_str) == Some("offline")
        })
        .await;
    bridge.await.unwrap().unwrap();

    let heart_rate = observer
        .log
        .iter()
        .filter(|(t, ..)| t == "sc/state/heart_rate")
        .count();
    // ~25 frames in 500 ms at 20 ms intervals; at most ~10 publishes at a 50 ms minimum interval.
    assert!(
        heart_rate - before <= 14,
        "{} publishes",
        heart_rate - before
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_passphrase_reports_auth_failed() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "sc/bridge/status").await;

    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let bridge = tokio::spawn({
        let settings = settings(broker);
        let addr = mock.addr().to_string();
        async move {
            let mut game = Game::connect(&addr, Passphrase::parse("wrong").unwrap());
            bridge::run(&mut game, &settings, options(), async {
                let _ = stop_rx.await;
            })
            .await
        }
    });

    observer
        .wait_until(TIMEOUT, "auth_failed status", |last| {
            last.get("sc/bridge/status").map(String::as_str) == Some("auth_failed")
        })
        .await;
    stop_tx.send(()).unwrap();
    bridge.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn game_offline_while_broker_is_up() {
    let broker = start_broker();
    let mut observer = Observer::connect(broker, "sc/#").await;

    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let bridge = tokio::spawn({
        let settings = settings(broker);
        // Nothing listens here.
        let addr = format!("127.0.0.1:{}", support::free_port());
        async move {
            let mut game = Game::connect(&addr, Passphrase::parse(PASSPHRASE).unwrap());
            bridge::run(&mut game, &settings, options(), async {
                let _ = stop_rx.await;
            })
            .await
        }
    });

    observer
        .wait_until(TIMEOUT, "game_offline status and empty actions", |last| {
            last.get("sc/bridge/status").map(String::as_str) == Some("game_offline")
                && last.get("sc/actions").map(String::as_str) == Some("[]")
        })
        .await;
    stop_tx.send(()).unwrap();
    bridge.await.unwrap().unwrap();
}
