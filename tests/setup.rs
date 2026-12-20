//! `sc-bridge setup`'s broker test against an in-process broker.

mod support;

use std::time::Duration;

use sc_telemetry_bridge::setup::{BrokerTestError, test_broker};
use support::{free_port, start_broker, start_broker_with_auth};

const TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::test]
async fn connects_to_an_anonymous_broker() {
    let broker = start_broker();
    let port = broker.port();
    test_broker("127.0.0.1", port, None, None, "t1", TIMEOUT)
        .await
        .unwrap();
}

#[tokio::test]
async fn checks_the_credentials() {
    let broker = start_broker_with_auth(Some(("bridge", "s3cret")));
    let port = broker.port();
    test_broker(
        "127.0.0.1",
        port,
        Some("bridge"),
        Some("s3cret"),
        "t2",
        TIMEOUT,
    )
    .await
    .unwrap();
    // rumqttd drops the connection instead of answering CONNACK 5 as EMQX and Mosquitto do,
    // so only the failure itself is checked here.
    let wrong = test_broker(
        "127.0.0.1",
        port,
        Some("bridge"),
        Some("nope"),
        "t3",
        TIMEOUT,
    )
    .await;
    assert!(wrong.is_err());
}

#[tokio::test]
async fn reports_an_unreachable_broker() {
    let result = test_broker("127.0.0.1", free_port(), None, None, "t4", TIMEOUT).await;
    assert!(
        matches!(result, Err(BrokerTestError::Unreachable { .. })),
        "{result:?}"
    );
}
