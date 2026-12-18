# sc-telemetry-bridge

Bridges the Star Citizen Game Telemetry API (Alpha 5.0) to MQTT for Home Assistant and ESP32
touch displays. Free, non-commercial, unofficial.

Status: scaffold. See `PLAN.md`.

## Important

Game actions are only ever sent in response to a deliberate player input (a button press).
Never wire a Home Assistant automation or any telemetry-driven logic to the command topic. This
is required by the Star Citizen Developer Terms.

## Quick start (once implemented)

```
uv sync
./scripts/fetch_protos.sh
./scripts/gen_stubs.sh
cp .env.example .env   # set SCB_PASSPHRASE from the game options
uv run sc-bridge run
```
