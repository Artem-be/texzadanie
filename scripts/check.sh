#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release --target-dir target
./target/release/sdd-coverage scan --requirements requirements.yaml --source ./src --tests ./tests --strict
