//! `sc-bridge actions`: list the game actions this client may trigger.

use std::fmt::Write;

use sc_telemetry_proto::v1::TriggerableAction;

/// Output format for [`format_actions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum ActionsFormat {
    /// Aligned columns for the terminal.
    #[default]
    Table,
    /// A Markdown table, for `docs/actions.md`.
    Markdown,
}

/// Formats the actions sorted by category, then name.
#[must_use]
pub fn format_actions(actions: &[TriggerableAction], format: ActionsFormat) -> String {
    let mut sorted: Vec<&TriggerableAction> = actions.iter().collect();
    sorted.sort_by(|a, b| {
        (a.category.as_str(), a.action_name.as_str())
            .cmp(&(b.category.as_str(), b.action_name.as_str()))
    });

    let mut out = String::new();
    match format {
        ActionsFormat::Table => {
            let name_width = sorted
                .iter()
                .map(|a| a.action_name.len())
                .max()
                .unwrap_or(0)
                .max("ACTION".len());
            let category_width = sorted
                .iter()
                .map(|a| a.category.len())
                .max()
                .unwrap_or(0)
                .max("CATEGORY".len());
            let _ = writeln!(
                out,
                "{:<name_width$}  {:<category_width$}  HOLDABLE",
                "ACTION", "CATEGORY"
            );
            for action in sorted {
                let _ = writeln!(
                    out,
                    "{:<name_width$}  {:<category_width$}  {}",
                    action.action_name,
                    action.category,
                    if action.holdable { "yes" } else { "no" }
                );
            }
        }
        ActionsFormat::Markdown => {
            out.push_str("| Action | Category | Holdable |\n|---|---|---|\n");
            for action in sorted {
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {} |",
                    action.action_name,
                    action.category,
                    if action.holdable { "yes" } else { "no" }
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(name: &str, category: &str, holdable: bool) -> TriggerableAction {
        TriggerableAction {
            action_name: name.into(),
            category: category.into(),
            holdable,
        }
    }

    fn sample() -> Vec<TriggerableAction> {
        vec![
            action("v_toggle_landing_system", "vehicle", false),
            action("v_lights", "vehicle", false),
            action("v_ifcs_toggle_vector_decoupling", "flight", true),
        ]
    }

    #[test]
    fn table_is_sorted_and_aligned() {
        let text = format_actions(&sample(), ActionsFormat::Table);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("ACTION"));
        assert!(lines[1].starts_with("v_ifcs_toggle_vector_decoupling  flight"));
        assert!(lines[1].ends_with("yes"));
        assert!(lines[2].starts_with("v_lights "));
        assert!(lines[3].starts_with("v_toggle_landing_system "));
        let category_column = lines[0].find("CATEGORY").unwrap();
        assert!(
            lines
                .iter()
                .skip(1)
                .all(|l| l[category_column..].starts_with(|c: char| c.is_alphabetic()))
        );
    }

    #[test]
    fn markdown_table() {
        let text = format_actions(&sample(), ActionsFormat::Markdown);
        assert_eq!(
            text,
            "| Action | Category | Holdable |\n|---|---|---|\n\
             | `v_ifcs_toggle_vector_decoupling` | flight | yes |\n\
             | `v_lights` | vehicle | no |\n\
             | `v_toggle_landing_system` | vehicle | no |\n"
        );
    }

    #[test]
    fn empty_list_prints_header_only() {
        assert_eq!(format_actions(&[], ActionsFormat::Table).lines().count(), 1);
    }
}
