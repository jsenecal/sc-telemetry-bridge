//! `sc-bridge demo`: a scripted lap played through the SDK's mock game server, so displays and
//! Home Assistant can be tried without Star Citizen.
//!
//! One lap lasts [`LAP_SECS`]: on foot in a hangar, boarding and powering up, take-off, climb
//! out in NAV mode, a quantum jump, mining a rock, a fight (hits, shield faces, a missile, hull damage, boost),
//! landing, power-down, a drive in a ground vehicle, and on foot again. The mock streams a whole
//! [`LAPS_PER_STREAM`] laps on one stream and then ends it; the bridge reconnects and it starts
//! over, so the game status blips once an hour.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sc_telemetry_mock::{AfterFrames, MockServer};
use sc_telemetry_proto::v1::{
    ActorContract, ActorEnvironment, ActorFrame, ActorLocation, ActorLocomotionState,
    ActorOperatorMode, ActorState, ActorVitals, Availability, ContractDetails, ContractObjective,
    Countermeasures, FrameHeader, GameFrame, GameState, Gauge, LocationName, QuantumTravelState,
    TelemetryStreamResponse, VehicleAnnunciator, VehicleComponentDeploymentState, VehicleDoorState,
    VehicleFlight, VehicleFlightInstruments, VehicleFlightSettings, VehicleFlightState,
    VehicleFrame, VehicleMasterMode, VehicleMasterModeState, VehiclePowerState,
    VehicleQuantumTravel, VehicleShields, VehicleState, VehicleThrusterBoost, VehicleType,
    WeaponState, WeaponsFrame,
    countermeasures::CountermeasureType,
    vehicle_annunciator::AnnunciatorState,
    vehicle_door_state::{DoorLockState, DoorOpenState},
};

/// Length of one lap, in seconds.
pub const LAP_SECS: f32 = 180.0;
/// Frames per second of the demo stream.
pub const FPS: u16 = 5;
/// Laps on one stream (an hour) before the mock ends it and the bridge reconnects.
pub const LAPS_PER_STREAM: usize = 20;
/// The passphrase between the bridge and its mock game.
pub const PASSPHRASE: &str = "demo-passphrase";

/// The actions in `docs/actions.md` that the game offers, by category, so display buttons
/// work in the demo (the mock accepts them and does nothing).
#[must_use]
pub fn actions() -> Vec<(String, String)> {
    let mut category = String::new();
    let mut out = Vec::new();
    for line in include_str!("../docs/actions.md").lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            heading.trim().clone_into(&mut category);
        } else if let Some(rest) = line.strip_prefix("| `") {
            let Some((name, tail)) = rest.split_once('`') else {
                continue;
            };
            if !tail.starts_with(" (*not offered*)") {
                out.push((name.to_owned(), category.clone()));
            }
        }
    }
    out
}

/// Starts the mock game on a free loopback port, streaming the scripted laps.
pub async fn start() -> MockServer {
    let actions = actions();
    MockServer::builder()
        .frames((0..LAPS_PER_STREAM).flat_map(|_| lap()))
        .interval(Duration::from_millis(u64::from(1000 / FPS)))
        .after_frames(AfterFrames::EndStream)
        .actions(actions.iter().map(|(n, c)| (n.as_str(), c.as_str())))
        .passphrase(PASSPHRASE)
        .start()
        .await
}

/// The frames of one lap.
#[must_use]
pub fn lap() -> Vec<TelemetryStreamResponse> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "180 s at 5 Hz"
    )]
    let count = (LAP_SECS * f32::from(FPS)) as u64;
    (0..count)
        .map(|i| {
            #[allow(clippy::cast_precision_loss, reason = "small frame counts")]
            let t = i as f32 / f32::from(FPS);
            frame(i, t)
        })
        .collect()
}

/// `a` to `b` as `t` goes from `t0` to `t1`, held at the ends.
fn ramp(t: f32, t0: f32, t1: f32, a: f32, b: f32) -> f32 {
    let k = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
    a + (b - a) * k
}

fn place(names: &[&str]) -> Vec<LocationName> {
    names
        .iter()
        .map(|n| LocationName {
            id: n.to_lowercase().replace(' ', "_"),
            display_name: (*n).to_owned(),
        })
        .collect()
}

fn location(names: &[&str], jurisdiction: &str, armistice: bool) -> ActorLocation {
    ActorLocation {
        hierarchy: place(names),
        jurisdiction: Some(LocationName {
            id: jurisdiction.to_lowercase().replace(' ', "_"),
            display_name: jurisdiction.to_owned(),
        }),
        armistice_zone: armistice,
    }
}

fn gauge(current: f32, max: f32) -> Gauge {
    Gauge { current, max }
}

fn on(enabled: bool) -> Availability {
    Availability {
        enabled: true,
        active: enabled,
    }
}

fn lamp(state: AnnunciatorState) -> i32 {
    state as i32
}

/// Gear-like deployment: down until `up_from`, retracting to `up_to`, up until `down_from`,
/// deploying to `down_to`, then down.
fn deploy(t: f32, down_from: f32, down_to: f32, up_from: f32, up_to: f32) -> i32 {
    use VehicleComponentDeploymentState as D;
    let state = if t < up_from {
        D::Deployed
    } else if t < up_to {
        D::Retracting
    } else if t < down_from {
        D::Retracted
    } else if t < down_to {
        D::Deploying
    } else {
        D::Deployed
    };
    state as i32
}

#[allow(clippy::too_many_lines, reason = "one scripted scene after another")]
fn frame(index: u64, t: f32) -> TelemetryStreamResponse {
    let on_foot = !(20.0..170.0).contains(&t);
    let driving = (150.0..170.0).contains(&t);
    let in_ship = (20.0..150.0).contains(&t);

    // Where the player is.
    let loc = if t < 45.0 {
        location(&["Stanton", "ArcCorp", "Area18"], "ArcCorp", t < 40.0)
    } else if t < 82.0 {
        location(&["Stanton", "ArcCorp"], "ArcCorp", false)
    } else if t < 130.0 {
        location(&["Stanton", "Crusader"], "Crusader Industries", false)
    } else {
        location(
            &["Stanton", "Crusader", "Orison"],
            "Crusader Industries",
            t > 140.0,
        )
    };

    let actor = ActorFrame {
        vitals: Some(ActorVitals {
            health: Some(gauge(
                if t < 112.0 {
                    100.0
                } else {
                    ramp(t, 112.0, 116.0, 100.0, 86.0)
                },
                100.0,
            )),
            // The game sends blood oxygen as 0..1; the catalog publishes it as a percentage.
            oxygen: Some(gauge(1.0, 1.0)),
            hunger: Some(gauge(ramp(t, 0.0, LAP_SECS, 82.0, 76.0), 100.0)),
            // Thirsty in the hangar (orange from 3 s, red from 14 s) until a drink at 18 s.
            thirst: Some(gauge(
                if t < 18.0 {
                    ramp(t, 0.0, 18.0, 34.0, 10.0)
                } else {
                    ramp(t, 18.0, LAP_SECS, 74.0, 66.0)
                },
                100.0,
            )),
            body_temperature: Some(gauge(36.8, 45.0)),
            heart_rate: if (100.0..125.0).contains(&t) {
                128.0
            } else {
                72.0
            },
            gravity: if (50.0..130.0).contains(&t) { 0.0 } else { 1.0 },
            // In atmospheres; the catalog publishes hPa.
            pressure: 1.0,
            intoxication_level: 0,
        }),
        state: Some(ActorState {
            locomotion: if on_foot {
                ActorLocomotionState::OnFoot
            } else {
                ActorLocomotionState::Seated
            } as i32,
            crew_role: i32::from(!on_foot),
            seat_name: if on_foot {
                String::new()
            } else {
                "Pilot".into()
            },
            uec_balance: if t < 145.0 { 125_400 } else { 131_900 },
            operator_mode: operator_mode(t),
            location: Some(loc),
            tracked_contract: contract(t),
            crime_stat: 0,
            player_name: "Demo".into(),
        }),
        environment: Some(ActorEnvironment {
            external_temperature: if (50.0..130.0).contains(&t) {
                -270.0
            } else {
                21.0
            },
            ambient_radiation_rate: 0.0,
            breathable_atmosphere: !(50.0..130.0).contains(&t),
        }),
    };

    let vehicle = if in_ship {
        Some(ship(t))
    } else if driving {
        Some(rover(t))
    } else {
        None
    };

    TelemetryStreamResponse {
        header: Some(FrameHeader {
            sequence: index,
            game_time_unix_ms: 0,
        }),
        vehicle: vehicle.map(|state| VehicleFrame { state: Some(state) }),
        weapons: in_ship.then(|| weapons(t)),
        actor: Some(actor),
        game: Some(GameFrame {
            state: GameState::InGame as i32,
            menu_open: false,
            game_mode: "SC_Default".into(),
            debug: None,
        }),
        ..TelemetryStreamResponse::default()
    }
}

/// The tracked contract: a delivery from Area18 to Orison. Boxes are picked up in the hangar
/// (one every 5 s, each a new revision), delivered on landing, and the finished contract is
/// untracked when the engines stop. The deadline is two hours after the lap was made.
fn contract(t: f32) -> Option<ActorContract> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0 to 4 boxes"
    )]
    let boxes = ((t / 5.0) as u32).min(4);
    let (revision, objective, completed) = if t < 25.0 {
        (
            1 + boxes,
            Some(format!("Pick up boxes at Area18 ({boxes}/4)")),
            0,
        )
    } else if t < 145.0 {
        (10, Some("Deliver 4 boxes to Orison".to_owned()), 1)
    } else if t < 150.0 {
        (11, None, 2)
    } else {
        return None;
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    Some(ActorContract {
        revision,
        details: Some(ContractDetails {
            contract_id: "demo-delivery".into(),
            title: "Priority Delivery: Area18 to Orison".into(),
            giver_name: "Demo Logistics".into(),
            current_objective: objective.map(|text| ContractObjective { text }),
            objectives_completed: completed,
            objectives_total: 2,
            ends_at_unix_ms: Some(now_ms + 2 * 3_600_000),
        }),
    })
}

/// The seat's operator mode: idle while the ship is cold, quantum navigation from aligning to
/// cooldown, mining a rock after the jump, combat in the fight, flight otherwise. The Ursa is
/// driven in flight mode; on foot there is no seat.
fn operator_mode(t: f32) -> Option<i32> {
    use ActorOperatorMode as M;
    let mode = if !(20.0..170.0).contains(&t) {
        return None;
    } else if t < 24.0 || (146.0..150.0).contains(&t) {
        M::Inactive
    } else if (65.0..85.0).contains(&t) {
        M::QuantumNavigation
    } else if (85.0..100.0).contains(&t) {
        M::Mining
    } else if (100.0..125.0).contains(&t) {
        M::Combat
    } else {
        M::Flight
    };
    Some(mode as i32)
}

/// The Cutlass's guns and countermeasures: powered from 98 s to 130 s, a missile dodged with
/// decoys and noise at 110 s.
fn weapons(t: f32) -> WeaponsFrame {
    let powered = (95.0..130.0).contains(&t);
    let gun = |name: &str| WeaponState {
        name: name.into(),
        is_powered: powered,
        ready_to_fire: powered,
        contained_in_preset: true,
    };
    let pod = |kind: CountermeasureType, amount: u32| Countermeasures {
        r#type: kind as i32,
        amount,
    };
    let dodged = t >= 110.0;
    WeaponsFrame {
        preset_name: "All Weapons".into(),
        weapons: vec![
            gun("CF-337 Panther Repeater"),
            gun("CF-337 Panther Repeater"),
            gun("CF-227 Badger Repeater"),
            gun("CF-227 Badger Repeater"),
        ],
        countermeasures: vec![
            pod(CountermeasureType::Decoy, if dodged { 18 } else { 24 }),
            pod(CountermeasureType::Noise, if dodged { 5 } else { 6 }),
        ],
        ..WeaponsFrame::default()
    }
}

#[allow(clippy::too_many_lines, reason = "the whole flight, scene by scene")]
fn ship(t: f32) -> VehicleState {
    use AnnunciatorState as A;
    let powered = (24.0..146.0).contains(&t);
    let landed = t < 32.0 || t >= 145.0;
    let combat = (100.0..125.0).contains(&t);
    let qt_state = if t < 65.0 || t >= 85.0 {
        QuantumTravelState::Idle
    } else if t < 73.0 {
        QuantumTravelState::Aligning
    } else if t < 82.0 {
        QuantumTravelState::Traveling
    } else {
        QuantumTravelState::Cooldown
    };

    let speed = if t < 32.0 || t >= 145.0 {
        0.0
    } else if t < 50.0 {
        ramp(t, 32.0, 50.0, 0.0, 150.0)
    } else if t < 65.0 {
        ramp(t, 50.0, 62.0, 150.0, 1_150.0)
    } else if t < 73.0 {
        ramp(t, 65.0, 72.0, 1_150.0, 200.0)
    } else if t < 82.0 {
        // Quantum travel: about 0.2 c.
        60_000_000.0
    } else if t < 100.0 {
        // Arrived, then creeping along a rock while mining.
        ramp(t, 82.0, 86.0, 400.0, 4.0)
    } else if t < 125.0 {
        if (112.0..118.0).contains(&t) {
            310.0
        } else {
            220.0
        }
    } else {
        ramp(t, 125.0, 144.0, 220.0, 2.0)
    };
    let altitude = if t < 32.0 || t >= 145.0 {
        if t < 32.0 { 310.0 } else { 120.0 }
    } else if t < 65.0 {
        ramp(t, 32.0, 65.0, 310.0, 80_000.0)
    } else if t < 125.0 {
        ramp(t, 82.0, 125.0, 120_000.0, 30_000.0).max(30_000.0)
    } else {
        ramp(t, 125.0, 145.0, 30_000.0, 120.0)
    };
    let in_space = (50.0..130.0).contains(&t);

    let faces: Vec<f32> = if combat {
        vec![
            ramp(t, 103.0, 112.0, 1.0, 0.35),
            ramp(t, 106.0, 118.0, 1.0, 0.7),
            ramp(t, 104.0, 110.0, 1.0, 0.15),
            ramp(t, 108.0, 116.0, 1.0, 0.8),
        ]
    } else if t >= 125.0 {
        let k = ramp(t, 125.0, 145.0, 0.0, 1.0);
        vec![
            0.35 + 0.65 * k,
            0.7 + 0.3 * k,
            0.15 + 0.85 * k,
            0.8 + 0.2 * k,
        ]
    } else {
        vec![1.0; 4]
    };
    let level = if powered {
        faces.iter().sum::<f32>() / 4.0
    } else {
        0.0
    };

    let hit = if (104.0..112.0).contains(&t) {
        A::MajorFlashing
    } else {
        A::Nominal
    };
    let shld = if (108.0..120.0).contains(&t) {
        A::MinorOn
    } else {
        A::Nominal
    };
    let misl = if (110.0..113.5).contains(&t) {
        A::MajorFlashing
    } else {
        A::Nominal
    };
    let qdrv = if qt_state == QuantumTravelState::Cooldown {
        A::MinorOn
    } else {
        A::Nominal
    };
    let prox = if (140.0..145.0).contains(&t) {
        A::MinorFlashing
    } else {
        A::Nominal
    };
    let nominal = if powered { A::Nominal } else { A::Off };
    let ann = |s: A| lamp(if powered { s } else { A::Off });

    VehicleState {
        name: "Cutlass Black".into(),
        class_name: "DRAK_Cutlass_Black".into(),
        manufacturer: "Drake Interplanetary".into(),
        r#type: VehicleType::Spaceship as i32,
        lights_enabled: powered && !in_space,
        doors: Some(VehicleDoorState {
            open_state: if t < 26.0 || t >= 147.0 {
                DoorOpenState::Opened
            } else {
                DoorOpenState::Closed
            } as i32,
            lock_state: if t < 26.0 || t >= 147.0 {
                DoorLockState::Unlocked
            } else {
                DoorLockState::Locked
            } as i32,
        }),
        annunciators: Some(VehicleAnnunciator {
            pwr: lamp(nominal),
            wpn: lamp(nominal),
            thr: lamp(nominal),
            shld: ann(shld),
            cool: lamp(nominal),
            qdrv: ann(qdrv),
            radr: lamp(nominal),
            prox: ann(prox),
            hit: ann(hit),
            misl: ann(misl),
        }),
        flight: Some(VehicleFlight {
            state: Some(VehicleFlightState {
                is_landed: landed,
                gear: Some(deploy(t, 136.0, 138.0, 36.0, 38.0)),
                vtol: Some(VehicleComponentDeploymentState::Retracted as i32),
                transformation: None,
            }),
            settings: Some(VehicleFlightSettings {
                ifcs_coupled: Some(on(true)),
                ifcs_esp: Some(on(true)),
                ifcs_gravity_compensation: Some(on(true)),
                ifcs_g_safe: Some(on(true)),
                ifcs_cruise_mode: Some(on(false)),
                ifcs_speed_limiter: Some(on(true)),
                ifcs_proximity_assist: Some(on(true)),
                ifcs_proximity_assist_landing: Some(on(landed || t >= 130.0)),
                ifcs_stability: Some(on(true)),
                ifcs_core: Some(on(powered)),
                ifcs_wind_compensation: Some(on(true)),
                ifcs_command_behaviour: Some(on(false)),
                flight_light_amplification: false,
                // HUD hints: labels while powered, the advanced NAV HUD in NAV, course
                // prediction while flying in SCM, the advanced SCM HUD and the boost options in
                // the fight.
                advanced_hud_labels: powered,
                advanced_hud_enabled_nav: (50.0..85.0).contains(&t),
                course_prediction: (32.0..50.0).contains(&t) || (100.0..140.0).contains(&t),
                advanced_hud_enabled_scm: combat,
                ifcs_spacebreak_enables_boost: combat,
                ifcs_g_safe_disabled_by_boost: (112.0..118.0).contains(&t),
            }),
            instruments: Some(VehicleFlightInstruments {
                speed,
                hydrogen_fuel: ramp(t, 32.0, 145.0, 0.96, 0.58),
                quantum_fuel: Some(ramp(t, 73.0, 82.0, 0.92, 0.71)),
                g_meter: Some(gauge(
                    if (112.0..118.0).contains(&t) {
                        4.6
                    } else if landed {
                        1.0
                    } else {
                        1.3
                    },
                    9.0,
                )),
                boost: Some(VehicleThrusterBoost {
                    engaged: (112.0..118.0).contains(&t),
                    output: if (112.0..118.0).contains(&t) {
                        1.0
                    } else {
                        0.0
                    },
                    reserves: if t < 112.0 {
                        1.0
                    } else if t < 118.0 {
                        ramp(t, 112.0, 118.0, 1.0, 0.25)
                    } else {
                        ramp(t, 118.0, 140.0, 0.25, 1.0)
                    },
                    critical: (116.0..118.0).contains(&t),
                }),
                altitude: Some(altitude),
                radar_altitude: if in_space { 0.0 } else { altitude.min(5_000.0) },
                vertical_speed_indicator: if (32.0..65.0).contains(&t) {
                    45.0
                } else if (125.0..145.0).contains(&t) {
                    -25.0
                } else {
                    0.0
                },
                atmospheric_density: if in_space { 0.0 } else { 1.1 },
                heading: (ramp(t, 32.0, 145.0, 90.0, 400.0)) % 360.0,
            }),
        }),
        power: Some(VehiclePowerState {
            powerplants: powered,
            engines: powered,
            weapons: powered && (98.0..130.0).contains(&t),
            coolers: powered,
            life_support: powered,
            gravity_generators: powered,
            sensors: powered,
            shield_generators: powered,
            shield_emitters: powered,
        }),
        shields: Some(VehicleShields {
            level,
            faces: if powered { faces } else { vec![0.0; 4] },
        }),
        health: Some(if t < 104.0 {
            1.0
        } else if t < 120.0 {
            ramp(t, 104.0, 120.0, 1.0, 0.82)
        } else {
            0.82
        }),
        master_mode: Some(VehicleMasterModeState {
            mode: if (50.0..85.0).contains(&t) {
                VehicleMasterMode::Navigation
            } else {
                VehicleMasterMode::Scm
            } as i32,
            spooled: powered,
        }),
        quantum_travel: Some(VehicleQuantumTravel {
            state: qt_state as i32,
            spool_ratio: ramp(t, 65.0, 70.0, 0.0, 1.0)
                * f32::from(u8::from((65.0..82.0).contains(&t))),
            calibration_ratio: ramp(t, 66.0, 73.0, 0.0, 1.0)
                * f32::from(u8::from((65.0..82.0).contains(&t))),
            destination: (60.0..85.0).contains(&t).then(|| LocationName {
                id: "crusader".into(),
                display_name: "Crusader".into(),
            }),
            eta_seconds: (73.0..82.0).contains(&t).then_some(82.0 - t),
            remaining_distance_m: (65.0..82.0)
                .contains(&t)
                .then(|| f64::from(ramp(t, 73.0, 82.0, 1.0, 0.0)) * 18.6e9),
        }),
    }
}

fn rover(t: f32) -> VehicleState {
    let speed = if t < 152.0 || t >= 168.0 {
        0.0
    } else if t < 160.0 {
        ramp(t, 152.0, 156.0, 0.0, 18.0)
    } else {
        ramp(t, 164.0, 168.0, 18.0, 0.0)
    };
    VehicleState {
        name: "Ursa".into(),
        class_name: "RSI_Ursa_Rover".into(),
        manufacturer: "Roberts Space Industries".into(),
        r#type: VehicleType::Ground as i32,
        lights_enabled: true,
        doors: Some(VehicleDoorState {
            open_state: DoorOpenState::Closed as i32,
            lock_state: DoorLockState::Locked as i32,
        }),
        flight: Some(VehicleFlight {
            state: Some(VehicleFlightState {
                is_landed: true,
                ..VehicleFlightState::default()
            }),
            settings: None,
            instruments: Some(VehicleFlightInstruments {
                speed,
                hydrogen_fuel: 0.8,
                heading: ramp(t, 150.0, 170.0, 10.0, 75.0),
                boost: Some(VehicleThrusterBoost {
                    engaged: (157.0..160.0).contains(&t),
                    output: 0.0,
                    reserves: if (157.0..160.0).contains(&t) {
                        0.6
                    } else {
                        1.0
                    },
                    critical: false,
                }),
                ..VehicleFlightInstruments::default()
            }),
        }),
        power: Some(VehiclePowerState {
            powerplants: true,
            engines: true,
            ..VehiclePowerState::default()
        }),
        health: Some(1.0),
        ..VehicleState::default()
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Instant};

    use super::*;
    use crate::{fields::select, state::Tracker};

    /// The published payloads at second `t` of the lap.
    fn at(t: f32) -> HashMap<String, String> {
        let mut tracker = Tracker::new(select(&[], &[]), Duration::ZERO);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "test seconds"
        )]
        let index = (t * f32::from(FPS)) as usize;
        let frame = &lap()[index];
        tracker
            .update(Some(frame), Instant::now())
            .into_iter()
            .map(|u| (u.key.topic("sc"), u.payload))
            .collect()
    }

    /// The contract topics at second `t`, through the SDK's latch as the bridge sees them.
    fn contract_at(t: f32) -> [Option<String>; 6] {
        let mut latch = sc_telemetry_client::ContractLatch::default();
        let lap = lap();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "test seconds"
        )]
        let index = (t * f32::from(FPS)) as usize;
        for frame in &lap[..=index] {
            latch.absorb(frame);
        }
        crate::contract::values(&latch)
    }

    #[test]
    fn tracks_a_delivery() {
        let pickup = contract_at(12.0);
        assert_eq!(
            pickup[0].as_deref(),
            Some("Priority Delivery: Area18 to Orison")
        );
        assert_eq!(pickup[2].as_deref(), Some("Pick up boxes at Area18 (2/4)"));
        assert_eq!(pickup[3].as_deref(), Some("0/2"));
        assert!(pickup[4].as_deref().is_some_and(|s| s.ends_with('Z')));

        let flight = contract_at(80.0);
        assert_eq!(flight[2].as_deref(), Some("Deliver 4 boxes to Orison"));
        assert_eq!(flight[3].as_deref(), Some("1/2"));

        let done = contract_at(147.0);
        assert_eq!(done[2], None);
        assert_eq!(done[3].as_deref(), Some("2/2"));

        assert_eq!(contract_at(160.0), <[Option<String>; 6]>::default());
    }

    #[test]
    fn a_lap_is_three_minutes() {
        assert_eq!(lap().len(), 900);
    }

    #[test]
    fn walks_flies_jumps_fights_and_drives() {
        let foot = at(5.0);
        assert_eq!(foot["sc/state/locomotion"], "ON_FOOT");
        assert_eq!(foot["sc/state/armistice_zone"], "ON");
        assert_eq!(foot["sc/state/veh_name"], "none");
        assert_eq!(foot["sc/state/oxygen"], "100");
        assert_eq!(foot["sc/state/pressure"], "1013");
        assert_eq!(foot["sc/state/wpn_total_count"], "none");
        assert_eq!(foot["sc/state/operator_mode"], "none");
        assert_eq!(at(16.0)["sc/state/thirst"], "12.7");

        let climb = at(55.0);
        assert_eq!(climb["sc/state/veh_name"], "Cutlass Black");
        assert_eq!(climb["sc/state/gear"], "RETRACTED");

        let jump = at(80.0);
        assert_eq!(jump["sc/state/qt_state"], "TRAVELING");
        assert_eq!(jump["sc/state/qt_dest"], "Crusader");
        assert_eq!(jump["sc/state/operator_mode"], "QUANTUM_NAVIGATION");
        assert_eq!(jump["sc/state/hud_adv_nav"], "ON");

        let mine = at(92.0);
        assert_eq!(mine["sc/state/operator_mode"], "MINING");
        assert_eq!(mine["sc/state/qt_state"], "IDLE");
        assert_eq!(mine["sc/state/master_mode"], "SCM");
        assert_eq!(climb["sc/state/operator_mode"], "FLIGHT");

        let fight = at(111.0);
        assert_eq!(fight["sc/state/ann_hit"], "MAJOR_FLASHING");
        assert_eq!(fight["sc/state/ann_misl"], "MAJOR_FLASHING");
        assert_eq!(fight["sc/state/wpn_ready_count"], "4");
        assert_eq!(fight["sc/state/wpn_total_count"], "4");
        assert_eq!(fight["sc/state/wpn_decoys"], "18");
        assert_eq!(fight["sc/state/wpn_noise"], "5");
        assert_eq!(fight["sc/state/wpn_preset_name"], "All Weapons");
        assert_eq!(fight["sc/state/operator_mode"], "COMBAT");
        assert_eq!(fight["sc/state/course_prediction"], "ON");
        assert_eq!(at(117.0)["sc/state/boost_critical"], "ON");
        assert_eq!(climb["sc/state/wpn_ready_count"], "0");

        let drive = at(158.0);
        assert_eq!(drive["sc/state/veh_type"], "GROUND");
    }

    #[test]
    fn offers_the_documented_actions() {
        let actions = actions();
        assert!(actions.iter().any(|(n, _)| n == "v_lights"));
        assert!(!actions.iter().any(|(n, _)| n == "foip_pushtotalk"));
        assert!(actions.len() > 150, "{}", actions.len());
    }
}
