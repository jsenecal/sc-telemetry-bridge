//! Alert levels derived from the catalog's `low` / `high` limits.
//!
//! A field with limits (fuel, oxygen, health, body temperature, radiation, ...) gets a second
//! topic carrying `normal`, `warning`, `danger` or `critical`. That is the state lamp automations
//! want, so Home Assistant does not have to re-implement CIG's thresholds. `low` trips at or below
//! a limit, `high` at or above, both in the unit shown.

use std::fmt;

use sc_field_catalog::{FieldDef, Limits};

/// How far a value is past its limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertLevel {
    /// Inside all limits.
    Normal,
    /// Past the warning limit.
    Warning,
    /// Past the danger limit.
    Danger,
    /// Past the critical limit.
    Critical,
}

impl AlertLevel {
    /// The payload published for this level.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Warning => "warning",
            Self::Danger => "danger",
            Self::Critical => "critical",
        }
    }
}

impl fmt::Display for AlertLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether `def` has any limit, and so an alert topic.
#[must_use]
pub fn has_limits(def: &FieldDef) -> bool {
    !def.low.is_empty() || !def.high.is_empty()
}

/// The alert level of `value` (in the unit shown) against `def`'s limits.
#[must_use]
pub fn level(def: &FieldDef, value: f64) -> AlertLevel {
    let low = tripped(&def.low, |limit| value <= limit);
    let high = tripped(&def.high, |limit| value >= limit);
    low.max(high)
}

fn tripped(limits: &Limits, past: impl Fn(f64) -> bool) -> AlertLevel {
    [
        (limits.critical, AlertLevel::Critical),
        (limits.danger, AlertLevel::Danger),
        (limits.warning, AlertLevel::Warning),
    ]
    .into_iter()
    .find(|(limit, _)| limit.is_some_and(&past))
    .map_or(AlertLevel::Normal, |(_, level)| level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_field_catalog::field;

    #[test]
    fn low_limits() {
        // oxygen: low warning 50, danger 25, critical 10 (percent).
        let def = field("oxygen").unwrap();
        assert!(has_limits(def));
        assert_eq!(level(def, 80.0), AlertLevel::Normal);
        assert_eq!(level(def, 50.0), AlertLevel::Warning);
        assert_eq!(level(def, 25.0), AlertLevel::Danger);
        assert_eq!(level(def, 3.0), AlertLevel::Critical);
    }

    #[test]
    fn low_and_high_limits() {
        // body_temp: low 35.5/35/34, high 38/39/40.
        let def = field("body_temp").unwrap();
        assert_eq!(level(def, 37.0), AlertLevel::Normal);
        assert_eq!(level(def, 35.2), AlertLevel::Warning);
        assert_eq!(level(def, 39.5), AlertLevel::Danger);
        assert_eq!(level(def, 41.0), AlertLevel::Critical);
    }

    #[test]
    fn fields_without_limits() {
        assert!(!has_limits(field("shields").unwrap()));
    }
}
