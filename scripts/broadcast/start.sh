#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../.."
exec cargo run --locked -p hookecho --bin hookecho -- --broadcast "${BROADCAST_PORT:-4388}"
