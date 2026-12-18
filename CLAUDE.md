# CLAUDE.md

Read `PLAN.md` first. It holds the API summary, architecture, MQTT contract, milestones, the
rules from the Star Citizen Developer Terms, and open questions.

## Conventions

- Python 3.12+, managed with uv. `uv sync`, `uv run ...`.
- ruff for lint and format: `uv run ruff check . && uv run ruff format .`
- pytest for tests: `uv run pytest`
- asyncio throughout. Type hints everywhere.
- Config via pydantic-settings, env prefix `SCB_`, `.env` supported. Never log the passphrase.
- Generated gRPC stubs go in `src/sc_telemetry_bridge/_pb/` and are not hand-edited.

## Hard rules

- Never add code that triggers a game action in response to telemetry. Actions come only from
  an explicit player input on the command topic. See PLAN.md section 6.
- Only send actions returned by `ListTriggerableActions`.
- Do not commit `.env` or any passphrase.

## Workflow

- Work milestone by milestone (PLAN.md section 5). Update the status line and tick items in
  PLAN.md as they land.
- Ask before deciding the open questions in PLAN.md section 7; record the decision there.
