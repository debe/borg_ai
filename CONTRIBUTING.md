# Contributing

Bug reports, measurements and patches are welcome. Open an issue first for anything larger than a
small fix, so we can agree on the shape before you write it.

## Build and test

You need Rust 1.91 or newer, and Node 23.6+ or bun for the adapter tests. On macOS, if `esaxx-rs`
cannot find the C++ headers, set `CXXFLAGS="-isystem $(xcrun --show-sdk-path)/usr/include/c++/v1"`.

```sh
scripts/check.sh      # what CI runs, plus the tool-backed gates; must pass before a change lands
```

It stops at the first step that fails; a step of cargo tests runs every suite first. In order:

1. `scripts/portable.sh`: the shell scripts macOS runs use nothing macOS's bash 3.2 and BSD tools
   lack, such as `mapfile` or GNU `sed -i`. It reads `scripts/*.sh` but itself and the tests' fixture
   files with a `sh` or `bash` first line (under 64 KiB), comment lines aside. It runs first, because
   macOS CI would otherwise fail on them only after its build. A guarded use (a fallback, such as
   `sha256sum` else `shasum`) ends in `# portable: <why>`;
2. `cargo fmt --all --check` (`max_width = 160`);
3. `scripts/ui.sh --check`: `crates/borg-web/dist` matches the Leptos sources in `crates/borg-web/ui`
   (rebuild with `scripts/ui.sh` after a UI change; it needs trunk);
4. `cargo clippy --workspace --all-targets -- -D warnings`, and the same for
   `-p borg-ai --no-default-features`;
5. `cargo test --workspace`;
6. `scripts/arch.sh`, the architecture gates below;
7. `cargo test -p borg-ai --no-default-features`;
8. the adapter tests and the harness conformance suite (`node --test adapters/...`).
9. `cargo publish --dry-run --workspace --locked`: every published crate packages and builds as
   crates.io would see it (needs the network).

Single parts, while you work:

```sh
cargo test --workspace
cargo test -p borg-ai --no-default-features             # the lean build, without vectors
node --test adapters/omp/borg.test.ts                   # adapter tests need target/debug/borg
node --test adapters/opencode/borg.test.ts
node --test adapters/opencode/tui/tui.test.ts           # opencode's TUI plugin; Node only, not bun
node --test adapters/conformance/conformance.test.ts    # harness conformance; declarations and wake tests sit beside it
cargo run -p borg-web --example demo_store -- /tmp/borg-demo   # a made-up team store for the web page
python3 scripts/figures.py                              # regenerates the figures in docs/img
```

CI runs `scripts/check.sh` on Linux and macOS for every push to main. It does not run on pull
requests, so run it yourself and say in the pull request that it passed.

## Code layout

| Path | What |
|---|---|
| `crates/borg` | The product (crate `borg-ai`, binary and library `borg`). `assets/` holds the skill and the adapters it compiles in |
| `crates/borg-mesh` | Peer sync, membership and presence over iroh; separate so the hook binary stays small |
| `crates/borg-trace` | Parses Claude Code and omp transcripts |
| `crates/borg-web` | `borg web`; `dist/` is its built Leptos client (`ui/`), committed |
| `crates/borg-eval`, `crates/borg-search`, `eval/` | Eval harness and benchmarks; not shipped |
| `adapters/omp`, `adapters/opencode` | TypeScript adapters, compiled into `borg` (`borg.ts` links to `crates/borg/assets/adapters/`) |
| `adapters/codex` | How the Codex hooks are wired and what they miss |
| `adapters/conformance` | The harness conformance suite ([Harnesses](docs/harnesses.md)) |
| `plugins/borg`, `plugins/opencode` | The setup plugins ([As a plugin](docs/configuration.md#as-a-plugin)); `.claude-plugin/marketplace.json` lists the first, npm serves the second. Both hold the same `SKILL.md` |
| `skills/borg` | The skill `borg install` copies into each harness (a link to `crates/borg/assets/skills/borg`) |
| `docs/design` | Decisions behind the code: [errors](docs/design/errors.md), [constants](docs/design/constants.md) |
| `reports/` | Measured results |

## Releasing

Every crate shares the workspace version, and the workspace's own path dependencies are pinned `=` to
it, so the crates are released together. Each change set that ships bumps the version and opens its
CHANGELOG section as "## X.Y.Z (unreleased)"; release notes collect there until the release.

That section becomes the GitHub release notes, so keep it short and readable:
- Open with one sentence on what the release is about.
- Use `Added`, `Changed`, `Fixed` and `Removed`, plus `Upgrading` when users must do something.
- Give each entry one or two lines from the user's side: what changed and what to do about it.
- Leave out file names, internal constants and eval statistics; they belong in the docs.
- Link docs with absolute GitHub URLs, so the links also work in the release notes.
- Aim for 100–250 words per release.

A release is made from your machine with `scripts/release.sh`, as in libpetri. Pushing a tag on its
own publishes nothing to crates.io.

1. `scripts/release.sh --dry-run X.Y.Z` on an up-to-date main sets the version, if it isn't set
   already (workspace version, every `=` pin, the plugins' manifests, `Cargo.lock`), and runs `scripts/check.sh`. It commits
   nothing.
2. `scripts/release.sh X.Y.Z` does the same, then:
   - dates the CHANGELOG section and commits `release: X.Y.Z`;
   - publishes borg-trace, borg-ai, borg-mesh and borg-web to crates.io in dependency order. A
     re-run after a partial publish skips the crates already there.
   - tags `vX.Y.Z`, pushes main and the tag, and creates a draft GitHub release whose notes are the
     CHANGELOG section;
   - publishes `borg-opencode` to npm, skipping a version npm already has.

   It needs `cargo login`, `npm login` and an authenticated `gh`.
3. The tag starts the release workflow: it builds the Linux and macOS tarballs, attaches them with
   their sha256 files to the draft and publishes the release. `scripts/install.sh` therefore never
   sees a latest release without its tarballs.
   A tag can be pushed ahead of the crates. Date the CHANGELOG section in the commit you tag; the
   tag's workflow run then only builds. `scripts/release.sh X.Y.Z` later publishes from that tag and
   creates the draft without a new commit, then re-runs the workflow on the tag.
4. Run `scripts/install.sh` from that release in a clean home, then `borg doctor`.

The workflows pin every action to a commit SHA, with the release in a comment. To bump one, resolve
the new tag with `gh api repos/<owner>/<action>/commits/<tag> --jq .sha`.

## Architecture gates

`scripts/arch.sh` measures the harness abstraction and fails when a gate fails. It needs lizard,
cargo-coupling and rust-code-analysis-cli; a missing tool skips its rows with a note. CI installs none
of them and clones without history, so there only M1 and M2 are enforced (and `harness_arch.rs` checks
them again); run the others locally, with the base commit in your clone for the before column.

| Gate | Limit |
|---|---|
| M1: harness-name branches outside `src/harness/` | 0 |
| M2: places listing harness names outside `src/harness/` | 0 |
| M5: dependency cycles through `harness::*` | 0 |
| M7: CCN of any function in `src/harness/` | ≤ 10 |
| M9: CCN of the hook's per-event functions (`hook.rs`) | ≤ 15 |
| M10: functions in `install.rs`, tests aside | < 40 |

[Harnesses](docs/harnesses.md) explains them and how to add an agent.

## The metric bar

Every new or changed function meets these limits, measured, not guessed:

- **lizard** (`lizard -l rust`): cyclomatic complexity ≤ 10, ≤ 60 lines of code, ≤ 5 parameters, and
  no new `lizard -C 15` warnings.
- **rust-code-analysis-cli:** cognitive complexity ≤ 15 per function. The maintainability index of a
  file you touch does not drop.
- **clippy pedantic** (`cargo clippy -- -W clippy::pedantic`): no new warnings in the files you change.
- **cargo-coupling:** no new dependency cycles.

Compare against `main` before and after your change, and put the numbers in the pull request.

## Docs

The README and the pages in `docs/` follow Borg's three features, in this order: knowledge and learning,
messaging, scheduling. State the fact first, in plain, short sentences. Leave version history to the
changelog and internals to the code. README links are absolute, because crates.io shows the page too.

## Style

- **Hooks fail open.** A missing binary, a bad config, an unreachable model or a locked file lets the
  agent continue untouched. A hook never blocks on the network.
- **Dry run before writes.** A command that changes files outside borg's stores prints the diff and
  writes only with `--apply`, with a backup.
- **Hand-rolled argument parsing**, as in the existing commands; no CLI framework.
- **Terse module docs:** a `//!` paragraph that says what the module does and why, then the code.
- **Tests next to the code** (`#[cfg(test)]`) and CLI tests in `crates/*/tests/`. A change of
  behaviour comes with a test that fails without it.
- **Defaults change only with evidence.** A new default needs a rule written before the measurement
  and the result; see the reports in `reports/`.
- **The skill stays in step with the CLI.** `crates/borg/tests/skill_cli.rs` checks that every command
  and flag the `borg` skill names exists; update `crates/borg/assets/skills/borg` with the CLI.

## License

By contributing you agree that your contribution is licensed under MIT OR Apache-2.0, like the rest
of the project.
