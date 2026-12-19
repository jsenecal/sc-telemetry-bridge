# sc-telemetry-bridge: plan

Bridge between the Star Citizen Game Telemetry API (Alpha 5.0, `sc.game.telemetry.v1`) and
MQTT, so Home Assistant can react to ship state (lamps, alerts) and ESP32 touch displays can act
as a home-made StarDeck.

Status: Rust (switched from Python 2026-12-18). Milestones 1 and 2 done; milestone 2 still needs
a run against the real game on the gaming PC. Next: milestone 3 (state model).

## 1. What the game exposes

Source of truth: https://github.com/cig-oss/starcitizen-sdk (release `sc-5.0.4`, schema
`sc.game.telemetry.v1`, game Alpha 5.0.0), checked out as the submodule `vendor/starcitizen-sdk`.
Read `docs/telemetry-service.md`, `docs/rust-crates.md`, `SCHEMAS.md` and the two protos under
`crates/sc-telemetry-proto/proto/sc/game/telemetry/v1/`.

The SDK ships Rust crates that we build on:

| Crate | Gives us |
|---|---|
| `sc-telemetry-client` | Passphrase check, `stream::spawn` (connect, stream, reconnect with backoff, auth failure handling) publishing last frame, `ConnectionStatus`, live `Link`, action list, life events and tracked contract on `tokio::sync::watch` channels; `trigger_game_action` |
| `sc-field-catalog` | Stable field ids, labels, units, warning/danger limits and formatting (`fields.toml`), shared with CIG's Telemetry Viewer and StarDeck |
| `sc-telemetry-mock` | Fake game server for tests: sample frames, capture-file replay, passphrase check, scripted failures, call counters |
| `sc-telemetry-proto` | Generated prost/tonic types (`sc_telemetry_proto::v1`) |

Service: `GameTelemetryService` on `127.0.0.1:2942` (plain gRPC, no TLS).

| RPC | Purpose |
|---|---|
| `TelemetryStream` | Server stream of `TelemetryStreamResponse`, every 50 ms by default (~20 Hz) |
| `ListTriggerableActions` | Actions this client may trigger: `action_name`, `category`, `holdable` |
| `TriggerGameAction` | Trigger one action by name, optional `hold_ms` (max 10 s, holdable actions only) |

Auth: every call sends metadata `authorization: Bearer <passphrase>`. Passphrase comes from the
game: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase.

| gRPC status | Meaning | Bridge behaviour |
|---|---|---|
| `UNAUTHENTICATED` | Wrong/missing passphrase, or player regenerated it | Stop retrying, log loudly, publish `status=auth_failed` |
| `RESOURCE_EXHAUSTED` | Burst of bad passphrases, locked ~1 s | Back off >= 1 s |
| `UNAVAILABLE` | Game not running or no passphrase yet | Retry with backoff, publish `status=offline` |

Trigger results: `OK`, `UNKNOWN_ACTION`, `MAP_INACTIVE`, `RATE_LIMITED` (same action within
200 ms, or a hold pending), `FAILED`, `HOLD_NOT_ALLOWED`, `FILTERED` (menu, cutscene, incapacitated).

Frame contents (sub-frames are present only while they apply; keep last value):

- `header`: sequence, game time
- `game`: game state, menu state, game mode, perf (always present)
- `vehicle.state`: name, class, manufacturer, type, lights, doors, annunciators
  (pwr/wpn/thr/shld/cool/qdrv/radr/prox/hit/misl, each NOMINAL/OFF/MINOR_*/MAJOR_*), flight
  settings and instruments, per-system power toggles, shields (level 0-1 plus per-face list of
  1, 2 or 4), hull health 0-1, master mode + spooled, quantum travel (state, spool, calibration,
  destination, eta_seconds, remaining_distance_m)
- `weapons`: weapon settings and state, countermeasures
- `actor`: vitals (health, oxygen, hunger, thirst, body temp, heart rate, gravity, pressure),
  locomotion, crew role, location hierarchy, jurisdiction, armistice zone, contract (details
  only resent when `revision` changes)
- `events`: discrete events since last frame (spawn, death, seat change, ...)
- `force_feedback`, `turret`

Game-side setup (`user.cfg` in the install folder, or the Options menu):

```
server.game.telemetry.enabled = 1
server.game.telemetry.trigger.actions.enabled = 1   ; only if we send actions
; grpc.client.server.external = 1                   ; listen on 0.0.0.0, see section 6
; grpc.client.server.port = 2942
; server.game.telemetry.stream.interval.ms = 50
```

## 2. Architecture

```
Gaming PC (Windows)                         LAN / homelab
+--------------------------+               +---------------------------+
| Star Citizen             |               | MQTT broker (Mosquitto)   |
|   gRPC 127.0.0.1:2942    |               |                           |
|          ^               |   MQTT        |   Home Assistant          |
| sc-telemetry-bridge  ----+-------------->|     (MQTT discovery)      |
|  - stream -> state       |<--------------+   ESP32 CYD displays      |
|  - state  -> MQTT        |  cmd topic    |     (ESPHome + LVGL)      |
|  - cmd    -> Trigger     |               +---------------------------+
+--------------------------+
```

Decisions:

- The bridge runs on the gaming PC. The game listens on loopback only by default, and opening
  it to the LAN sends the passphrase in clear text. Keep it local.
- ESP32 displays never talk gRPC. They subscribe to MQTT (directly, or via HA entities) and
  publish button presses to the command topic.
- One process, tokio: the SDK stream task (`stream::spawn`), one task that turns frames into
  MQTT publishes, one for the command subscription.
- Language: Rust (decided 2026-12-18, replacing the initial Python scaffold). Reasons: the SDK
  ships the client, field catalog and mock in Rust; the bridge ships as a single `.exe` with no
  runtime to install on the gaming PC; small footprint next to the game.

## 3. Stack

- Rust (edition 2024, toolchain pinned in `mise.toml`), cargo, rustfmt, clippy (pedantic)
- `protoc` (pinned in `mise.toml`), needed by the build script of `sc-telemetry-proto`
- SDK crates as path dependencies on the `vendor/starcitizen-sdk` submodule (not on crates.io)
- `tokio` runtime, `rumqttc` for MQTT, `serde` / `serde_json` for payloads
- `clap` for the CLI and config (flags with `SCB_*` env fallbacks), `dotenvy` for `.env`
- `tracing` + `tracing-subscriber` for logs
- CLI: `sc-bridge run`, `sc-bridge actions`, `sc-bridge trigger <name>`, `sc-bridge dump`
- Release builds: static `x86_64-pc-windows-msvc` via `cargo-xwin` and static
  `x86_64-unknown-linux-musl`, both cross-built on Linux (locally and in GitHub Actions)

## 4. MQTT contract (draft, adjust freely)

Base topic: `sc/` (configurable).

| Topic | Payload | Rate |
|---|---|---|
| `sc/bridge/status` | `online` / `offline` / `game_offline` / `auth_failed` (retained, LWT) | on change |
| `sc/game/state` | enum name | on change |
| `sc/vehicle/name` | string | on change |
| `sc/vehicle/shields/level` | float 0-1 | throttled |
| `sc/vehicle/shields/faces` | JSON list | throttled |
| `sc/vehicle/health` | float 0-1 | throttled |
| `sc/vehicle/annunciators/<name>` | enum name | on change |
| `sc/vehicle/power/<system>` | `ON`/`OFF` | on change |
| `sc/vehicle/lights` | `ON`/`OFF` | on change |
| `sc/vehicle/master_mode` | enum name + spooled | on change |
| `sc/vehicle/quantum/state` | enum name | on change |
| `sc/vehicle/quantum/eta` | seconds | 1 Hz while traveling |
| `sc/actor/vitals/<name>` | float | throttled |
| `sc/actor/location` | JSON hierarchy | on change |
| `sc/actor/armistice` | `ON`/`OFF` | on change |
| `sc/events` | JSON event (not retained) | per event |
| `sc/actions` | JSON list from ListTriggerableActions (retained) | on connect + on vehicle change |
| `sc/cmd/trigger` | `{"action": "...", "hold_ms": 0}` | inbound |
| `sc/cmd/result` | `{"action": "...", "status": "...", "message": "..."}` | per command |

Publishing rules:

- 20 Hz in, never 20 Hz out. Publish on change, with a deadband for floats (e.g. 0.01) and a
  max rate (e.g. 4 Hz) per topic. Heartbeat full state every ~30 s.
- When a sub-frame disappears (left the seat, no vehicle), publish an explicit "none"/unavailable
  state so HA does not show stale values.
- HA MQTT discovery: publish config under `homeassistant/<component>/sc_bridge/<id>/config` for
  sensors, binary_sensors, and one `button` entity per triggerable action (optional, later).

## 5. Milestones

1. [x] SDK + skeleton: the SDK is a git submodule at `vendor/starcitizen-sdk`, pinned to tag
   `sc-5.0.4`. Cargo project with the SDK crates as path dependencies, `sc-bridge` binary
   skeleton, integration tests against `sc-telemetry-mock` (frames arrive; a wrong passphrase
   gives `Unauthenticated`).
2. [x] Client + dump: config (`SCB_GAME_ADDR` / `--game-addr`, validated up front;
   passphrase only from `SCB_PASSPHRASE` or `.env`, never a flag, never logged), `Game` wraps
   `stream::spawn`, `ConnectionStatus` maps to `BridgeStatus`, `sc-bridge dump` prints frames,
   `sc-bridge actions` prints the action list (table or Markdown). Tested against the mock
   (`cargo run --example mock_game` runs it standalone). [ ] Run against the real game.
3. State model: flatten frames into topic -> value (field ids from `sc-field-catalog` where it
   covers a value), track last-seen per sub-frame, change detection + deadband + rate limit.
   Unit tests with hand-built frames.
4. MQTT publisher: rumqttc, LWT, retained status, reconnect.
5. Commands: subscribe `sc/cmd/trigger`, validate against the cached action list, call
   `TriggerGameAction`, publish result. Local per-action 200 ms debounce to avoid RATE_LIMITED.
6. HA discovery.
7. Windows deployment: CI already builds the static `.exe` (cargo-xwin) and a static Linux
   binary (musl), uploads them as artifacts and publishes them on `v*` tags. Remaining: run at logon
   (Task Scheduler) or as a service (WinSW / NSSM, or the `windows-service` crate), logs to a
   file, passphrase from env or Windows Credential Manager (`keyring` crate).
8. ESPHome CYD config in `esphome/`: LVGL page with shield gauge (per face), hull bar, quantum
   state + ETA, annunciator tiles, buttons for gear, lights, doors, master mode.
9. Example HA automations in `docs/` (lamp red on shield MAJOR, blue pulse while quantum
   TRAVELING, etc.).

## 6. Rules we must follow (Star Citizen Developer Terms, SDK `LICENSE`)

These are hard requirements, not suggestions:

- **No automated gameplay actions.** Commands may only come from a deliberate player input
  (a physical or touch button). "A display may update automatically in response to telemetry.
  That update must never trigger a gameplay action." So: no HA automation, script or ESPHome
  logic may ever publish to `sc/cmd/trigger` in reaction to telemetry. Document this in the README
  and consider requiring a `source` field and logging every command.
- Send only documented actions (the ones `ListTriggerableActions` returns).
- Free and non-commercial only.
- Do not log or commit the passphrase. `.env` is gitignored.
- Data locality: the terms say telemetry stays on the player's device and connected local
  peripherals unless the docs expressly permit a transfer. Sending it to a broker and HA on the
  homelab is a grey area. Open question, see below.
- Do not vendor or redistribute more of the SDK than needed. Decided: the SDK is a git
  submodule pinned to a release tag, so the repo holds only a pointer and none of its files.
- Schemas can change each patch. Pin the SDK tag and read `SCHEMAS.md` on every game update.

## 7. Open questions

- Where does the broker live: a Mosquitto on the gaming PC (strictly local), or the existing one
  in the cluster? Decide against the data-locality rule above.
- Does HA get the full stream, or only a few derived states (shields_low, in_quantum, alert)?
  Fewer topics is lighter and easier to defend under the terms.
- ~~Exact action names?~~ Done: `docs/actions.md` lists the 193 actions from the snapshot in
  CIG's StarDeck plugin (`cig-oss/sc-stardeck-plugin`, matching SDK `sc-5.0.4`), with
  categories, holdable, StarDeck labels, the destructive "confirm" flag (eject, emergency exit,
  self-destruct, jettison) and the field each toggle mirrors. The game's live list stays the
  authority; diff it with `sc-bridge actions --format markdown` after game updates. Buttons for
  "confirm" actions must need a deliberate hold, like StarDeck's 1.5 s.
- ~~Testing without the game?~~ Decided: `sc-telemetry-mock` from the SDK, used directly in
  cargo tests. Capture files from real sessions can be replayed with it.
- Which CYD variant exactly (2.8" ILI9341 + XPT2046 is the common one)? Affects ESPHome config.
- ~~Protos: commit or fetch?~~ Decided: git submodule `vendor/starcitizen-sdk` at a pinned tag.
  The SDK crates are path dependencies on it, so the submodule pin is the only SDK version.
- ~~Language?~~ Decided 2026-12-18: Rust, see section 2.

## 8. Definition of done (v1)

- `sc-bridge.exe run` on the gaming PC connects, survives game restarts and passphrase
  regeneration with clear status, and publishes the topics in section 4 at sane rates.
- HA shows ship sensors via discovery; one example automation changes a lamp colour on shield
  state.
- One CYD shows shields, hull, quantum, and has working gear and lights buttons.
- `cargo fmt --check` and `cargo clippy` clean, `cargo test` passes, README explains setup and the rules in section 6.
