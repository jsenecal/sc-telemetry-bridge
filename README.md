# sc-telemetry-bridge

Bridges the Star Citizen Game Telemetry API (Alpha 5.0) to MQTT for Home Assistant and ESP32
touch displays. Free, non-commercial, unofficial.

Status: early development. See `PLAN.md`.

## Building

Written in Rust on top of CIG's SDK crates
([cig-oss/starcitizen-sdk](https://github.com/cig-oss/starcitizen-sdk)): the telemetry client,
the field catalog and the mock game server used in tests. The SDK is a git submodule at
`vendor/starcitizen-sdk`, pinned to the release tag matching the game version, and the crates
are path dependencies on it.

```
git clone --recurse-submodules --shallow-submodules <repo>
mise install        # Rust toolchain + protoc, pinned in mise.toml
cargo test
```

Release binaries are single static files (no runtime to install):

```
cargo build --release --target x86_64-unknown-linux-musl                # Linux
XWIN_ACCEPT_LICENSE=1 cargo xwin build --release --target x86_64-pc-windows-msvc   # Windows .exe
```

`cargo xwin` cross-compiles the Windows build from Linux. It downloads Microsoft's Windows SDK and
CRT, and `XWIN_ACCEPT_LICENSE=1` accepts Microsoft's licence for them.

CI (`.github/workflows/ci.yml`) runs fmt, clippy and tests, builds both binaries, then builds
the Windows installer from `installer/sc-bridge.iss` with Inno Setup on a Windows runner. It
uploads them as workflow artifacts (`sc-bridge-<sha>-linux-x86_64.tar.gz`,
`sc-bridge-<sha>-windows-x86_64-portable.zip`, `sc-bridge-<sha>-windows-x86_64-setup.exe`).
Pushing a `v*` tag also publishes them, with `SHA256SUMS`, as a GitHub release.

In an existing clone: `git submodule update --init --depth 1`.

To move to a new SDK release:

```
git -C vendor/starcitizen-sdk fetch --depth 1 origin tag <tag>
git -C vendor/starcitizen-sdk checkout <tag>
cargo test
git add vendor/starcitizen-sdk   # then read SCHEMAS.md for breaking changes
```

## Important

Game actions are only ever sent in response to a deliberate player input (a button press).
Never wire a Home Assistant automation or any telemetry-driven logic to the command topic. This
is required by the Star Citizen Developer Terms.

## Usage

On Windows, the simplest is the installer (next section). By hand:

```
sc-bridge setup             # asks for the broker and the passphrase, tests the broker, writes .env
sc-bridge run               # the bridge: game telemetry -> MQTT (+ Home Assistant discovery)
sc-bridge demo              # no game needed: a scripted 3-minute lap into MQTT (see below)
sc-bridge actions           # list the actions the game lets us trigger
sc-bridge actions --format markdown -o actions.md   # to a UTF-8 file (PowerShell's > writes UTF-16)
sc-bridge dump -n 5         # print five decoded frames (--compact for one line each)
```

Secrets are read only from the environment or `.env`, never from flags: `SCB_PASSPHRASE` (game)
and `SCB_MQTT_PASSWORD` (broker). Every other setting is in `.env.example` and in
`sc-bridge run --help`. Set `RUST_LOG=debug` for more logging, and `SCB_LOG_DIR` to also log
to files. A `.env` next to the executable is read too.

The log stays quiet while the game or the broker is away: one line when the connection drops
(or the bridge starts without it), nothing while it keeps retrying, and one line when it is back,
with how long it was away. Every attempt shows with `RUST_LOG=debug`. Log files rotate by size:
`sc-bridge.log` up to 10 MiB, then `sc-bridge.1.log` to `sc-bridge.5.log`, so at most 60 MiB.

MQTT topics: `sc/state/<field_id>` for each field of the SDK's field catalog (shields, gear,
qt_eta, oxygen, ...), `sc/alert/<field_id>` for fields with warning limits, `sc/bridge/status`,
`sc/actions`, `sc/events`, and the tracked contract (`sc/state/contract_title`, `_objective`,
`_progress`, `_ends_at`, ...). The full contract is in `PLAN.md` section 4. Home Assistant picks
everything up through MQTT discovery as one "Star Citizen" device; `docs/home-assistant.md`
lists the entities and has example automations: the room dims to starlight during a quantum
jump, an LED strip bleeds red with hull damage and strobes on a missile lock, amber work lights
while mining, a do-not-disturb mode while in game, and hours played per day.

Touch displays for the cockpit (Guition ESP32-P4 panels, 4.3" to 10.1", ESPHome and LVGL)
live in their own repo: [sc-lvgl-displays](https://github.com/jsenecal/sc-lvgl-displays).

`sc-bridge demo` plays a scripted lap through the SDK's mock game server and publishes it like
the real game would, so displays and Home Assistant can be tried without Star Citizen. One lap
takes 3 minutes and repeats: on foot and thirsty in an Area18 hangar, picking up boxes for a
tracked delivery contract, boarding and powering up a Cutlass, take-off (gear up, armistice
ends), climb out in NAV mode, a quantum jump to Crusader (spool, calibration, distance, ETA,
quantum fuel), mining a rock, a fight (hits, shield faces dropping, a missile, hull damage,
boost), landing at Orison (proximity, gear down), power-down, a short drive in an Ursa and on
foot again. It uses the broker settings of `.env`, so point it at a test broker or base topic
(`--base-topic demo`) if real displays should not see it. Buttons work against the mock: the
bridge checks and sends them as usual, and nothing reaches a game.

`sc-bridge setup` writes the `.env` next to the executable (`--env <path>` for another one),
keeping any line it does not set, so `.env.example` works as a starting point too. At the end it
offers to open the `.env` (Notepad on Windows, `$VISUAL` / `$EDITOR` elsewhere) for the settings
it does not ask about: published fields, refresh rate, Home Assistant discovery (on by default),
log folder. With `--service`, the service starts after the editor closes, with your edits.

### Windows installer

Each release has two Windows downloads:
- `sc-bridge-<version>-windows-x86_64-setup.exe`, the installer. It asks for the MQTT broker
  and the game telemetry passphrase, tests the broker, then installs the bridge as a Windows
  service (below) that starts with Windows. Run it again to update; it keeps your settings
  unless you choose to change them. The Start menu gets "Configure SC Telemetry Bridge" (change
  the settings later), a shortcut to the logs, and the uninstaller. Uninstalling asks whether to
  delete the settings and logs too. The installer is not code-signed, so Windows SmartScreen
  warns about it the first time: "More info", then "Run anyway".
- `sc-bridge-<version>-windows-x86_64-portable.zip`, the bare `sc-bridge.exe` for running it
  yourself from a console (`sc-bridge setup`, then `sc-bridge run`), or installing the service
  by hand.

### Windows service

The installer does this for you. By hand, to run the bridge in the background from boot,
without a console window, open an **administrator** prompt in the folder holding
`sc-bridge.exe` and your `.env`, then run:

```
sc-bridge.exe service install
```

or `sc-bridge.exe setup --service` to answer the setup's questions first. This command:
- copies the executable and the `.env` to `%ProgramData%\sc-bridge`, a folder only
  administrators can change;
- restricts that `.env` to the service account and administrators, because it holds the
  passphrase and the broker password;
- registers the service `sc-bridge` ("Star Citizen Telemetry Bridge"), which starts
  automatically, runs as the unprivileged `LocalService` account, and restarts after a failure;
- starts the service.

The bridge waits for the game: `sc/bridge/status` shows `game_offline` until you launch it.

- Logs: `%ProgramData%\sc-bridge\logs\sc-bridge.log` (and `.1.log` to `.5.log`, 10 MiB each).
- Changing settings: `sc-bridge.exe setup --service` from an administrator prompt (it restarts
  the service), or edit `%ProgramData%\sc-bridge\.env` as administrator and restart the
  service (`sc stop sc-bridge` and `sc start sc-bridge`, or `services.msc`).
- Upgrading: run `service install` again from the new version's folder. It stops the service,
  replaces the executable, keeps the `.env`, and starts the service again.
- Removing: `sc-bridge.exe service uninstall`. `%ProgramData%\sc-bridge` stays; delete it to
  remove the config and logs.

### Commands

With `SCB_ENABLE_COMMANDS=true` (and trigger actions enabled in the game), a button publishes to
`sc/cmd/trigger`, not retained:

```json
{"action": "v_toggle_landing_system", "source": "cyd-cockpit/gear"}
```

`source` is required and logged. `hold_ms` holds a holdable action (up to 10 s). Eject,
emergency exit, jettison and self-destruct also need `"confirmed": true`, sent only after the
input made the player confirm (StarDeck uses a 1.5 s hold). The answer comes on
`sc/cmd/result`. Actions and their names are listed in `docs/actions.md`.

Without the game, run the SDK's mock server and point the bridge at it:

```
cargo run --example mock_game            # prints its address; passphrase "mock-passphrase"
SCB_GAME_ADDR=<address> SCB_PASSPHRASE=mock-passphrase cargo run -- dump -n 3
```

## Licence

The code in this repository is under the MIT licence (`LICENSE`). The binaries also contain CIG's
SDK crates (`vendor/starcitizen-sdk`), which come under the Star Citizen Developer Terms and
Licence (`vendor/starcitizen-sdk/LICENSE`): free, non-commercial Star Citizen projects only.
