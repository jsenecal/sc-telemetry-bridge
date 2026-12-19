//! The bridge commands against `sc-telemetry-mock`.

use std::time::Duration;

use sc_telemetry_bridge::{
    Error,
    actions::{ActionsFormat, format_actions},
    dump::{DumpOptions, dump},
    game::Game,
};
use sc_telemetry_client::Passphrase;
use sc_telemetry_mock::{MockServer, sample_frames};

const PASSPHRASE: &str = "test-passphrase";
const TIMEOUT: Duration = Duration::from_secs(5);

fn passphrase(text: &str) -> Option<Passphrase> {
    Passphrase::parse(text).expect("valid passphrase")
}

async fn mock() -> MockServer {
    MockServer::builder()
        .frames(sample_frames(100))
        .actions([
            ("v_toggle_landing_system", "vehicle"),
            ("v_lights", "vehicle"),
        ])
        .passphrase(PASSPHRASE)
        .start()
        .await
}

#[tokio::test]
async fn dump_writes_requested_frame_count() {
    let mock = mock().await;
    let mut game = Game::connect(&mock.addr().to_string(), passphrase(PASSPHRASE));
    let mut out = Vec::new();
    let options = DumpOptions {
        count: Some(3),
        compact: true,
    };

    let written = tokio::time::timeout(TIMEOUT, dump(&mut game, &mut out, &options))
        .await
        .expect("dump finishes")
        .expect("dump succeeds");

    assert_eq!(written, 3);
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.lines().count(), 3);
    assert!(text.lines().all(|line| line.contains("heart_rate")));
}

#[tokio::test]
async fn dump_fails_on_wrong_passphrase() {
    let mock = mock().await;
    let mut game = Game::connect(&mock.addr().to_string(), passphrase("wrong"));
    let mut out = Vec::new();

    let result = tokio::time::timeout(TIMEOUT, dump(&mut game, &mut out, &DumpOptions::default()))
        .await
        .expect("dump finishes");

    assert!(matches!(result, Err(Error::AuthFailed)), "{result:?}");
    assert_eq!(out, b"");
}

#[tokio::test]
async fn dump_fails_without_passphrase() {
    let mock = mock().await;
    let mut game = Game::connect(&mock.addr().to_string(), None);

    let result = tokio::time::timeout(
        TIMEOUT,
        dump(&mut game, &mut Vec::new(), &DumpOptions::default()),
    )
    .await
    .expect("dump finishes");

    assert!(matches!(result, Err(Error::AuthFailed)), "{result:?}");
}

#[tokio::test]
async fn actions_lists_mock_allowlist() {
    let mock = mock().await;
    let mut game = Game::connect(&mock.addr().to_string(), passphrase(PASSPHRASE));

    let actions = game
        .wait_for_actions(TIMEOUT)
        .await
        .expect("actions arrive");

    let text = format_actions(&actions, ActionsFormat::Markdown);
    assert!(text.contains("| `v_lights` | vehicle |"));
    assert!(text.contains("| `v_toggle_landing_system` | vehicle |"));
}

#[tokio::test]
async fn actions_times_out_when_nothing_listens() {
    // Bind and drop a listener to get a loopback port with nothing on it.
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let mut game = Game::connect(&addr, passphrase(PASSPHRASE));

    let result = game.wait_for_actions(Duration::from_millis(500)).await;

    assert!(matches!(result, Err(Error::Timeout { .. })), "{result:?}");
}
