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
const SHIELDS: &str = "homeassistant/sensor/sc_bridge/shields/config";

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
        commands: false,
        discovery_prefix: Some("homeassistant".into()),
        refresh_rate: 0,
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

/// The real game lists about 190 actions: the retained list is well over rumqttc's default
/// 10 KiB packet limit, which once dropped the connection in a loop.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_action_list_is_published() {
    let broker = start_broker();
    let names: Vec<String> = (0..250)
        .map(|i| format!("v_some_long_action_name_{i:03}"))
        .collect();
    let mock = MockServer::builder()
        .frames(sample_frames(10_000))
        .interval(Duration::from_millis(20))
        .actions(names.iter().map(|n| (n.as_str(), "spaceship_movement")))
        .passphrase(PASSPHRASE)
        .start()
        .await;
    let mut observer = Observer::connect(broker, "sc/#").await;
    let (stop, handle) = spawn_bridge(broker, mock.addr().to_string(), false);
    observer
        .wait_until(TIMEOUT, "long action list", |last| {
            last.get("sc/actions").is_some_and(|a| a.len() > 10 * 1024)
        })
        .await;
    let actions: serde_json::Value =
        serde_json::from_str(observer.get("sc/actions").unwrap()).unwrap();
    assert_eq!(actions.as_array().map(Vec::len), Some(250));
    stop.send(()).unwrap();
    handle.await.unwrap().unwrap();
}

/// With the refresh on, a value that never changes is still republished: a display that dropped
/// it from the retained burst on connect gets it again within one pass.
#[tokio::test(flavor = "multi_thread")]
async fn unchanged_values_are_republished_slowly() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "sc/state/shields").await;
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let settings = settings(broker);
    let addr = mock.addr().to_string();
    let handle = tokio::spawn(async move {
        let mut game = Game::connect(&addr, Passphrase::parse(PASSPHRASE).unwrap());
        let options = BridgeOptions {
            refresh_rate: 1000,
            ..options()
        };
        bridge::run(&mut game, &settings, options, async {
            let _ = stop_rx.await;
        })
        .await
    });
    // Sample frames carry no shield reading, so the value stays "none" throughout.
    for n in 1..=3 {
        let message = observer.next_message("sc/state/shields", TIMEOUT).await;
        assert_eq!(
            message.map(|(payload, _)| payload).as_deref(),
            Some("none"),
            "shields message {n}"
        );
    }
    stop_tx.send(()).unwrap();
    handle.await.unwrap().unwrap();
}

/// Starts a bridge with commands on or off; returns the stop sender and the join handle.
fn spawn_bridge(
    broker: std::net::SocketAddr,
    game_addr: String,
    commands: bool,
) -> (
    oneshot::Sender<()>,
    tokio::task::JoinHandle<Result<(), sc_telemetry_bridge::Error>>,
) {
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let settings = settings(broker);
    let handle = tokio::spawn(async move {
        let mut game = Game::connect(&game_addr, Passphrase::parse(PASSPHRASE).unwrap());
        let options = BridgeOptions {
            commands,
            ..options()
        };
        bridge::run(&mut game, &settings, options, async {
            let _ = stop_rx.await;
        })
        .await
    });
    (stop_tx, handle)
}

async fn send(observer: &Observer, payload: &str, retain: bool) {
    observer
        .client
        .publish("sc/cmd/trigger", rumqttc::QoS::AtLeastOnce, retain, payload)
        .await
        .unwrap();
}

async fn wait_ready(observer: &mut Observer) {
    observer
        .wait_until(TIMEOUT, "online and actions", |last| {
            last.get("sc/bridge/status").map(String::as_str) == Some("online")
                && last
                    .get("sc/actions")
                    .is_some_and(|a| a.contains("v_lights"))
        })
        .await;
    // Give the bridge a moment to subscribe to the command topic after connecting.
    tokio::time::sleep(Duration::from_millis(200)).await;
}

async fn next_result(observer: &mut Observer) -> Option<serde_json::Value> {
    let (payload, retained) = observer
        .next_message("sc/cmd/result", Duration::from_secs(3))
        .await?;
    assert!(!retained, "results are not retained");
    Some(serde_json::from_str(&payload).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_reach_the_game_and_report_results() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "sc/#").await;
    let (stop, bridge) = spawn_bridge(broker, mock.addr().to_string(), true);
    wait_ready(&mut observer).await;

    send(
        &observer,
        r#"{"action":"v_lights","source":"test/lights"}"#,
        false,
    )
    .await;
    let result = next_result(&mut observer).await.expect("a result");
    assert_eq!(result["status"], "OK", "{result}");
    assert_eq!(result["action"], "v_lights");
    assert_eq!(result["source"], "test/lights");
    let calls = mock.wait_for_trigger_calls(1, TIMEOUT).await;
    assert_eq!(calls, vec!["v_lights".to_owned()]);

    // Same action again within 200 ms: refused locally, the game never sees it.
    send(
        &observer,
        r#"{"action":"v_lights","source":"test/lights"}"#,
        false,
    )
    .await;
    let result = next_result(&mut observer).await.expect("a result");
    assert_eq!(result["status"], "RATE_LIMITED", "{result}");

    // Not in the game's list.
    send(
        &observer,
        r#"{"action":"v_self_destruct","source":"test/x","confirmed":true}"#,
        false,
    )
    .await;
    let result = next_result(&mut observer).await.expect("a result");
    assert_eq!(result["status"], "REJECTED", "{result}");

    // No source.
    send(&observer, r#"{"action":"v_toggle_landing_system"}"#, false).await;
    let result = next_result(&mut observer).await.expect("a result");
    assert_eq!(result["status"], "REJECTED", "{result}");

    assert_eq!(mock.counters().trigger_calls, vec!["v_lights".to_owned()]);
    stop.send(()).unwrap();
    bridge.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_are_ignored_unless_enabled() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "sc/#").await;
    let (stop, bridge) = spawn_bridge(broker, mock.addr().to_string(), false);
    wait_ready(&mut observer).await;

    send(
        &observer,
        r#"{"action":"v_lights","source":"test/lights"}"#,
        false,
    )
    .await;
    assert_eq!(next_result(&mut observer).await, None);
    assert_eq!(mock.counters().trigger_calls, Vec::<String>::new());
    stop.send(()).unwrap();
    bridge.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn retained_commands_never_fire_on_subscribe() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "sc/#").await;
    // A stale retained command sits on the broker before the bridge starts (or reconnects).
    send(
        &observer,
        r#"{"action":"v_toggle_landing_system","source":"test/gear"}"#,
        true,
    )
    .await;

    let (stop, bridge) = spawn_bridge(broker, mock.addr().to_string(), true);
    let result = next_result(&mut observer).await.expect("a result");
    assert_eq!(result["status"], "REJECTED", "{result}");
    assert!(result["message"].as_str().unwrap().contains("retained"));
    wait_ready(&mut observer).await;
    assert_eq!(mock.counters().trigger_calls, Vec::<String>::new());

    send(&observer, "", true).await; // clear it
    stop.send(()).unwrap();
    bridge.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn home_assistant_discovery_and_birth_republish() {
    let broker = start_broker();
    let mock = mock_game().await;
    let mut observer = Observer::connect(broker, "homeassistant/#").await;
    let (stop, bridge) = spawn_bridge(broker, mock.addr().to_string(), false);

    observer
        .wait_until(TIMEOUT, "shields discovery config", |last| {
            last.contains_key(SHIELDS)
        })
        .await;
    let config: serde_json::Value = serde_json::from_str(observer.get(SHIELDS).unwrap()).unwrap();
    assert_eq!(config["state_topic"], "sc/state/shields");
    assert_eq!(config["availability_topic"], "sc/bridge/status");
    observer
        .wait_until(TIMEOUT, "bridge status config", |last| {
            last.contains_key("homeassistant/sensor/sc_bridge/bridge_status/config")
        })
        .await;
    // Give the bridge a moment to subscribe to the birth topic.
    tokio::time::sleep(Duration::from_millis(200)).await;

    // Home Assistant restarts and announces itself: the bridge sends the configs again.
    observer
        .client
        .publish(
            "homeassistant/status",
            rumqttc::QoS::AtLeastOnce,
            false,
            "online",
        )
        .await
        .unwrap();
    let again = observer.next_message(SHIELDS, TIMEOUT).await;
    assert!(again.is_some(), "discovery republished after HA birth");

    stop.send(()).unwrap();
    bridge.await.unwrap().unwrap();
}
