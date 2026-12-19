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
cargo build --release
```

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

## Quick start (once implemented)

```
cp .env.example .env   # set SCB_PASSPHRASE from the game options
sc-bridge run
```
