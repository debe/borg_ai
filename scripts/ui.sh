#!/usr/bin/env bash
# Builds the borg web page (crates/borg-web/ui, Leptos) into crates/borg-web/dist, which borg-web embeds, and records
# the hash of its sources so scripts/check.sh can tell a stale dist/ from a fresh one.
#
# usage: scripts/ui.sh [--check]   (--check: only compare the hash, build nothing)
set -euo pipefail
cd "$(dirname "$0")/../crates/borg-web/ui"

# Sorted bytewise (LC_ALL=C): a locale's collation orders `views/cube.rs` and `views/cube/` differently, and
# the hash must be the same on every machine.
# sha256sum is GNU's (macOS has it from 15 on); shasum -a 256 prints the same.
sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum; else shasum -a 256; fi; } # portable: shasum fallback
hash() { cat Cargo.toml Cargo.lock Trunk.toml index.html $(find src -name '*.rs' | LC_ALL=C sort) | sha256 | cut -d' ' -f1; }

if [ "${1:-}" = "--check" ]; then
    if [ "$(hash)" != "$(cat ../dist/.source-hash 2>/dev/null)" ]; then
        echo "crates/borg-web/dist is stale: run scripts/ui.sh and commit it" >&2
        exit 1
    fi
    exit 0
fi
# Paths in panic locations are written relative to $HOME, so the committed wasm names no home directory.
RUSTFLAGS="--remap-path-prefix=$HOME=~ ${RUSTFLAGS:-}" trunk build --release
hash > ../dist/.source-hash
