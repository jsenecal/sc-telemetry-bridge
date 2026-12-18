#!/usr/bin/env bash
# Generate Python gRPC stubs from proto/ into src/sc_telemetry_bridge/_pb/.
# TODO: generated files use absolute imports (sc.game.telemetry.v1...). Either keep the package
# layout under _pb and add _pb to sys.path, or post-process imports. Pick one and document it.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${ROOT}/src/sc_telemetry_bridge/_pb"
mkdir -p "$OUT"

uv run python -m grpc_tools.protoc \
  -I "${ROOT}/proto" \
  --python_out="$OUT" --pyi_out="$OUT" --grpc_python_out="$OUT" \
  "${ROOT}/proto/sc/game/telemetry/v1/types.proto" \
  "${ROOT}/proto/sc/game/telemetry/v1/api.proto"
echo "Stubs generated in ${OUT}"
