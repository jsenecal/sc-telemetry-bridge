//! The tracked contract, as retained topics.
//!
//! The game describes the contract the player tracks (title, giver, current objective, progress,
//! deadline) only once per revision; the SDK's [`ContractLatch`] keeps the last details between
//! frames. These values are not in the field catalog, so they are published as extra topics
//! next to the catalog fields: `<base>/state/contract_title` and so on. Each is `none` while no
//! contract is tracked, while the details of a new revision have not arrived yet, or when the
//! contract has no such value (no giver, no time limit).

use sc_telemetry_client::ContractLatch;
use sc_telemetry_proto::v1::ContractDetails;

/// The topic ids, in publishing order.
pub const IDS: [&str; 6] = [
    "contract_title",
    "contract_giver",
    "contract_objective",
    "contract_progress",
    "contract_ends_at",
    "contract_id",
];

/// The value of each of [`IDS`] for what `latch` keeps now.
#[must_use]
pub fn values(latch: &ContractLatch) -> [Option<String>; 6] {
    let details = latch
        .current()
        .filter(|kept| !kept.pending())
        .and_then(|kept| kept.details.as_deref());
    details.map_or_else(Default::default, describe)
}

fn describe(details: &ContractDetails) -> [Option<String>; 6] {
    let text = |s: &str| {
        let s = s.trim();
        (!s.is_empty()).then(|| s.to_owned())
    };
    [
        text(&details.title),
        text(&details.giver_name),
        details
            .current_objective
            .as_ref()
            .and_then(|o| text(&o.text)),
        (details.objectives_total > 0).then(|| {
            format!(
                "{}/{}",
                details.objectives_completed, details.objectives_total
            )
        }),
        details.ends_at_unix_ms.and_then(iso8601_utc),
        text(&details.contract_id),
    ]
}

/// `ms` since the Unix epoch as `YYYY-MM-DDTHH:MM:SSZ`, the form Home Assistant's timestamp
/// sensors take. `None` before 1970 or past year 9999.
#[must_use]
pub fn iso8601_utc(ms: i64) -> Option<String> {
    let secs = ms.div_euclid(1000);
    if !(0..=253_402_300_799).contains(&secs) {
        return None;
    }
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    ))
}

#[cfg(test)]
mod tests {
    use sc_telemetry_proto::v1::{
        ActorContract, ActorFrame, ActorState, ContractObjective, TelemetryStreamResponse,
    };

    use super::*;

    fn frame(revision: u32, details: Option<ContractDetails>) -> TelemetryStreamResponse {
        TelemetryStreamResponse {
            actor: Some(ActorFrame {
                state: Some(ActorState {
                    tracked_contract: Some(ActorContract { revision, details }),
                    ..ActorState::default()
                }),
                ..ActorFrame::default()
            }),
            ..TelemetryStreamResponse::default()
        }
    }

    fn delivery() -> ContractDetails {
        ContractDetails {
            contract_id: "delivery-01".into(),
            title: "Priority Delivery".into(),
            giver_name: String::new(),
            current_objective: Some(ContractObjective {
                text: "Deliver 4 boxes to Orison".into(),
            }),
            objectives_completed: 1,
            objectives_total: 3,
            ends_at_unix_ms: Some(1_798_675_200_000),
        }
    }

    #[test]
    fn formats_utc_timestamps() {
        assert_eq!(iso8601_utc(0).unwrap(), "1970-01-01T00:00:00Z");
        assert_eq!(
            iso8601_utc(1_798_675_200_000).unwrap(),
            "2026-12-31T00:00:00Z"
        );
        assert_eq!(
            iso8601_utc(951_782_400_000).unwrap(),
            "2000-02-29T00:00:00Z"
        );
        assert_eq!(
            iso8601_utc(1_709_210_096_789).unwrap(),
            "2024-02-29T12:34:56Z"
        );
        assert_eq!(iso8601_utc(-1), None);
    }

    #[test]
    fn describes_the_kept_contract() {
        let mut latch = ContractLatch::default();
        assert_eq!(values(&latch), <[Option<String>; 6]>::default());

        latch.absorb(&frame(4, Some(delivery())));
        // The details come once; the next frames carry the revision only.
        latch.absorb(&frame(4, None));
        let v = values(&latch);
        assert_eq!(v[0].as_deref(), Some("Priority Delivery"));
        assert_eq!(v[1], None, "no giver");
        assert_eq!(v[2].as_deref(), Some("Deliver 4 boxes to Orison"));
        assert_eq!(v[3].as_deref(), Some("1/3"));
        assert_eq!(v[4].as_deref(), Some("2026-12-31T00:00:00Z"));
        assert_eq!(v[5].as_deref(), Some("delivery-01"));

        // A new revision whose details have not arrived: nothing stale is shown.
        latch.absorb(&frame(5, None));
        assert_eq!(values(&latch), <[Option<String>; 6]>::default());

        // Untracked.
        latch.absorb(&TelemetryStreamResponse::default());
        assert_eq!(values(&latch), <[Option<String>; 6]>::default());
    }
}
