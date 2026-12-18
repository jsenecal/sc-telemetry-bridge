#!/usr/bin/env bash
# Fetch the telemetry protos from CIG's SDK at a pinned tag.
set -euo pipefail

SDK_TAG="${SDK_TAG:-sc-5.0.4}"
BASE="https://raw.githubusercontent.com/cig-oss/starcitizen-sdk/${SDK_TAG}/crates/sc-telemetry-proto/proto"
DEST="$(dirname "$0")/../proto/sc/game/telemetry/v1"

mkdir -p "$DEST"
for f in api.proto types.proto; do
  curl -fsSL "${BASE}/sc/game/telemetry/v1/${f}" -o "${DEST}/${f}"
done
echo "Fetched protos at ${SDK_TAG} into ${DEST}"
