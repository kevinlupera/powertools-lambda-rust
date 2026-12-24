#!/usr/bin/env bash
# Builds both shop functions for Lambda and tries the whole shop in Floci.
# Needs Floci on localhost:4566, musl-gcc (apt install musl-tools), the
# x86_64-unknown-linux-musl target and Python with boto3.
set -euo pipefail
cd "$(dirname "$0")/../../.."
CC_x86_64_unknown_linux_musl="${CC_x86_64_unknown_linux_musl:-musl-gcc}" \
  cargo build --release --target x86_64-unknown-linux-musl -p shop-api -p shop-worker
PYTHON="${PYTHON:-python3}"
"$PYTHON" examples/shop-core/floci/deploy.py
"$PYTHON" examples/shop-core/floci/test.py
