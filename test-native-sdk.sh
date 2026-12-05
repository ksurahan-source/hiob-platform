#!/bin/sh
set -eu
cd "$(dirname "$0")"
: "${VIRTUAL_ENV:?run this check with uv run}"
export PYO3_PYTHON="$VIRTUAL_ENV/bin/python"
base_bin=$(sed -n "s/^home = //p" "$VIRTUAL_ENV/pyvenv.cfg")
export PYTHONHOME="$(dirname "$base_bin")"
for site in "$VIRTUAL_ENV"/lib/python*/site-packages; do
    export PYTHONPATH="$site:$PWD"
    if test "${HIOB_INSTALLED_WHEEL_ONLY:-}" = 1; then export PYTHONPATH="$site"; fi
done
cargo test --locked --manifest-path hiob_platform/native/Cargo.toml --no-default-features --features sdk-check --test imports --test sdk -- --test-threads=1
