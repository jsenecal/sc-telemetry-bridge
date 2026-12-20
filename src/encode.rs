//! Turns a catalog field's value into an MQTT payload.
//!
//! The rules mirror the formatter of `sc-field-catalog` (and so the Telemetry Viewer and StarDeck),
//! but produce machine-readable payloads instead of display text:
//!
//! - numbers are in the unit shown (after `transform`), rounded to the field's `precision`, with
//!   no unit suffix and no thousands separators;
//! - booleans are `ON` / `OFF`; IFCS availability tri-states are `ON` / `OFF` / `NOT_INSTALLED`;
//! - enums are the proto member name without its prefix (`DEPLOYED`);
//! - strings are trimmed text.
//!
//! "No reading" is [`Payload::None`], never zero: a field absent from the frame, a `sentinel`
//! value, a zero with a `zero_sentinel`, an empty string, an unknown or `UNSPECIFIED` enum.

use sc_field_catalog::{FieldDef, Value};

/// The literal payload published for [`Payload::None`].
pub const NONE_PAYLOAD: &str = "none";

/// An encoded field value.
#[derive(Debug, Clone, PartialEq)]
pub enum Payload {
    /// No reading.
    None,
    /// A number in the unit shown, with the text published for it.
    Number {
        /// The value used for change detection and alert levels.
        value: f64,
        /// The published text, rounded to the field's precision.
        text: String,
    },
    /// Symbolic text: `ON`/`OFF`, an enum name or a string.
    Text(String),
}

impl Payload {
    /// The MQTT payload.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::None => NONE_PAYLOAD,
            Self::Number { text, .. } | Self::Text(text) => text,
        }
    }

    /// The numeric value, if this is a number.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number { value, .. } => Some(*value),
            _ => None,
        }
    }
}

/// Encodes what `def` read from a frame (`None` when the frame has no data for it).
#[must_use]
pub fn encode(def: &FieldDef, value: Option<Value<'_>>) -> Payload {
    let Some(value) = value else {
        return Payload::None;
    };
    match value {
        Value::F32(v) => number(def, f64::from(v)),
        Value::I32(v) => number(def, f64::from(v)),
        Value::U32(v) => number(def, f64::from(v)),
        // aUEC balances beyond 2^53 are not a concern.
        #[allow(clippy::cast_precision_loss)]
        Value::I64(v) => number(def, v as f64),
        // A gauge without a maximum holds no reading: the game leaves body temperature empty
        // (0 of 0) in some situations, and 0 degrees would read as critical.
        Value::Gauge { max, .. } if max <= 0.0 => Payload::None,
        Value::Gauge { current, .. } => number(def, f64::from(current)),
        Value::Bool(v) => Payload::Text(on_off(v).to_owned()),
        Value::Availability { enabled, active } => Payload::Text(
            if enabled {
                on_off(active)
            } else {
                "NOT_INSTALLED"
            }
            .to_owned(),
        ),
        Value::Str(v) => {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                Payload::None
            } else {
                Payload::Text(trimmed.to_owned())
            }
        }
        Value::Enum { ordinal, name } => match name {
            _ if ordinal == 0 && def.zero_sentinel.is_some() => Payload::None,
            None | Some("UNSPECIFIED") => Payload::None,
            Some(name) => Payload::Text(name.to_owned()),
        },
    }
}

fn on_off(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}

fn number(def: &FieldDef, raw: f64) -> Payload {
    if raw == 0.0 && def.zero_sentinel.is_some() {
        return Payload::None;
    }
    if let Some(sentinel) = def.sentinel {
        if sentinel.also_non_finite && !raw.is_finite() {
            return Payload::None;
        }
        if sentinel.abs_ge.is_some_and(|limit| raw.abs() >= limit) {
            return Payload::None;
        }
    }
    if !raw.is_finite() {
        return Payload::None;
    }

    let mut value = raw * def.transform.map_or(1.0, |t| t.multiply);
    if def.deadband.is_some_and(|band| value.abs() < band) {
        value = 0.0;
    }
    let precision = usize::from(def.precision.unwrap_or(0));
    let mut text = format!("{value:.precision$}");
    if text.starts_with('-') && text[1..].chars().all(|c| c == '0' || c == '.') {
        text.remove(0); // no "-0"
    }
    let value = text.parse().unwrap_or(value);
    Payload::Number { value, text }
}

/// The smallest change of a numeric field worth publishing: the field's `deadband`, else one
/// step of its precision.
#[must_use]
pub fn change_threshold(def: &FieldDef) -> f64 {
    def.deadband
        .unwrap_or_else(|| 10f64.powi(-i32::from(def.precision.unwrap_or(0))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_field_catalog::field;

    fn def(id: &str) -> &'static FieldDef {
        field(id).unwrap_or_else(|| panic!("{id} is in the catalog"))
    }

    fn text(id: &str, value: Value<'_>) -> String {
        encode(def(id), Some(value)).as_str().to_owned()
    }

    #[test]
    fn ratios_are_percent_at_catalog_precision() {
        assert_eq!(text("shields", Value::F32(0.8765)), "88");
        assert_eq!(text("hull", Value::F32(1.0)), "100");
    }

    #[test]
    fn a_gauge_without_a_maximum_is_no_reading() {
        let empty = encode(
            def("body_temp"),
            Some(Value::Gauge {
                current: 0.0,
                max: 0.0,
            }),
        );
        assert_eq!(empty.as_str(), "none");
        assert_eq!(
            text(
                "body_temp",
                Value::Gauge {
                    current: 36.9,
                    max: 45.0
                }
            ),
            "36.9"
        );
    }

    #[test]
    fn transform_and_precision() {
        // speed: m/s * 3.6, one decimal.
        assert_eq!(text("speed", Value::F32(100.0)), "360.0");
        assert_eq!(
            encode(def("speed"), Some(Value::F32(100.0))).number(),
            Some(360.0)
        );
    }

    #[test]
    fn deadband_snaps_to_zero_without_negative_zero() {
        // vsi: deadband 0.05, one decimal.
        assert_eq!(text("vsi", Value::F32(-0.04)), "0.0");
        assert_eq!(text("vsi", Value::F32(-0.01)), "0.0");
        assert_eq!(text("vsi", Value::F32(-2.0)), "-2.0");
    }

    #[test]
    fn sentinels_are_none() {
        assert_eq!(encode(def("alt"), Some(Value::F32(2e6))), Payload::None);
        assert_eq!(
            encode(def("vsi"), Some(Value::F32(f32::NAN))),
            Payload::None
        );
    }

    #[test]
    fn zero_sentinels_are_none() {
        assert_eq!(encode(def("uec"), Some(Value::I64(0))), Payload::None);
        assert_eq!(text("uec", Value::I64(1_234_567)), "1234567");
        assert_eq!(
            encode(def("veh_name"), Some(Value::Str("  "))),
            Payload::None
        );
        assert_eq!(
            encode(
                def("qt_state"),
                Some(Value::Enum {
                    ordinal: 0,
                    name: Some("UNSPECIFIED")
                })
            ),
            Payload::None
        );
    }

    #[test]
    fn absent_is_none_not_zero() {
        assert_eq!(encode(def("shields"), None), Payload::None);
        assert_eq!(Payload::None.as_str(), "none");
    }

    #[test]
    fn symbolic_values() {
        assert_eq!(text("lights", Value::Bool(true)), "ON");
        assert_eq!(text("lights", Value::Bool(false)), "OFF");
        assert_eq!(
            text(
                "gear",
                Value::Enum {
                    ordinal: 3,
                    name: Some("DEPLOYED")
                }
            ),
            "DEPLOYED"
        );
        assert_eq!(
            encode(
                def("gear"),
                Some(Value::Enum {
                    ordinal: 99,
                    name: None
                })
            ),
            Payload::None
        );
        assert_eq!(
            text(
                "ifcs_esp",
                Value::Availability {
                    enabled: false,
                    active: true
                }
            ),
            "NOT_INSTALLED"
        );
        assert_eq!(
            text("veh_name", Value::Str(" Cutlass Black ")),
            "Cutlass Black"
        );
    }

    #[test]
    fn change_thresholds() {
        assert!((change_threshold(def("vsi")) - 0.05).abs() < 1e-12);
        assert!((change_threshold(def("speed")) - 0.1).abs() < 1e-12);
        assert!((change_threshold(def("shields")) - 1.0).abs() < 1e-12);
    }
}
