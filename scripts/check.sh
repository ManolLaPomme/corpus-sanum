#!/bin/sh
# The full build check: formatting, lints (no clock, no network in the core),
# every test (with the long ones in release), licences, phone targets.
# Fails at the first problem.
set -eu
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude corpus-stress
# Long tests, optimised: 1 000 sync scenarios, 50 kills, ten years of data.
cargo test --release -p corpus-core --test sync_sim
cargo test --release -p corpus-stress -- --nocapture
if command -v cargo-deny >/dev/null 2>&1; then
    cargo deny check licenses bans sources
else
    echo "cargo-deny not installed: licences are still checked by the attributions test"
fi
# The core must build for the phones (needs `rustup target add` of both targets).
for t in aarch64-linux-android aarch64-apple-ios; do
    if rustup target list --installed 2>/dev/null | grep -q "^$t\$"; then
        cargo check -p corpus-core -p corpus-i18n --target "$t"
    else
        echo "target $t not installed: skipped"
    fi
done
echo "all checks passed"
