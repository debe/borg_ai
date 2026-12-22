#!/usr/bin/env bash
# Release checks: shell scripts portable to macOS (scripts/portable.sh), formatting, lints, the workspace
# tests, the vectors build's tests and, when node 23.6+ or bun is installed, every adapter test file (the
# omp and opencode adapters', opencode's TUI plugin's, the shared fold's and the adapter harnesses'
# conformance suite), then a publish dry run of every crate (needs the network). Stops at the first step
# that fails; a step of cargo tests runs every suite first, so one CI run names all its failures.
#
# usage: scripts/check.sh
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n==> %s\n' "$*"; }

# First: a bash-4 builtin or a GNU-only flag fails macOS CI only after its build, so fail it here.
step "shell scripts: nothing macOS (bash 3.2, BSD tools) lacks (scripts/portable.sh)"
scripts/portable.sh

step "cargo fmt --check"
cargo fmt --all --check
# Optional borg-eval modules (crates/borg-eval/build.rs) are skipped by cargo fmt; check them directly.
for f in crates/borg-eval/src/preempt.rs crates/borg-eval/src/queen_replay.rs crates/borg-eval/src/queen_test.rs; do
    if [ -f "$f" ]; then rustfmt --check --edition 2024 "$f"; fi
done

step "borg web page: crates/borg-web/dist built from the current sources"
scripts/ui.sh --check

# The page is its own workspace (wasm32): lint it for the browser, and run its tests natively (the Cube's
# scene, painter and model are plain Rust; a warm frame must allocate nothing).
step "borg web page: cargo fmt, clippy (wasm32, -D warnings) and tests (crates/borg-web/ui)"
cargo fmt --manifest-path crates/borg-web/ui/Cargo.toml --check
cargo clippy --manifest-path crates/borg-web/ui/Cargo.toml --target wasm32-unknown-unknown -- -D warnings
cargo clippy --manifest-path crates/borg-web/ui/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/borg-web/ui/Cargo.toml

step "cargo clippy (workspace, all targets, -D warnings)"
cargo clippy --workspace --all-targets -- -D warnings

step "cargo clippy -p borg-ai --no-default-features (all targets, -D warnings)"
cargo clippy -p borg-ai --all-targets --no-default-features -- -D warnings

# The build leaves gigabytes of binaries the disk is still writing back, which holds the tests' git calls
# for tens of seconds: tests start once it is on disk (sync).

step "cargo test --workspace"
cargo test --workspace --no-run
# In CI the dependencies are now worth caching even if a test fails or the run is cancelled (rust-cache's
# post step reads this). Not earlier: a cache is never replaced under its key, so half a build would stay.
if [ -n "${GITHUB_ENV:-}" ]; then echo "CACHE_ON_FAILURE=true" >> "$GITHUB_ENV"; fi
sync
cargo test --workspace --no-fail-fast

step "harness architecture gates (scripts/arch.sh; rows of a missing tool are skipped)"
scripts/arch.sh

# The lean build (no vectors) differs only where code is cfg(feature = "vectors"): its unit tests, and the
# command surface of the lean binary. The other integration suites never branch on the feature and ran above.
step "cargo test -p borg-ai --no-default-features (lib, cli_surface)"
cargo test -p borg-ai --no-default-features --lib --test cli_surface --no-run
sync
cargo test -p borg-ai --no-default-features --lib --test cli_surface --no-fail-fast

# The adapter contract tests drive the borg just built, wherever cargo puts it (the conformance suite
# fails without one). They are TypeScript run directly by `node --test` (Node 23.6+ strips types by
# default) or by bun.
cargo build -p borg-ai
# The adapters give borg 5 s per call: a binary still being written back fails their first tests (see above).
sync
BORG_TEST_BIN="$(cargo metadata --format-version 1 --no-deps | sed -E 's/.*"target_directory":"([^"]*)".*/\1/')/debug/borg"
export BORG_TEST_BIN
# Every adapter test file, found rather than listed, so a new one is never left out; one file at a time,
# as each gives borg its budgets per call.
# A read loop, not mapfile: macOS runs bash 3.2, which has no mapfile.
adapter_tests=()
while IFS= read -r t; do adapter_tests+=("$t"); done < <(find adapters -name '*.test.ts' -not -path '*/node_modules/*' | sort)
if command -v node >/dev/null 2>&1 && node -e 'const [a, b] = process.versions.node.split(".").map(Number); process.exit(a > 23 || (a === 23 && b >= 6) ? 0 : 1)'; then
    step "adapter tests and the harness conformance suite (node --test): ${adapter_tests[*]}"
    node --test --test-concurrency=1 "${adapter_tests[@]}"
elif command -v bun >/dev/null 2>&1; then
    # node is the gate's runner; bun runs what it can load: tui.test.ts needs node:module's
    # stripTypeScriptTypes, which bun lacks.
    bun_tests=()
    for t in "${adapter_tests[@]}"; do
        case $t in */tui/tui.test.ts) ;; *) bun_tests+=("$t") ;; esac
    done
    step "adapter tests and the harness conformance suite (bun test, without tui.test.ts): ${bun_tests[*]}"
    bun test "${bun_tests[@]}"
else
    step "adapter tests SKIPPED: neither node 23.6+ nor bun found"
fi

# Each published crate is packaged and built as crates.io would see it, the workspace's own crates from
# a local overlay: a file left out of `include` or a dependency without a version fails here, not at the
# tag. --allow-dirty lets it check uncommitted work; the release workflow runs it on the tag's checkout.
step "cargo publish --dry-run --workspace --locked"
cargo publish --dry-run --workspace --locked --allow-dirty

step "all checks passed"
