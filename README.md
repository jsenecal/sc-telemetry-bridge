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

CI (`.github/workflows/ci.yml`) runs fmt, clippy and tests, then builds both binaries and uploads
them as workflow artifacts (`sc-bridge-<sha>-linux-x86_64.tar.gz`,
`sc-bridge-<sha>-windows-x86_64.zip`). Pushing a `v*` tag also publishes them, with
`SHA256SUMS`, as a GitHub release.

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

```
cp .env.example .env        # set SCB_PASSPHRASE from the game options
sc-bridge actions           # list the actions the game lets us trigger
sc-bridge actions --format markdown > docs/actions.md
sc-bridge dump -n 5         # print five decoded frames (--compact for one line each)
```

The passphrase is read only from `SCB_PASSPHRASE` (environment or `.env`), never from a flag.
`SCB_GAME_ADDR` (or `--game-addr`) sets the game address, default `127.0.0.1:2942`. Set
`RUST_LOG=debug` for more logging.

Without the game, run the SDK's mock server and point the bridge at it:

```
cargo run --example mock_game            # prints its address; passphrase "mock-passphrase"
SCB_GAME_ADDR=<address> SCB_PASSPHRASE=mock-passphrase cargo run -- dump -n 3
```

`sc-bridge run` (the MQTT bridge itself) comes in later milestones, see `PLAN.md`.
