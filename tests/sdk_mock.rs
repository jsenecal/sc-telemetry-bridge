//! Proves the SDK crates build and that the client talks to `sc-telemetry-mock`, the fake game
//! server we use instead of the real game in tests.

use std::time::Duration;

use sc_telemetry_client::{ConnectionStatus, Dial, Passphrase, channels, stream};
use sc_telemetry_mock::{MockServer, sample_frame_heart_rate, sample_frames};

const PASSPHRASE: &str = "test-passphrase";
const TIMEOUT: Duration = Duration::from_secs(5);

fn dial(mock: &MockServer, passphrase: &str) -> Dial {
    Dial {
        addr: mock.addr().to_string(),
        passphrase: Passphrase::parse(passphrase).expect("valid passphrase"),
        after_rejection: false,
        fast_until: None,
    }
}

#[tokio::test]
async fn streams_frames_from_mock() {
    let mock = MockServer::builder()
        .frames(sample_frames(50))
        .passphrase(PASSPHRASE)
        .start()
        .await;

    let (senders, mut receivers) = channels();
    let task = stream::spawn(dial(&mock, PASSPHRASE), senders);

    let frame = tokio::time::timeout(TIMEOUT, async {
        loop {
            receivers.frames.changed().await.expect("stream task alive");
            if let Some(frame) = receivers.frames.borrow_and_update().clone() {
                return frame;
            }
        }
    })
    .await
    .expect("a frame within the timeout");

    // Mock sample frames carry only actor vitals, with heart_rate = 60 + frame index.
    assert!(sample_frame_heart_rate(&frame).is_some_and(|hr| hr >= 60.0));
    assert_eq!(*receivers.status.borrow(), ConnectionStatus::Connected);
    task.abort();
}

#[tokio::test]
async fn wrong_passphrase_is_unauthenticated() {
    let mock = MockServer::builder()
        .frames(sample_frames(10))
        .passphrase(PASSPHRASE)
        .start()
        .await;

    let (senders, mut receivers) = channels();
    let task = stream::spawn(dial(&mock, "wrong-passphrase"), senders);

    tokio::time::timeout(TIMEOUT, async {
        while *receivers.status.borrow_and_update() != ConnectionStatus::Unauthenticated {
            receivers.status.changed().await.expect("stream task alive");
        }
    })
    .await
    .expect("status becomes Unauthenticated");
    task.abort();
}
