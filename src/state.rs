//! The state model: turns 20 Hz frames into the few MQTT updates worth sending.
//!
//! Each selected catalog field is one retained topic (`<base>/state/<id>`), and each field with
//! limits also gets an alert topic (`<base>/alert/<id>`). [`Tracker::update`] compares a frame
//! with what was last published and returns only the changes:
//!
//! - text values publish on any change;
//! - numbers publish once they moved by the field's deadband, or one step of its precision;
//! - each topic publishes at most once per `min_interval`. A change held back by the rate limit
//!   is not lost: it is published by a later call (the next frame, or a timer tick that passes
//!   the last frame again), because the comparison is always against the published value;
//! - without a game session every topic becomes `none`, so nothing shows stale values.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use sc_field_catalog::FieldDef;
use sc_telemetry_proto::v1::TelemetryStreamResponse;

use crate::{
    alerts,
    encode::{NONE_PAYLOAD, Payload, change_threshold, encode},
};

/// Which topic an update is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// `<base>/state/<field id>`.
    State(&'static str),
    /// `<base>/alert/<field id>`.
    Alert(&'static str),
}

impl Key {
    /// The topic under `base`.
    #[must_use]
    pub fn topic(&self, base: &str) -> String {
        match self {
            Self::State(id) => format!("{base}/state/{id}"),
            Self::Alert(id) => format!("{base}/alert/{id}"),
        }
    }
}

/// One payload to publish (retained).
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    /// The topic.
    pub key: Key,
    /// The payload.
    pub payload: String,
}

#[derive(Debug, Default)]
struct Slot {
    published: Option<Published>,
    at: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq)]
enum Published {
    Number(f64, String),
    Text(String),
}

impl Published {
    fn text(&self) -> &str {
        match self {
            Self::Number(_, text) | Self::Text(text) => text,
        }
    }
}

/// Tracks what was published for each topic.
#[derive(Debug)]
pub struct Tracker {
    fields: Vec<&'static FieldDef>,
    min_interval: Duration,
    slots: HashMap<Key, Slot>,
}

impl Tracker {
    /// A tracker for `fields`, publishing each topic at most once per `min_interval`.
    #[must_use]
    pub fn new(fields: Vec<&'static FieldDef>, min_interval: Duration) -> Self {
        Self {
            fields,
            min_interval,
            slots: HashMap::new(),
        }
    }

    /// The tracked fields.
    #[must_use]
    pub fn fields(&self) -> &[&'static FieldDef] {
        &self.fields
    }

    /// The updates to publish for `frame` (`None`: no game session) at time `now`.
    pub fn update(&mut self, frame: Option<&TelemetryStreamResponse>, now: Instant) -> Vec<Update> {
        let mut updates = Vec::new();
        for &def in &self.fields {
            let payload = encode(def, frame.and_then(|f| def.read(f)));

            if alerts::has_limits(def) {
                let level = payload
                    .number()
                    .map_or(NONE_PAYLOAD, |v| alerts::level(def, v).as_str());
                let candidate = Published::Text(level.to_owned());
                let slot = self.slots.entry(Key::Alert(def.id)).or_default();
                if let Some(update) = consider(
                    slot,
                    Key::Alert(def.id),
                    candidate,
                    0.0,
                    now,
                    self.min_interval,
                ) {
                    updates.push(update);
                }
            }

            let candidate = match payload {
                Payload::Number { value, text } => Published::Number(value, text),
                other => Published::Text(other.as_str().to_owned()),
            };
            let slot = self.slots.entry(Key::State(def.id)).or_default();
            if let Some(update) = consider(
                slot,
                Key::State(def.id),
                candidate,
                change_threshold(def),
                now,
                self.min_interval,
            ) {
                updates.push(update);
            }
        }
        updates
    }

    /// Tracks a value that is not a catalog field (game state, menu, mode) under
    /// `<base>/state/<id>`, with the same change and rate rules as text fields. `None` publishes
    /// `none`.
    pub fn update_extra(
        &mut self,
        id: &'static str,
        value: Option<&str>,
        now: Instant,
    ) -> Option<Update> {
        let candidate = Published::Text(value.unwrap_or(NONE_PAYLOAD).to_owned());
        let slot = self.slots.entry(Key::State(id)).or_default();
        consider(slot, Key::State(id), candidate, 0.0, now, self.min_interval)
    }

    /// Everything published so far, for republishing after an MQTT reconnect.
    #[must_use]
    pub fn snapshot(&self) -> Vec<Update> {
        let mut updates: Vec<Update> = self
            .slots
            .iter()
            .filter_map(|(key, slot)| {
                slot.published.as_ref().map(|p| Update {
                    key: *key,
                    payload: p.text().to_owned(),
                })
            })
            .collect();
        updates.sort_by_key(|u| u.key.topic(""));
        updates
    }
}

fn consider(
    slot: &mut Slot,
    key: Key,
    candidate: Published,
    threshold: f64,
    now: Instant,
    min_interval: Duration,
) -> Option<Update> {
    let changed = match (&slot.published, &candidate) {
        (None, _) => true,
        (Some(Published::Number(old, _)), Published::Number(new, _)) => {
            (new - old).abs() >= threshold - f64::EPSILON * threshold.abs().max(1.0)
        }
        (Some(old), new) => old.text() != new.text(),
    };
    if !changed {
        return None;
    }
    if slot
        .at
        .is_some_and(|at| now.duration_since(at) < min_interval)
    {
        return None;
    }
    let payload = candidate.text().to_owned();
    slot.published = Some(candidate);
    slot.at = Some(now);
    Some(Update { key, payload })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_field_catalog::field;
    use sc_telemetry_proto::v1::{VehicleFrame, VehicleState};

    const INTERVAL: Duration = Duration::from_millis(250);

    fn frame(shields: Option<f32>) -> TelemetryStreamResponse {
        TelemetryStreamResponse {
            vehicle: Some(VehicleFrame {
                state: Some(VehicleState {
                    health: Some(0.9),
                    shields: shields.map(|level| sc_telemetry_proto::v1::VehicleShields {
                        level,
                        faces: Vec::new(),
                    }),
                    ..Default::default()
                }),
            }),
            ..Default::default()
        }
    }

    fn tracker() -> Tracker {
        Tracker::new(
            vec![
                field("shields").unwrap(),
                field("hull").unwrap(),
                field("oxygen").unwrap(),
            ],
            INTERVAL,
        )
    }

    fn payload_of(updates: &[Update], key: Key) -> Option<&str> {
        updates
            .iter()
            .find(|u| u.key == key)
            .map(|u| u.payload.as_str())
    }

    #[test]
    fn first_update_publishes_everything() {
        let mut t = tracker();
        let updates = t.update(Some(&frame(Some(0.5))), Instant::now());
        assert_eq!(payload_of(&updates, Key::State("shields")), Some("50"));
        assert_eq!(payload_of(&updates, Key::State("hull")), Some("90"));
        // No actor in the frame: oxygen and its alert are none, not zero.
        assert_eq!(payload_of(&updates, Key::State("oxygen")), Some("none"));
        assert_eq!(payload_of(&updates, Key::Alert("oxygen")), Some("none"));
        // shields has no limits, so no alert topic.
        assert_eq!(payload_of(&updates, Key::Alert("shields")), None);
    }

    #[test]
    fn unchanged_and_sub_threshold_values_are_quiet() {
        let mut t = tracker();
        let start = Instant::now();
        t.update(Some(&frame(Some(0.5))), start);
        let later = start + Duration::from_secs(1);
        assert_eq!(t.update(Some(&frame(Some(0.5))), later).len(), 0);
        // 50.4% rounds to "50": below one step of precision 0.
        assert_eq!(t.update(Some(&frame(Some(0.504))), later).len(), 0);
        let updates = t.update(Some(&frame(Some(0.51))), later);
        assert_eq!(payload_of(&updates, Key::State("shields")), Some("51"));
    }

    #[test]
    fn rate_limit_defers_but_does_not_lose_changes() {
        let mut t = tracker();
        let start = Instant::now();
        t.update(Some(&frame(Some(0.5))), start);
        let soon = start + Duration::from_millis(100);
        assert_eq!(t.update(Some(&frame(Some(0.2))), soon).len(), 0);
        // Same frame again after the interval (as the timer tick does): now it goes out.
        let later = start + INTERVAL;
        let updates = t.update(Some(&frame(Some(0.2))), later);
        assert_eq!(payload_of(&updates, Key::State("shields")), Some("20"));
    }

    #[test]
    fn losing_the_session_publishes_none() {
        let mut t = tracker();
        let start = Instant::now();
        t.update(Some(&frame(Some(0.5))), start);
        let updates = t.update(None, start + Duration::from_secs(1));
        assert_eq!(payload_of(&updates, Key::State("shields")), Some("none"));
        assert_eq!(payload_of(&updates, Key::State("hull")), Some("none"));
    }

    #[test]
    fn sub_frame_disappearing_publishes_none() {
        let mut t = tracker();
        let start = Instant::now();
        t.update(Some(&frame(Some(0.5))), start);
        let updates = t.update(Some(&frame(None)), start + Duration::from_secs(1));
        assert_eq!(payload_of(&updates, Key::State("shields")), Some("none"));
        assert_eq!(payload_of(&updates, Key::State("hull")), None);
    }

    #[test]
    fn snapshot_returns_last_published() {
        let mut t = tracker();
        t.update(Some(&frame(Some(0.5))), Instant::now());
        let snapshot = t.snapshot();
        assert_eq!(payload_of(&snapshot, Key::State("shields")), Some("50"));
        assert_eq!(snapshot.len(), 4); // shields, hull, oxygen, oxygen alert
    }

    #[test]
    fn extras_publish_on_change() {
        let mut t = tracker();
        let start = Instant::now();
        let first = t.update_extra("game_state", Some("IN_GAME"), start);
        assert_eq!(first.map(|u| u.payload), Some("IN_GAME".to_owned()));
        assert_eq!(
            t.update_extra("game_state", Some("IN_GAME"), start + INTERVAL),
            None
        );
        let gone = t.update_extra("game_state", None, start + INTERVAL);
        assert_eq!(gone.map(|u| u.payload), Some("none".to_owned()));
    }

    #[test]
    fn topics() {
        assert_eq!(Key::State("gear").topic("sc"), "sc/state/gear");
        assert_eq!(Key::Alert("oxygen").topic("sc"), "sc/alert/oxygen");
    }
}
