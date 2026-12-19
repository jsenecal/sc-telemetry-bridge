//! Player commands from MQTT (`<base>/cmd/trigger`) to `TriggerGameAction`.
//!
//! Star Citizen Developer Terms: a game action may only follow a deliberate player input (a
//! physical or touch button). The bridge never triggers anything on its own: this module only
//! forwards commands that arrive on the command topic, and checks each one first:
//!
//! - valid JSON with a non-empty `source` (which button or device), so every action is traceable;
//! - not replayed from a retained message (the broker re-delivers retained messages, flagged,
//!   on every subscribe, so a stale command would fire again after each restart or reconnect);
//! - the action is in the game's own `ListTriggerableActions` list;
//! - `hold_ms` only for holdable actions, at most 10 s;
//! - the destructive actions StarDeck guards with hold-to-confirm need `"confirmed": true`;
//! - the same action at most once per 200 ms (the game rate-limits it anyway).
//!
//! Every command is logged and answered on `<base>/cmd/result`.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use sc_telemetry_proto::v1::{TriggerGameActionStatus, TriggerableAction};
use serde::{Deserialize, Serialize};

/// Longest hold the game accepts.
pub const MAX_HOLD_MS: u32 = 10_000;

/// Minimum time between two commands for the same action (the game's own limit).
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// Actions StarDeck only fires after a deliberate 1.5 s hold (`hold_to_confirm` in its
/// `assets.toml`). Commands for them must carry `"confirmed": true`.
pub const CONFIRM_ACTIONS: &[&str] = &[
    "v_eject",
    "v_emergency_exit",
    "v_jettison_volatile_cargo",
    "v_self_destruct",
];

const MAX_SOURCE_LEN: usize = 64;

/// A command as published on `<base>/cmd/trigger`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// The game action name, from the game's action list.
    pub action: String,
    /// Hold the action this long (holdable actions only). Absent or 0: a press.
    #[serde(default)]
    pub hold_ms: Option<u32>,
    /// Which button or device sent it, e.g. `cyd-cockpit/gear`. Required.
    pub source: String,
    /// Required for [`CONFIRM_ACTIONS`]: the input already made the player confirm.
    #[serde(default)]
    pub confirmed: bool,
}

/// The answer published on `<base>/cmd/result`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandResult {
    /// The action, if the command was readable.
    pub action: Option<String>,
    /// The source, if the command was readable.
    pub source: Option<String>,
    /// `OK`, a game status (`UNKNOWN_ACTION`, `MAP_INACTIVE`, `RATE_LIMITED`, `FAILED`,
    /// `HOLD_NOT_ALLOWED`, `FILTERED`), or a bridge status (`REJECTED`, `GAME_OFFLINE`, `ERROR`).
    pub status: String,
    /// Details for a person reading the log.
    pub message: String,
}

impl CommandResult {
    /// A command the bridge refused before sending it to the game.
    #[must_use]
    pub fn rejected(command: Option<&Command>, message: impl Into<String>) -> Self {
        Self::with_status(command, "REJECTED", message)
    }

    /// A result with any status.
    #[must_use]
    pub fn with_status(
        command: Option<&Command>,
        status: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            action: command.map(|c| c.action.clone()),
            source: command.map(|c| c.source.clone()),
            status: status.to_owned(),
            message: message.into(),
        }
    }

    /// The game's answer to a trigger.
    #[must_use]
    pub fn from_game(command: &Command, status: TriggerGameActionStatus) -> Self {
        let name = status.as_str_name();
        let status = name
            .strip_prefix("TRIGGER_GAME_ACTION_STATUS_")
            .unwrap_or(name);
        let message = match status {
            "OK" => "triggered",
            "UNKNOWN_ACTION" => "the game does not know this action",
            "MAP_INACTIVE" => "the action's input map is not active right now",
            "RATE_LIMITED" => "triggered too recently, or a hold is still pending",
            "HOLD_NOT_ALLOWED" => "this action cannot be held",
            "FILTERED" => "the game is blocking actions right now (menu, cutscene, incapacitated)",
            _ => "the game could not trigger the action",
        };
        Self::with_status(Some(command), status, message)
    }
}

/// Parses and checks a command against the game's action list.
///
/// # Errors
///
/// A [`CommandResult`] with status `REJECTED` that says why.
pub fn validate(
    payload: &[u8],
    retained: bool,
    actions: Option<&[TriggerableAction]>,
) -> Result<Command, CommandResult> {
    if retained {
        return Err(CommandResult::rejected(
            None,
            "retained commands are ignored; publish commands with retain=false",
        ));
    }
    let command: Command = serde_json::from_slice(payload)
        .map_err(|error| CommandResult::rejected(None, format!("invalid command JSON: {error}")))?;
    let c = Some(&command);

    let source = command.source.trim();
    if source.is_empty() || source.len() > MAX_SOURCE_LEN {
        return Err(CommandResult::rejected(
            c,
            format!("`source` must name the button or device (1 to {MAX_SOURCE_LEN} characters)"),
        ));
    }
    let Some(actions) = actions else {
        return Err(CommandResult::with_status(
            c,
            "GAME_OFFLINE",
            "no game session, or the game has not sent its action list yet",
        ));
    };
    let Some(action) = actions.iter().find(|a| a.action_name == command.action) else {
        return Err(CommandResult::rejected(
            c,
            "not in the game's list of triggerable actions",
        ));
    };
    match command.hold_ms {
        Some(ms) if ms > 0 && !action.holdable => {
            return Err(CommandResult::rejected(c, "this action is not holdable"));
        }
        Some(ms) if ms > MAX_HOLD_MS => {
            return Err(CommandResult::rejected(
                c,
                format!("hold_ms is at most {MAX_HOLD_MS}"),
            ));
        }
        _ => {}
    }
    if CONFIRM_ACTIONS.contains(&command.action.as_str()) && !command.confirmed {
        return Err(CommandResult::rejected(
            c,
            "destructive action: the input must make the player confirm (e.g. a 1.5 s hold) and send \"confirmed\": true",
        ));
    }
    Ok(command)
}

/// Remembers when each action was last sent, to enforce [`DEBOUNCE`].
#[derive(Debug, Default)]
pub struct Debouncer {
    last: HashMap<String, Instant>,
}

impl Debouncer {
    /// Whether `action` may be sent at `now`; records it if so.
    pub fn allow(&mut self, action: &str, now: Instant) -> bool {
        if self
            .last
            .get(action)
            .is_some_and(|at| now.duration_since(*at) < DEBOUNCE)
        {
            return false;
        }
        self.last.insert(action.to_owned(), now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions() -> Vec<TriggerableAction> {
        [
            ("v_toggle_landing_system", false),
            ("v_self_destruct", false),
            ("v_ifcs_boost", true),
        ]
        .into_iter()
        .map(|(name, holdable)| TriggerableAction {
            action_name: name.into(),
            category: "test".into(),
            holdable,
        })
        .collect()
    }

    fn check(json: &str) -> Result<Command, CommandResult> {
        validate(json.as_bytes(), false, Some(&actions()))
    }

    fn rejection(json: &str) -> String {
        let result = check(json).expect_err("rejected");
        format!("{}: {}", result.status, result.message)
    }

    #[test]
    fn accepts_a_button_press() {
        let command = check(r#"{"action":"v_toggle_landing_system","source":"cyd/gear"}"#).unwrap();
        assert_eq!(command.action, "v_toggle_landing_system");
        assert_eq!(command.hold_ms, None);
    }

    #[test]
    fn accepts_a_hold_on_a_holdable_action() {
        let command =
            check(r#"{"action":"v_ifcs_boost","hold_ms":1500,"source":"cyd/boost"}"#).unwrap();
        assert_eq!(command.hold_ms, Some(1500));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(rejection("not json").starts_with("REJECTED: invalid command JSON"));
        assert!(rejection(r#"{"action":"v_toggle_landing_system"}"#).contains("source"));
        assert!(
            rejection(r#"{"action":"v_toggle_landing_system","source":"  "}"#).contains("source")
        );
        assert!(
            rejection(r#"{"action":"v_toggle_landing_system","source":"x","extra":1}"#)
                .contains("unknown field")
        );
    }

    #[test]
    fn rejects_actions_the_game_did_not_list() {
        assert!(
            rejection(r#"{"action":"v_unlisted","source":"x"}"#).contains("not in the game's list")
        );
    }

    #[test]
    fn hold_rules() {
        assert!(
            rejection(r#"{"action":"v_toggle_landing_system","hold_ms":500,"source":"x"}"#)
                .contains("not holdable")
        );
        assert!(
            rejection(r#"{"action":"v_ifcs_boost","hold_ms":10001,"source":"x"}"#)
                .contains("at most")
        );
        // hold_ms 0 is a press, allowed on anything.
        assert!(check(r#"{"action":"v_toggle_landing_system","hold_ms":0,"source":"x"}"#).is_ok());
    }

    #[test]
    fn destructive_actions_need_confirmation() {
        assert!(rejection(r#"{"action":"v_self_destruct","source":"x"}"#).contains("destructive"));
        assert!(check(r#"{"action":"v_self_destruct","source":"x","confirmed":true}"#).is_ok());
    }

    #[test]
    fn retained_and_offline() {
        let json = br#"{"action":"v_toggle_landing_system","source":"x"}"#;
        let retained = validate(json, true, Some(&actions())).unwrap_err();
        assert!(retained.message.contains("retained"));
        let offline = validate(json, false, None).unwrap_err();
        assert_eq!(offline.status, "GAME_OFFLINE");
    }

    #[test]
    fn game_statuses() {
        let command = check(r#"{"action":"v_toggle_landing_system","source":"x"}"#).unwrap();
        let ok = CommandResult::from_game(&command, TriggerGameActionStatus::Ok);
        assert_eq!(ok.status, "OK");
        let filtered = CommandResult::from_game(&command, TriggerGameActionStatus::Filtered);
        assert_eq!(filtered.status, "FILTERED");
        assert_eq!(filtered.source.as_deref(), Some("x"));
    }

    #[test]
    fn debounce() {
        let mut debouncer = Debouncer::default();
        let start = Instant::now();
        assert!(debouncer.allow("a", start));
        assert!(!debouncer.allow("a", start + Duration::from_millis(100)));
        assert!(debouncer.allow("b", start + Duration::from_millis(100)));
        assert!(debouncer.allow("a", start + DEBOUNCE));
    }
}
