//! Shared test fixtures: an in-process MQTT broker and an MQTT observer.

#![allow(dead_code)]

use std::{
    collections::HashMap,
    net::{SocketAddr, TcpListener},
    time::Duration,
};

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use tokio::sync::mpsc;

/// A free loopback port (bound and released).
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Starts an anonymous rumqttd broker on a free loopback port, in its own thread.
pub fn start_broker() -> SocketAddr {
    start_broker_with_auth(None)
}

/// Starts a rumqttd broker that accepts only this username and password, if given.
pub fn start_broker_with_auth(auth: Option<(&str, &str)>) -> SocketAddr {
    let addr: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let auth = auth.map(|(user, pass)| serde_json::json!({ user: pass }));
    let config: rumqttd::Config = serde_json::from_value(serde_json::json!({
        "id": 0,
        "router": {
            "id": 0,
            "max_connections": 100,
            "max_outgoing_packet_count": 1000,
            "max_segment_size": 10_485_760,
            "max_segment_count": 10
        },
        "v4": {
            "1": {
                "name": "v4-1",
                "listen": addr.to_string(),
                "next_connection_delay_ms": 1,
                "connections": {
                    "connection_timeout_ms": 60000,
                    "max_payload_size": 65536,
                    "max_inflight_count": 500,
                    "dynamic_filters": true,
                    "auth": auth
                }
            }
        }
    }))
    .expect("valid rumqttd config");
    std::thread::spawn(move || {
        let mut broker = rumqttd::Broker::new(config);
        broker.start().expect("broker runs");
    });
    // Wait for the listener.
    for _ in 0..100 {
        if std::net::TcpStream::connect(addr).is_ok() {
            return addr;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("broker did not start on {addr}");
}

/// A subscriber that records every message it sees.
pub struct Observer {
    pub client: AsyncClient,
    rx: mpsc::UnboundedReceiver<(String, String, bool)>,
    /// Last payload per topic.
    pub last: HashMap<String, String>,
    /// Every message, in order: (topic, payload, retained).
    pub log: Vec<(String, String, bool)>,
}

impl Observer {
    /// Connects to `broker` and subscribes to `filter`.
    pub async fn connect(broker: SocketAddr, filter: &str) -> Self {
        let mut options = MqttOptions::new(
            format!("observer-{}", free_port()),
            broker.ip().to_string(),
            broker.port(),
        );
        options.set_max_packet_size(1 << 20, 1 << 20);
        let (client, mut eventloop) = AsyncClient::new(options, 256);
        client.subscribe(filter, QoS::AtLeastOnce).await.unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                match eventloop.poll().await {
                    Ok(Event::Incoming(Packet::Publish(p))) => {
                        let payload = String::from_utf8_lossy(&p.payload).into_owned();
                        if tx.send((p.topic, payload, p.retain)).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                }
            }
        });
        Self {
            client,
            rx,
            last: HashMap::new(),
            log: Vec::new(),
        }
    }

    /// Records messages until `done` holds for the last payloads, or panics after `timeout`.
    pub async fn wait_until(
        &mut self,
        timeout: Duration,
        what: &str,
        done: impl Fn(&HashMap<String, String>) -> bool,
    ) {
        let deadline = tokio::time::Instant::now() + timeout;
        while !done(&self.last) {
            match tokio::time::timeout_at(deadline, self.rx.recv()).await {
                Ok(Some((topic, payload, retain))) => {
                    self.log.push((topic.clone(), payload.clone(), retain));
                    self.last.insert(topic, payload);
                }
                Ok(None) => panic!("observer stopped while waiting for {what}"),
                Err(tokio::time::error::Elapsed { .. }) => {
                    panic!("timed out waiting for {what}; last = {:#?}", self.last)
                }
            }
        }
    }

    /// Records messages until one arrives on `topic`; returns its payload and retain flag, or
    /// `None` after `timeout`.
    pub async fn next_message(&mut self, topic: &str, timeout: Duration) -> Option<(String, bool)> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            match tokio::time::timeout_at(deadline, self.rx.recv()).await {
                Ok(Some((t, payload, retain))) => {
                    self.log.push((t.clone(), payload.clone(), retain));
                    self.last.insert(t.clone(), payload.clone());
                    if t == topic {
                        return Some((payload, retain));
                    }
                }
                Ok(None) => panic!("observer stopped while waiting for {topic}"),
                Err(tokio::time::error::Elapsed { .. }) => return None,
            }
        }
    }

    /// The last payload of `topic`.
    pub fn get(&self, topic: &str) -> Option<&str> {
        self.last.get(topic).map(String::as_str)
    }
}
