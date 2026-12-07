#!/usr/bin/env bash
# Everything CI checks, in the same order. Run before every commit.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
