//! `sc-bridge`: bridge between the Star Citizen Game Telemetry API and MQTT.

use clap::Parser;

/// Star Citizen Game Telemetry API to MQTT bridge.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
    eprintln!("sc-bridge: nothing to run yet, see PLAN.md milestones");
}
