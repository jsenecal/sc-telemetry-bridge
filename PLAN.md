# sc-telemetry-bridge: plan

Bridge between the Star Citizen Game Telemetry API (Alpha 5.0, `sc.game.telemetry.v1`) and
MQTT, so Home Assistant can react to ship state (lamps, alerts) and ESP32 touch displays can act
as a home-made StarDeck.

Status: Rust (switched from Python 2026-12-18). Milestones 1-9 done (bridge, MQTT, commands, HA
discovery, Windows service, HA examples, ESPHome displays), tested against the SDK mock and an
in-process broker. Live end to end since 2026-12-20 (v0.1.3): real game -> bridge -> EMQX ->
Home Assistant (entities available) and the 7" display (design E, values confirmed on the
broker). Not yet tried for real: the Windows service, the HA example automations, the command
buttons, and the 10.1" and 4.3" displays.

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
|  - stream -> state       |<--------------+   ESP32-P4 displays       |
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

## 4. MQTT contract

The displays in [sc-lvgl-displays](https://github.com/jsenecal/sc-lvgl-displays) are built
against this contract. A change to a topic or a payload needs a matching change there, and the
`breaking` label here.

Base topic `sc` (`SCB_MQTT_BASE_TOPIC`). Topic names are CIG's stable field ids from
`sc-field-catalog` (`vendor/starcitizen-sdk/crates/sc-field-catalog/fields.toml`), not a
hand-made hierarchy, so the bridge, Home Assistant, ESPHome and StarDeck all use the same names.

| Topic | Payload | Retained | When |
|---|---|---|---|
| `sc/bridge/status` | `online` / `game_offline` / `auth_failed` / `offline` (last will) | yes | on change, on connect |
| `sc/state/<field_id>` | value, or `none` when there is no reading | yes | on change, rate limited; also republished in turn at `SCB_REFRESH_RATE` (10/s) |
| `sc/alert/<field_id>` | `normal` / `warning` / `danger` / `critical` / `none` | yes | on change, for fields with limits |
| `sc/state/game_state` | `FRONT_END` / `LOADING` / `IN_GAME` / `none` | yes | on change |
| `sc/state/game_menu_open` | `ON` / `OFF` / `none` | yes | on change |
| `sc/state/game_mode` | e.g. `SC_Default` / `none` | yes | on change |
| `sc/state/contract_title` | tracked contract's title, as the HUD shows it / `none` | yes | on change |
| `sc/state/contract_giver` | contract giver / `none` (none, or the contract has no giver) | yes | on change |
| `sc/state/contract_objective` | current objective, e.g. `Deliver 3/5 boxes to Area18` / `none` | yes | on change |
| `sc/state/contract_progress` | visible objectives completed/total, e.g. `1/3` / `none` | yes | on change |
| `sc/state/contract_ends_at` | deadline, UTC ISO 8601 (`2026-12-31T18:00:00Z`) / `none` (no time limit) | yes | on change |
| `sc/state/contract_id` | stable contract definition id / `none` | yes | on change |
| `sc/actions` | `[{"action","category","holdable"}]` from the game, `[]` without a session | yes | on change, on connect |
| `sc/events` | `{"type":"ACTOR_DEAD"}` (`ACTOR_SPAWN`, `ACTOR_ENTER_SEAT`, ...) | no | per event, best effort |
| `sc/cmd/trigger` | `{"action","source","hold_ms"?,"confirmed"?}` | must not be | inbound, only with `SCB_ENABLE_COMMANDS=true` |
| `sc/cmd/result` | `{"action","source","status","message"}` | no | per command |

Payloads follow the catalog's own rules (the same as StarDeck and the Telemetry Viewer):

- numbers in the unit shown, after `transform`, rounded to `precision`: shields `88` (%), speed
  `360.0` (km/h), qt_eta in seconds; no unit suffix, no thousands separators;
- booleans `ON` / `OFF`; IFCS availability `ON` / `OFF` / `NOT_INSTALLED`;
- enums are the proto member name without prefix (`DEPLOYED`, `NOMINAL`, `MAJOR_FLASHING`);
- `none` for no reading: sub-frame absent (left the seat, no vehicle), sentinel values, a zero
  with a `zero_sentinel`, empty strings, unknown or `UNSPECIFIED` enums. Never a stale value or
  zero. Without a game session every state topic becomes `none`.

Publishing rules:

- 20 Hz in, never 20 Hz out. Text values publish on change; numbers once they move by the
  catalog `deadband` or one step of `precision`. Each topic at most once per 250 ms
  (`SCB_PUBLISH_INTERVAL_MS`); a held-back change is published later, never dropped.
- No periodic heartbeat: every state topic is retained, so a new subscriber gets the full state
  at once, and the bridge republishes everything after an MQTT reconnect or a Home Assistant
  birth message.
- Default field set: the catalog minus force feedback (`ff_*`) and game debug (`fps`, `ping`,
  ...). `SCB_FIELDS_INCLUDE` / `SCB_FIELDS_EXCLUDE` adjust it (`id` or `prefix*`).
- Events are read from the frames the bridge sees; the SDK keeps only the newest frame, so an
  event in a skipped frame can be missed.
- HA discovery (`SCB_HA_DISCOVERY`, prefix `SCB_HA_DISCOVERY_PREFIX`): one retained config per
  entity under `homeassistant/<component>/sc_bridge/<id>/config`, all on one "Star Citizen"
  device. Entities are available only while `sc/bridge/status` is `online`; `none` shows as
  unknown. Sensors only, never buttons or switches (section 6).

## 5. Milestones

1. [x] SDK + skeleton: the SDK is a git submodule at `vendor/starcitizen-sdk`, pinned to tag
   `sc-5.0.4`. Cargo project with the SDK crates as path dependencies, `sc-bridge` binary
   skeleton, integration tests against `sc-telemetry-mock` (frames arrive; a wrong passphrase
   gives `Unauthenticated`).
2. [x] Client + dump: config (`SCB_GAME_ADDR` / `--game-addr`, validated up front;
   passphrase only from `SCB_PASSPHRASE` or `.env`, never a flag, never logged), `Game` wraps
   `stream::spawn`, `ConnectionStatus` maps to `BridgeStatus`, `sc-bridge dump` prints frames,
   `sc-bridge actions` prints the action list (table or Markdown). Tested against the mock
   (`cargo run --example mock_game` runs it standalone). [x] Ran against the real game
   (2026-12-19, main menu): connected, 191 actions listed, frames decoded.
3. [x] State model on `sc-field-catalog`: `encode` (catalog rules to payloads), `fields`
   (selection), `alerts` (levels from catalog limits), `state::Tracker` (change detection,
   deadband, deferring rate limit, `none` on session loss, snapshot). Unit tests.
4. [x] MQTT publisher and `sc-bridge run`: rumqttc without TLS, retained status with `offline`
   last will, reconnect with backoff, full republish on reconnect. End-to-end tests against an
   in-process rumqttd broker.
5. [x] Commands on `sc/cmd/trigger` (off by default): required `source`, replayed retained
   messages refused, action must be in the game's live list, hold rules, `confirmed: true` for
   StarDeck's destructive actions, 200 ms debounce, result on `sc/cmd/result`, every command
   logged.
6. [x] HA discovery from the catalog, republished on HA birth.
7. [x] Windows deployment. CI builds the static `.exe` (cargo-xwin) and a static Linux binary
   (musl), lints both targets, and publishes them on `v*` tags. `sc-bridge service install`
   (`windows-service` crate) installs an auto-start service running as `LocalService`, with its
   own copy of the executable and a locked-down `.env` in `%ProgramData%\sc-bridge`, size-rotated log
   files, and restart on failure. `SCB_LOG_DIR` gives file logs to any command. Not done:
   Windows Credential Manager, since a `LocalService` service cannot read the player's stored
   credentials; the ACL-restricted `.env` covers it. [ ] Try the service on the gaming PC.
   `sc-bridge setup` asks for the broker and the passphrase, tests the broker and writes the
   `.env` (`--service` then installs the service). An Inno Setup installer
   (`installer/sc-bridge.iss`, built by CI on a Windows runner) wraps it: wizard pages, broker
   test, service install, Start menu "Configure", uninstall; releases carry it next to the
   portable zip. The service folder now has its own ACL (admins change, users read).
   [ ] Try the installer on the gaming PC.
   `sc-bridge demo` (2026-12-22): a scripted 3-minute lap (foot, flight, quantum, combat,
   landing, ground vehicle) from the SDK mock into MQTT, for trying displays without the game.
8. [x] ESPHome displays for Guition's ESP32-P4 panels, now in their own repo,
   [sc-lvgl-displays](https://github.com/jsenecal/sc-lvgl-displays) (split out 2026-12-19 with
   its history; it follows the contract in section 4): a complete HUD for the 10.1" JC8012P4A1 with flight, driving and
   on-foot pages chosen from `locomotion` and `veh_type`, and tiles that toggle their system
   with the catalog's action; a full landscape cockpit for the 7" JC1060P470 (shields and
   faces, hull, speed, quantum, ten annunciators, six command buttons that show the game's
   state); and a compact one for the 4.3" JC4880P443 (shields, hull, quantum, gear and lights). Shared base, per-board hardware files, relative layouts. Validated and compiled
   for all three; the 7" is flashed and live (the displays now live in sc-lvgl-displays).
9. [x] `docs/home-assistant.md`: entities (predictable `sc_<field_id>` ids through
   `default_entity_id`), the no-automated-actions rule, example automations (shields, quantum,
   missile, vitals, game session) and a dashboard card. [ ] Try them in Home Assistant.

## 6. Rules we must follow (Star Citizen Developer Terms, SDK `LICENSE`)

These are hard requirements, not suggestions:

- **No automated gameplay actions.** Commands may only come from a deliberate player input
  (a physical or touch button). "A display may update automatically in response to telemetry.
  That update must never trigger a gameplay action." So: no HA automation, script or ESPHome
  logic may ever publish to `sc/cmd/trigger` in reaction to telemetry. Enforced where the bridge
  can: commands are off by default, every command needs a `source` and is logged, the bridge
  publishes no Home Assistant button or switch entities (so HA automations have nothing to
  press), replayed retained commands are refused, and StarDeck's destructive actions need
  `confirmed: true` from an input that made the player confirm.
- Send only documented actions (the ones `ListTriggerableActions` returns).
- Free and non-commercial only.
- Do not log or commit the passphrase. `.env` is gitignored.
- Data locality: the terms say telemetry stays on the player's device and connected local
  peripherals unless the docs expressly permit a transfer. Decided (2026-12-19): the bridge
  publishes to the homelab's EMQX broker, for the player's own Home Assistant and displays,
  never off the home network.
- Do not vendor or redistribute more of the SDK than needed. Decided: the SDK is a git
  submodule pinned to a release tag, so the repo holds only a pointer and none of its files.
- Schemas can change each patch. Pin the SDK tag and read `SCHEMAS.md` on every game update.

## 7. Open questions

- ~~Where does the broker live?~~ Decided 2026-12-19: the cluster's EMQX (namespace `iot`,
  LoadBalancer on 1883), with a dedicated `sc-bridge` user and deny-by-default ACLs.
- ~~Full stream or derived states for HA?~~ Decided 2026-12-19: the field catalog minus force
  feedback and game debug, plus alert levels derived from the catalog limits. Configurable.
- ~~Topic layout?~~ Decided 2026-12-19: flat by catalog field id, `sc/state/<field_id>`.
- ~~MQTT over TLS?~~ Decided 2026-12-19: plain 1883 for now (EMQX accepts it with
  username/password; 8883 only serves EMQX's bundled demo certificate). Tracked as a feature
  request: https://github.com/jsenecal/sc-telemetry-bridge/issues/4
- ~~Exact action names?~~ Done: `docs/actions.md` lists the 193 actions from the snapshot in
  CIG's StarDeck plugin (`cig-oss/sc-stardeck-plugin`, matching SDK `sc-5.0.4`), with
  categories, holdable, StarDeck labels, the destructive "confirm" flag (eject, emergency exit,
  self-destruct, jettison) and the field each toggle mirrors. The game's live list stays the
  authority; diff it with `sc-bridge actions --format markdown` after game updates. Buttons for
  "confirm" actions must need a deliberate hold, like StarDeck's 1.5 s.
- ~~Testing without the game?~~ Decided: `sc-telemetry-mock` from the SDK, used directly in
  cargo tests. Capture files from real sessions can be replayed with it.
- ~~Which display?~~ Decided 2026-12-19: Guition ESP32-P4 panels (ESP32-C6 Wi-Fi): JC1060P470
  (7"), JC8012P4A1 (10.1") and JC4880P443 (4.3", reduced screen). The CYD config was dropped.
  The configs moved to their own repo, `jsenecal/sc-lvgl-displays`: different tools, CI and
  releases from the bridge; they share only the MQTT contract (section 4), so a change to it
  needs a matching change there.
- ~~Protos: commit or fetch?~~ Decided: git submodule `vendor/starcitizen-sdk` at a pinned tag.
  The SDK crates are path dependencies on it, so the submodule pin is the only SDK version.
- ~~Language?~~ Decided 2026-12-18: Rust, see section 2.

## 8. Definition of done (v1)

- `sc-bridge.exe run` on the gaming PC connects, survives game restarts and passphrase
  regeneration with clear status, and publishes the topics in section 4 at sane rates.
- HA shows ship sensors via discovery; one example automation changes a lamp colour on shield
  state.
- One display shows shields, hull, quantum, and has working gear and lights buttons.
- `cargo fmt --check` and `cargo clippy` clean, `cargo test` passes, README explains setup and the rules in section 6.
