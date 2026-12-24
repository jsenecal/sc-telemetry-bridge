//! `sc-bridge run`: the game stream in, MQTT out.
//!
//! One loop owns the state: it reacts to game frames, game connection status, the action list,
//! MQTT (re)connects and a 100 ms tick that flushes values held back by the rate limit. Every
//! state topic is retained, so a new subscriber gets the current state at once; after an MQTT
//! reconnect the bridge republishes everything it last published.

use std::{
    future::Future,
    time::{Duration, Instant},
};

use rumqttc::{AsyncClient, QoS};
use sc_field_catalog::FieldDef;
use sc_telemetry_client::{ConnectionStatus, ContractLatch};
use sc_telemetry_proto::v1::{GameState, TelemetryStreamResponse, TriggerableAction};
use serde::Serialize;

use crate::{
    Error,
    commands::{CommandResult, Debouncer, validate},
    contract, discovery,
    game::{Game, StatusLog},
    mqtt::{self, MqttEvent, MqttSettings},
    refresh::Refresher,
    state::{Tracker, Update},
    status::BridgeStatus,
};

/// How often values held back by the rate limit are re-checked.
const TICK: Duration = Duration::from_millis(100);

/// What the bridge publishes.
#[derive(Debug, Clone)]
pub struct BridgeOptions {
    /// Catalog fields to publish.
    pub fields: Vec<&'static FieldDef>,
    /// Minimum time between two publishes of one topic.
    pub min_interval: Duration,
    /// Accept player commands on `<base>/cmd/trigger`.
    pub commands: bool,
    /// Home Assistant discovery prefix, or `None` to skip discovery.
    pub discovery_prefix: Option<String>,
    /// Retained state republished per second, walking through every topic in turn so a client
    /// that missed part of the retained burst catches up within one pass; 0 turns it off.
    pub refresh_rate: u32,
}

/// One entry of the retained `<base>/actions` list.
#[derive(Debug, Serialize)]
struct ActionJson<'a> {
    action: &'a str,
    category: &'a str,
    holdable: bool,
}

/// One message on `<base>/events` (not retained).
#[derive(Debug, Serialize)]
struct EventJson<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
}

struct Bridge {
    base: String,
    client: AsyncClient,
    tracker: Tracker,
    connected: bool,
    status: Option<BridgeStatus>,
    dropped: u64,
    debouncer: Debouncer,
    refresher: Refresher,
}

fn publish_result(client: &AsyncClient, base: &str, result: &CommandResult) {
    let level_ok = result.status == "OK";
    if level_ok {
        tracing::info!(action = ?result.action, source = ?result.source, "command: {}", result.message);
    } else {
        tracing::warn!(action = ?result.action, source = ?result.source, status = result.status, "command: {}", result.message);
    }
    if let Ok(json) = serde_json::to_vec(result) {
        let _ = client.try_publish(format!("{base}/cmd/result"), QoS::AtLeastOnce, false, json);
    }
}

impl Bridge {
    fn command_topic(&self) -> String {
        format!("{}/cmd/trigger", self.base)
    }

    /// Checks a command and, if it passes, triggers it in a separate task so a slow game answer
    /// (up to 5 s) never stalls telemetry.
    fn handle_command(&mut self, game: &Game, payload: &[u8], retain: bool) {
        let actions = game.rx.actions.borrow().clone();
        let command = match validate(payload, retain, actions.as_deref()) {
            Ok(command) => command,
            Err(result) => return publish_result(&self.client, &self.base, &result),
        };
        if !self.debouncer.allow(&command.action, Instant::now()) {
            let result = CommandResult::with_status(
                Some(&command),
                "RATE_LIMITED",
                "the same action was sent less than 200 ms ago",
            );
            return publish_result(&self.client, &self.base, &result);
        }
        let Some(link) = game.rx.channel.borrow().clone() else {
            let result =
                CommandResult::with_status(Some(&command), "GAME_OFFLINE", "no game session");
            return publish_result(&self.client, &self.base, &result);
        };
        tracing::info!(action = command.action, source = command.source, hold_ms = ?command.hold_ms, "triggering game action");
        let client = self.client.clone();
        let base = self.base.clone();
        tokio::spawn(async move {
            let hold = command.hold_ms.filter(|ms| *ms > 0);
            let result = match sc_telemetry_client::trigger_game_action(
                &link,
                &command.action,
                hold,
            )
            .await
            {
                Ok(status) => CommandResult::from_game(&command, status),
                Err(error) => {
                    CommandResult::with_status(Some(&command), "ERROR", error.to_string())
                }
            };
            publish_result(&client, &base, &result);
        });
    }

    fn publish(&mut self, topic: String, payload: impl Into<Vec<u8>>, qos: QoS, retain: bool) {
        if !self.connected {
            // Nothing queues while offline: the reconnect republishes the full state.
            return;
        }
        if let Err(error) = self.client.try_publish(topic, qos, retain, payload) {
            self.dropped += 1;
            if self.dropped.is_power_of_two() {
                tracing::warn!(%error, dropped = self.dropped, "MQTT publish queue full, dropping");
            }
        }
    }

    fn publish_discovery(&mut self, prefix: &str, fields: &[&'static FieldDef]) {
        let messages = discovery::messages(&self.base, prefix, fields);
        tracing::info!(
            prefix,
            configs = messages.len(),
            "publishing Home Assistant discovery"
        );
        for message in messages {
            let payload = message.payload.map(String::into_bytes).unwrap_or_default();
            self.publish(message.topic, payload, QoS::AtLeastOnce, true);
        }
    }

    fn publish_updates(&mut self, updates: Vec<Update>) {
        for update in updates {
            let topic = update.key.topic(&self.base);
            self.publish(topic, update.payload, QoS::AtMostOnce, true);
        }
    }

    fn publish_status(&mut self, status: BridgeStatus, force: bool) {
        if !force && self.status == Some(status) {
            return;
        }
        self.status = Some(status);
        self.publish(
            mqtt::status_topic(&self.base),
            status.as_str(),
            QoS::AtLeastOnce,
            true,
        );
    }

    fn publish_actions(&mut self, actions: Option<&[TriggerableAction]>) {
        let list: Vec<ActionJson<'_>> = actions
            .unwrap_or_default()
            .iter()
            .map(|a| ActionJson {
                action: &a.action_name,
                category: &a.category,
                holdable: a.holdable,
            })
            .collect();
        let json = serde_json::to_vec(&list).unwrap_or_else(|_| b"[]".to_vec());
        self.publish(
            format!("{}/actions", self.base),
            json,
            QoS::AtLeastOnce,
            true,
        );
    }

    fn publish_events(&mut self, frame: &TelemetryStreamResponse) {
        let Some(events) = frame.events.as_ref() else {
            return;
        };
        for event in &events.events {
            let name = event.r#type().as_str_name();
            let kind = name.strip_prefix("GAME_EVENT_TYPE_").unwrap_or(name);
            if let Ok(json) = serde_json::to_vec(&EventJson { kind }) {
                self.publish(
                    format!("{}/events", self.base),
                    json,
                    QoS::AtLeastOnce,
                    false,
                );
            }
        }
    }

    /// Republishes the next few entries of the state (the bridge status counts as one), at the
    /// refresher's pace.
    fn refresh(&mut self, game: &Game, elapsed: Duration) {
        if !self.connected || !self.refresher.enabled() {
            return;
        }
        let snapshot = self.tracker.snapshot();
        let indices = self.refresher.take(snapshot.len() + 1, elapsed);
        let mut updates = Vec::with_capacity(indices.len());
        for i in indices {
            if let Some(update) = snapshot.get(i) {
                updates.push(update.clone());
            } else {
                let status = BridgeStatus::from(&*game.rx.status.borrow());
                self.publish_status(status, true);
            }
        }
        self.publish_updates(updates);
    }

    fn update_state(&mut self, frame: Option<&TelemetryStreamResponse>, latch: &ContractLatch) {
        let now = Instant::now();
        let mut updates = self.tracker.update(frame, now);
        let game = frame.and_then(|f| f.game.as_ref());
        let state = game.and_then(|g| match g.state() {
            GameState::Unspecified => None,
            state => Some(state.as_str_name().trim_start_matches("GAME_STATE_")),
        });
        let menu = game.map(|g| if g.menu_open { "ON" } else { "OFF" });
        let mode = game.map(|g| g.game_mode.trim()).filter(|m| !m.is_empty());
        updates.extend(self.tracker.update_extra("game_state", state, now));
        updates.extend(self.tracker.update_extra("game_menu_open", menu, now));
        updates.extend(self.tracker.update_extra("game_mode", mode, now));
        for (id, value) in contract::IDS.into_iter().zip(contract::values(latch)) {
            updates.extend(self.tracker.update_extra(id, value.as_deref(), now));
        }
        self.publish_updates(updates);
    }
}

/// Runs the bridge until `shutdown` completes, then marks it offline and disconnects.
///
/// Game and broker outages are not errors: the bridge reports them on the status topic and keeps
/// retrying. An auth failure (wrong passphrase) is reported as `auth_failed`; the bridge keeps
/// running so the status stays visible, and needs a restart with the new passphrase.
///
/// # Errors
///
/// Only [`Error::TaskStopped`], if the game stream task dies.
pub async fn run(
    game: &mut Game,
    settings: &MqttSettings,
    options: BridgeOptions,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let (client, mut events, eventloop) = mqtt::connect(settings);
    let mut bridge = Bridge {
        base: settings.base.clone(),
        client,
        tracker: Tracker::new(options.fields.clone(), options.min_interval),
        connected: false,
        status: None,
        dropped: 0,
        debouncer: Debouncer::default(),
        refresher: Refresher::new(options.refresh_rate),
    };
    if options.commands {
        tracing::info!(topic = bridge.command_topic(), "player commands enabled");
    }
    let addr = game.addr().to_owned();
    let mut status_log = StatusLog::default();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tokio::pin!(shutdown);
    game.rx.status.mark_changed();

    let result = loop {
        tokio::select! {
            () = &mut shutdown => break Ok(()),

            Some(event) = events.recv() => match event {
                MqttEvent::Connected => {
                    bridge.connected = true;
                    if let Some(prefix) = options.discovery_prefix.as_deref() {
                        bridge.publish_discovery(prefix, &options.fields);
                        let _ = bridge.client.try_subscribe(format!("{prefix}/status"), QoS::AtLeastOnce);
                    }
                    let status = BridgeStatus::from(&*game.rx.status.borrow());
                    bridge.publish_status(status, true);
                    let actions = game.rx.actions.borrow().clone();
                    bridge.publish_actions(actions.as_deref());
                    let snapshot = bridge.tracker.snapshot();
                    bridge.publish_updates(snapshot);
                    if options.commands {
                        // clean_session: subscriptions do not survive a reconnect.
                        let _ = bridge.client.try_subscribe(bridge.command_topic(), QoS::AtLeastOnce);
                    }
                }
                MqttEvent::Disconnected(_) => bridge.connected = false,
                MqttEvent::Message { topic, payload, retain } => {
                    if options.commands && topic == bridge.command_topic() {
                        bridge.handle_command(game, &payload, retain);
                    } else if let Some(prefix) = options.discovery_prefix.as_deref() {
                        // Home Assistant's birth message: it (re)started, so resend everything.
                        if topic == format!("{prefix}/status") && payload == b"online" && !retain {
                            bridge.publish_discovery(prefix, &options.fields);
                            let status = BridgeStatus::from(&*game.rx.status.borrow());
                            bridge.publish_status(status, true);
                            let snapshot = bridge.tracker.snapshot();
                            bridge.publish_updates(snapshot);
                        }
                    }
                }
            },

            changed = game.rx.status.changed() => {
                if changed.is_err() {
                    break Err(Error::TaskStopped);
                }
                let status = game.rx.status.borrow_and_update().clone();
                status_log.log(&addr, &status);
                bridge.publish_status(BridgeStatus::from(&status), false);
                if status == ConnectionStatus::Unauthenticated {
                    tracing::error!(
                        "the bridge keeps running with status auth_failed; restart it after fixing SCB_PASSPHRASE"
                    );
                }
            }

            changed = game.rx.frames.changed() => {
                if changed.is_err() {
                    break Err(Error::TaskStopped);
                }
                let frame = game.rx.frames.borrow_and_update().clone();
                if let Some(frame) = frame.as_ref() {
                    bridge.publish_events(frame);
                }
                let latch = game.rx.contract.borrow().clone();
                bridge.update_state(frame.as_ref(), &latch);
            }

            changed = game.rx.actions.changed() => {
                if changed.is_err() {
                    break Err(Error::TaskStopped);
                }
                let actions = game.rx.actions.borrow_and_update().clone();
                bridge.publish_actions(actions.as_deref());
            }

            _ = tick.tick() => {
                let frame = game.rx.frames.borrow().clone();
                let latch = game.rx.contract.borrow().clone();
                bridge.update_state(frame.as_ref(), &latch);
                bridge.refresh(game, TICK);
            }
        }
    };

    // Clean exit: the last will only fires on an unclean disconnect, so say it ourselves.
    bridge.publish_status(BridgeStatus::Offline, true);
    let _ = bridge.client.disconnect().await;
    let _ = tokio::time::timeout(Duration::from_secs(3), eventloop).await;
    result
}
