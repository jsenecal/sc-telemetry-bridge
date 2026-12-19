//! Runs `sc-telemetry-mock` as a stand-in for the game, for trying `sc-bridge` without Star
//! Citizen running.
//!
//! ```text
//! cargo run --example mock_game              # passphrase "mock-passphrase", random port
//! SCB_GAME_ADDR=<printed addr> SCB_PASSPHRASE=mock-passphrase cargo run -- dump -n 3
//! ```

use std::time::Duration;

use sc_telemetry_mock::{MockServer, sample_frames};

#[tokio::main]
async fn main() {
    let passphrase = std::env::var("MOCK_PASSPHRASE").unwrap_or_else(|_| "mock-passphrase".into());
    let mock = MockServer::builder()
        .frames(sample_frames(1000))
        .interval(Duration::from_millis(50))
        .actions([
            ("v_toggle_landing_system", "vehicle"),
            ("v_lights", "vehicle"),
            ("v_toggle_all_doors", "vehicle"),
        ])
        .passphrase(passphrase)
        .start()
        .await;
    println!("mock game listening on {}", mock.addr());
    tokio::signal::ctrl_c().await.expect("ctrl-c handler");
}
