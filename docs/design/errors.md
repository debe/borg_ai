# Errors

Scope: production code, meaning the lib and bin targets. Code under `#[cfg(test)]`, `tests/`, `benches/` and `examples/` is out of scope, and tests keep `unwrap`/`expect`. Existing examples to follow: `fence::FenceError` (crates/borg/src/fence.rs), `forget::{FileError, ForgetError}` with the `at_file` helper (crates/borg/src/forget.rs), and `QuarantineError` (crates/borg-mesh/src/origin.rs).

## 1. No panics in production

- No `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!` or `unimplemented!`. Do not hide one with `#[allow]` or `#[expect]`.
- Gate: `cargo clippy --workspace --lib --bins --message-format=short -- -A clippy::all -W clippy::unwrap_used -W clippy::expect_used -W clippy::panic -W clippy::unreachable -W clippy::todo -W clippy::unimplemented` reports 0. Feature-gated code (borg-search `seekstorm`/`vectors`) also needs `cargo check -p borg-search --features seekstorm,vectors --bins`.
- Replacements:
  - Locks: `.lock().unwrap_or_else(std::sync::PoisonError::into_inner)` (as in `fence::waits()`). Same for `Mutex::into_inner()`. Use a typed error only when the guarded data is more than plain data.
  - Literal regex: `static RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"...").ok());`. Use it as `RE.as_ref().is_some_and(|r| r.is_match(s))`, `RE.iter().flat_map(|r| r.find_iter(s))`, or `match RE.as_ref() { Some(r) => r.replace_all(s, ..), None => Cow::Borrowed(s) }`.
    - "Degrades safely" depends on the regex's job. A detector or classifier that fails to build matches nothing. A redactor (notes.rs secret patterns, `TOKENISH`) that fails to build must redact the whole value, never pass it through.
    - Every module with literals gets `#[test] fn literals_build()`, which asserts that each `RE.is_some()`.
  - Dynamic regex (config or user input): `Regex::new(&p)` returns a typed error or the module's documented fallback. Never use a second `unwrap` as the fallback (assimilate_dir.rs `glob` once did).
  - Fixed-width slices: write `h.as_bytes().first_chunk::<16>().copied().unwrap_or_default()`, not `[..16].try_into().expect(..)`.
  - `"0.0.0.0:0".parse().unwrap()` becomes `SocketAddr::from(([0, 0, 0, 0], 0))`.
  - `serde_json::to_string/to_vec(..).unwrap()`:
    - in module code: `?` into the module error (`Json(#[from] serde_json::Error)`);
    - inside an `io::Result` fn: `.map_err(io::Error::from)`;
    - fixed JSON values: build with `serde_json::json!`, not `from_str(literal).expect`.
  - `v.last_mut().expect("just pushed")`: build the element before pushing, or use `if let Some(last) = v.last_mut()`.
  - `unreachable!` after a loop: restructure so the loop returns. If the loop has a real bound, return a typed error when it is reached.
  - `cfg!(test)` branches that hold an `expect`: move them into `#[cfg(test)]` items.
  - Bin argument parsing (`args[3].parse().expect("before_ms")`): use a variant such as `BadArg { name: &'static str, value: String }`.
- Slice indexing (`args[4]`, `[..16]`) can still panic. It is not part of this gate, but prefer `.get()` wherever you touch it.

## 2. Error types

- One enum per module, or one per domain where modules share failures. Name it `<Domain>Error`: `GitError` (handoff/git.rs), `ConfigError` (collective.rs), `VectorsError`, `InviteError`, `MembershipError`, `SyncError`.
  - Define it in the module that returns it, below that module's pub fns. Give it the same visibility as the fns that return it.
  - No crate-wide catch-all `Error`. A bin has one top-level enum in its main.rs.
- `#[derive(Debug, thiserror::Error)]`. Variants carry what a reader needs as fields: path, id, line number, git args, store dir.
  - Keep causes with `#[source]`. Use `#[from]` only when the source alone identifies the case and no context is lost; otherwise use a path helper, `fn at(path: &Path) -> impl FnOnce(io::Error) -> XError + '_` (forget.rs `at_file`).
  - A lower layer's error is wrapped as `Git(#[from] GitError)`. Use `#[error(transparent)]` when the text must stay the lower layer's.
- No stringly variants (`Other(String)`, `Msg(String)`), and no `.map_err(|e| e.to_string())`.
  - External tool output is data, not a message: `GitFailed { args, stderr: String }`, or the curl exit status.
  - Today's `(String, i32)` tuple errors (queen.rs and others) become an enum with `fn code(&self) -> i32`.
- Messages: the `#[error]` text reproduces today's text byte for byte, including `{}: {e}` path prefixes. Write it as `#[error("{}: {source}", path.display())]`, and the edge prints `{e}`, not the whole chain, so nothing is printed twice. Behaviour preservation overrides err-lowercase-msg.
  - Former panics get a new message: lowercase, no trailing period, wording taken from the `expect` text or the nearby messages.
- Keep errors small and lazy (they sit on hot paths):
  - Aim for at most about 5 words (40 bytes) per enum. Box larger payloads (`Box<FileError>`). Use `&'static str` for fixed words.
  - On per-line or parse paths, assert the size: `const _: () = assert!(std::mem::size_of::<XError>() <= 40);`.
  - Build errors only on failure: `map_err(at(path))`, `ok_or_else(..)`. No `format!` on success paths. Per-line parsers put a line number or offset in the error, never a copy of the line.
- Every pub fn that returns `Result` gets a `# Errors` doc section (`-W clippy::missing_errors_doc` reports 0).
- Dependencies:
  - `thiserror = "2"` is in `[workspace.dependencies]`.
  - borg-ai, borg-mesh, borg-search (seek.rs and its bins) and borg-eval (its bins) use it.
  - borg-trace does not need it: only literal regexes plus one `io::Error::from(serde_json::Error)`.
  - borg-web does not need it until it has its own enum; `minds()` returns collective's `ConfigError`.
  - No anyhow anywhere.

## 3. Store writes and the fence

- Every write still goes through the fence helpers: `fence::write`, `fence::append`, `fence::shared`/`around`/`exclusive`/`exclusive_within`. A refactor never swaps one for a direct `std::fs::write`.
- `FenceError` converts into an `io::Error` of kind `ResourceBusy`, and `fence::refused(&io::Error)` downcasts it.
  - Never turn such an `io::Error` into a string. Keep it as `#[source] io::Error`, and add `fn refused(&self) -> bool` where a caller branches on it (sweep.rs).
  - Code that takes a fence gets a `Fence(#[from] FenceError)` variant.

## 4. Edges decide, explicitly

- Hooks (hook.rs, harness adapters, listen.rs, check_async.rs) fail open.
  - Every error is handled inside the hook: matched, logged where it is logged today, and answered as today. No `?` out of `hook::main`.
  - Exit codes stay as today. Never add an exit 2 or a new `"decision":"block"`.
  - A former panic on a hook path becomes the fail-open path.
- CLI: `borg <cmd>` dispatches from crates/borg/src/main.rs to `module::main(rest) -> i32`, and that `main` is the edge.
  - Shape: `match run(..) { Ok(..) => 0, Err(e) => { eprintln!("borg <cmd>: {e}"); e.code() } }`, with today's text and exit codes (1 for a failure, 2 for usage, wherever they are today).
  - main.rs stays a router.
- borg-mesh: `run()` returns a top-level `MeshError` in main.rs whose Display equals today's text. `main` prints `borg mesh: {e}` and exits 1.
  - The daemon and serve loop (daemon.rs, `Event::{Served, Synced, Gate}`) carry the typed error, log the same line (`borg mesh: {peer}: {e} (backing off)`) and continue or back off as today.
- Eval and search binaries (borg-eval, borg-search bins): `fn main() -> ExitCode` over `run() -> Result<(), BinError>`.
  - Former `expect` texts become variant messages. Exit code 1 replaces the panic's 101.
  - Only a binary may hold another crate's error as `#[source] Box<dyn std::error::Error + Send + Sync>`, and only while that type is still changing in the same wave.
- borg-web: handler errors keep today's HTTP status and body.

## 5. Behaviour and verification

- No change to any user-visible message, exit code, file written or wire format. The only exception is a former panic, which becomes a clean error.
- A pub fn whose error type changes keeps a Display identical to the old String. That way, callers that only print (`{e}`), discard (`.ok()`, `let Ok(..) else`) or format the error still compile unchanged.
- Callers that `?` the error into another `Result<_, String>` will break. If such a caller lives in another group's file, leave it for the integrator.
- Per change:
  - `cargo check -p <crate>`;
  - `cargo test -p <crate> --lib <module>` for the touched modules only;
  - the panic gate above for that crate;
  - a `literals_build` test wherever literals moved to `Option`.
- `df -h /` before big builds; stop under 20G free. Never set `CARGO_TARGET_DIR`.

## 6. Enforcement

- The workspace denies the panic lints for every crate (`[workspace.lints.clippy]` in Cargo.toml: `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, `unimplemented` = "deny"); every crate's Cargo.toml has `[lints] workspace = true`.
- clippy.toml sets `allow-unwrap-in-tests`, `allow-expect-in-tests` and `allow-panic-in-tests`: `#[test]` fns and `#[cfg(test)]` modules may unwrap, expect and panic. Clippy has no such option for `unreachable!`: a test writes `panic!("...")` instead.
- Clippy counts helper fns of integration tests, benches and examples as production code. Each crate root under `tests/`, `benches/` and `examples/` therefore states that it is out of scope, once, at the top: `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]`. That is the only place such an allow may stand; never in `src/`.
- `cargo clippy --workspace --all-targets -- -D warnings` passes, and so do `cargo clippy -p borg-search --features seekstorm,vectors --all-targets -- -D warnings` and `cargo clippy -p borg-ai --no-default-features --all-targets -- -D warnings`.
