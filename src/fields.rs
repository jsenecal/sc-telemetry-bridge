//! Which catalog fields the bridge publishes.
//!
//! Default: every `sc-field-catalog` field except force feedback (`ff_*`, up to 20 Hz of haptics)
//! and the game performance debug block (only sent while the game's debug display info is on).
//! Patterns are field ids, with an optional trailing `*` for a prefix.

use sc_field_catalog::{FIELDS, FieldDef};

/// Excluded unless a pattern in the include list names them.
pub const DEFAULT_EXCLUDE: &[&str] = &[
    "ff_*",
    "fps",
    "frame_ms",
    "main_ms",
    "render_ms",
    "gpu_ms",
    "vram",
    "ping",
    "packet_loss",
    "server_fps",
];

/// Splits a comma-separated pattern list, as given in `SCB_FIELDS_INCLUDE` / `SCB_FIELDS_EXCLUDE`.
#[must_use]
pub fn parse_patterns(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

fn matches(pattern: &str, id: &str) -> bool {
    pattern
        .strip_suffix('*')
        .map_or(pattern == id, |prefix| id.starts_with(prefix))
}

/// The fields to publish: the catalog minus [`DEFAULT_EXCLUDE`] and `exclude`, plus anything in
/// `include` (which wins over both).
#[must_use]
pub fn select(include: &[String], exclude: &[String]) -> Vec<&'static FieldDef> {
    FIELDS
        .iter()
        .filter(|def| {
            let included = include.iter().any(|p| matches(p, def.id));
            let excluded = DEFAULT_EXCLUDE.iter().any(|p| matches(p, def.id))
                || exclude.iter().any(|p| matches(p, def.id));
            included || !excluded
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(defs: &[&FieldDef]) -> Vec<&'static str> {
        defs.iter().map(|d| d.id).collect()
    }

    #[test]
    fn default_drops_force_feedback_and_debug() {
        let selected = ids(&select(&[], &[]));
        assert!(selected.contains(&"shields"));
        assert!(selected.contains(&"gear"));
        assert!(!selected.iter().any(|id| id.starts_with("ff_")));
        assert!(!selected.contains(&"fps"));
        assert!(selected.len() > 100, "{}", selected.len());
    }

    #[test]
    fn include_wins_and_exclude_prefixes() {
        let selected = ids(&select(
            &parse_patterns("fps, ff_gunfire"),
            &parse_patterns("wpn_*,uec"),
        ));
        assert!(selected.contains(&"fps"));
        assert!(selected.contains(&"ff_gunfire"));
        assert!(!selected.contains(&"ff_stick_shaker"));
        assert!(!selected.iter().any(|id| id.starts_with("wpn_")));
        assert!(!selected.contains(&"uec"));
    }

    #[test]
    fn patterns_parse() {
        assert_eq!(parse_patterns(" a, ,b* ,"), vec!["a", "b*"]);
        assert_eq!(parse_patterns("").len(), 0);
    }
}
