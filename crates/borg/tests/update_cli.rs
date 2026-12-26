//! `borg update` and the prompt hook's release check as processes, against `file://` fixtures: a
//! release feed (`BORG_RELEASES_URL`), a release tarball of stub binaries and its `.sha256`
//! (`BORG_DOWNLOAD_URL`), a stub `cargo` on PATH. The binaries replaced live in a temporary install
//! directory named by `BORG_BIN`, so no test touches a real `~/.cargo/bin` or `~/.local/bin`, and none
//! reaches GitHub.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The release version every fixture serves: newer than any borg this test builds.
const LATEST: &str = "99.0.0";

fn tmp(name: &str) -> PathBuf {
    // Not under target/: a borg there is a development build, which `borg update` never replaces.
    let d = std::env::temp_dir().join(format!("borg-update-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for sub in ["home", "store", "bin", "feed", "dl", "inst"] {
        std::fs::create_dir_all(d.join(sub)).unwrap();
    }
    d
}

/// The release target scripts/install.sh picks here, as update.rs does; None where no release exists.
fn target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") if !cfg!(target_env = "musl") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") if !cfg!(target_env = "musl") => Some("aarch64-unknown-linux-gnu"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        _ => None,
    }
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A stub binary `name` that logs each run's arguments to `$UPDATE_LOG` as `<name>@<tag> <args>`.
fn stub(path: &Path, name: &str, tag: &str) {
    script(path, &format!("echo \"{name}@{tag} $*\" >> \"$UPDATE_LOG\""));
}

/// The feed says `tag` is the latest release.
fn feed(root: &Path, tag: &str) {
    std::fs::write(root.join("feed/latest.json"), format!(r#"{{"tag_name": "{tag}", "name": "borg {tag}"}}"#)).unwrap();
}

/// The release tarball of `LATEST` for `target` (stub binaries tagged `new`), and its `.sha256`: the
/// right sum, or a wrong one.
fn release(root: &Path, target: &str, right_sum: bool) {
    let name = format!("borg-v{LATEST}-{target}");
    let build = root.join("build").join(&name);
    std::fs::create_dir_all(&build).unwrap();
    for b in ["borg", "borg-mesh", "borg-web"] {
        stub(&build.join(b), b, "new");
    }
    let dir = root.join(format!("dl/v{LATEST}"));
    std::fs::create_dir_all(&dir).unwrap();
    let tgz = dir.join(format!("{name}.tar.gz"));
    assert!(Command::new("tar").arg("-czf").arg(&tgz).arg("-C").arg(root.join("build")).arg(&name).status().unwrap().success());
    let sum = if right_sum { borg::update::sha256_file(&tgz).unwrap() } else { "0".repeat(64) };
    std::fs::write(dir.join(format!("{name}.tar.gz.sha256")), format!("{sum}  {name}.tar.gz\n")).unwrap();
}

/// The installed binaries in `dir`, each a stub tagged `old`.
fn installed(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    for b in ["borg", "borg-mesh", "borg-web"] {
        stub(&dir.join(b), b, "old");
    }
}

/// `borg <args>` in a clean environment: the fixtures' feed and downloads, `bin` as the installed borg,
/// the stub `cargo` first on PATH, then `extra`.
fn borg(root: &Path, args: &[&str], bin: &Path, extra: &[(&str, &str)]) -> Output {
    let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    Command::new(env!("CARGO_BIN_EXE_borg"))
        .args(args)
        .env_clear()
        // The stop's own check and its block (check_async.rs `on`), as these tests pin.
        .env("BORG_ASYNC", "off")
        .env("PATH", path)
        .env("HOME", root.join("home"))
        .env("BORG_HOME", root.join("store"))
        .env("BORG_CONFIG", root.join("collectives.json"))
        .env("BORG_RELEASES_URL", format!("file://{}", root.join("feed/latest.json").display()))
        .env("BORG_DOWNLOAD_URL", format!("file://{}", root.join("dl").display()))
        .env("BORG_BIN", bin)
        .env("CARGO_HOME", root.join("cargo"))
        .env("UPDATE_LOG", root.join("log"))
        .env("BORG_TEST_BIN", env!("CARGO_BIN_EXE_borg"))
        .envs(extra.iter().copied())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn log(root: &Path) -> String {
    std::fs::read_to_string(root.join("log")).unwrap_or_default()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn check_exits_by_what_the_feed_says() {
    let root = tmp("check");
    let bin = root.join("inst/borg");
    feed(&root, &format!("v{LATEST}"));
    let out = borg(&root, &["update", "--check"], &bin, &[]);
    assert_eq!(out.status.code(), Some(10), "{}", text(&out));
    let t = text(&out);
    assert!(t.contains(&format!("this borg   {}", env!("CARGO_PKG_VERSION"))) && t.contains(&format!("{LATEST}, newer: borg update")), "{t}");
    let written: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("store/update.json")).unwrap()).unwrap();
    assert_eq!(written["latest"], LATEST);

    let out = borg(&root, &["update", "--check", "--json"], &bin, &[]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((v["update"].as_bool(), v["latest"].as_str(), v["version"].as_str()), (Some(true), Some(LATEST), Some(env!("CARGO_PKG_VERSION"))));

    let out = borg(&root, &["update", "--check", "--quiet"], &bin, &[]);
    assert_eq!((out.status.code(), out.stdout.len(), out.stderr.len()), (Some(10), 0, 0), "the hook's form says nothing");

    feed(&root, &format!("v{}", env!("CARGO_PKG_VERSION")));
    assert_eq!(borg(&root, &["update", "--check"], &bin, &[]).status.code(), Some(0), "current");
    let out = borg(&root, &["update"], &bin, &[]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out).contains("is current"), "{}", text(&out));

    std::fs::remove_file(root.join("feed/latest.json")).unwrap();
    assert_eq!(borg(&root, &["update", "--check"], &bin, &[]).status.code(), Some(1), "the check failed");

    let _ = std::fs::remove_file(root.join("store/update.json"));
    let out = borg(&root, &["update", "--check"], &bin, &[("BORG_UPDATE_CHECK", "off")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).contains("BORG_UPDATE_CHECK=off") && !root.join("store/update.json").exists(), "off: nothing asked, nothing written");
    assert_eq!(borg(&root, &["update", "--json"], &bin, &[]).status.code(), Some(2), "--json goes with --check");
    assert_eq!(borg(&root, &["update", "--now"], &bin, &[]).status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_release_tarball_replaces_all_three_and_refreshes_only_the_wired_harness() {
    let Some(t) = target() else { return };
    let root = tmp("tarball");
    let inst = root.join("inst");
    installed(&inst);
    let bin = inst.join("borg");
    // Claude Code is wired to the installed borg; no other harness is.
    let wired = borg(&root, &["install", "claude", "--apply", "--home", root.join("home").to_str().unwrap()], &bin, &[]);
    assert!(wired.status.success(), "{}", text(&wired));
    feed(&root, &format!("v{LATEST}"));
    release(&root, t, true);
    // An install a signal ended (no process has this pid) left its temporary directory behind.
    std::fs::create_dir_all(inst.join(format!(".borg-update.{}/borg-v{LATEST}-{t}", i32::MAX))).unwrap();

    let out = borg(&root, &["update"], &bin, &[]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("sha256 ok") && said.contains(&format!("installed borg, borg-mesh and borg-web {LATEST}")), "{said}");
    for b in ["borg", "borg-mesh", "borg-web"] {
        let body = std::fs::read_to_string(inst.join(b)).unwrap();
        assert!(body.contains(&format!("{b}@new")), "{b} was replaced: {body}");
    }
    // The new borg refreshed the wired harness and the services, then ran doctor; nothing else.
    assert_eq!(log(&root), "borg@new install claude --apply\nborg@new service install\nborg@new doctor\n");
    let left: Vec<_> = std::fs::read_dir(&inst).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 3, "no temporary directory left beside the binaries, an earlier one's neither: {left:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_wrong_sha256_changes_nothing() {
    let Some(t) = target() else { return };
    let root = tmp("badsum");
    let inst = root.join("inst");
    installed(&inst);
    feed(&root, &format!("v{LATEST}"));
    release(&root, t, false);
    let out = borg(&root, &["update"], &inst.join("borg"), &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(text(&out).contains("sha256 mismatch"), "{}", text(&out));
    for b in ["borg", "borg-mesh", "borg-web"] {
        assert!(std::fs::read_to_string(inst.join(b)).unwrap().contains(&format!("{b}@old")), "{b} untouched");
    }
    assert_eq!(std::fs::read_dir(&inst).unwrap().count(), 3, "no temporary directory left");
    assert_eq!(log(&root), "", "nothing ran");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_cargo_install_runs_cargo_for_the_three_crates() {
    let root = tmp("cargo");
    let cargo_bin = root.join("cargo/bin");
    installed(&cargo_bin);
    stub(&root.join("bin/cargo"), "cargo", "stub");
    feed(&root, &format!("v{LATEST}"));
    let out = borg(&root, &["update"], &cargo_bin.join("borg"), &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    // `borg-ai` last: a borg on the release means the mesh and web beside it are installed too.
    let want: String = ["borg-mesh", "borg-web", "borg-ai"].iter().map(|c| format!("cargo@stub install {c} --locked --force --version {LATEST}\n")).collect();
    // No harness is wired here: the new borg refreshes the services and runs doctor.
    assert_eq!(log(&root), format!("{want}borg@old service install\nborg@old doctor\n"));
    let _ = std::fs::remove_dir_all(&root);
}

/// `borg service remove` turned the services off: an update leaves them off.
#[test]
fn an_update_leaves_services_that_are_off_alone() {
    let root = tmp("services-off");
    let cargo_bin = root.join("cargo/bin");
    installed(&cargo_bin);
    stub(&root.join("bin/cargo"), "cargo", "stub");
    feed(&root, &format!("v{LATEST}"));
    std::fs::write(root.join("store/services.json"), r#"{"version": "0.0.1", "off": true}"#).unwrap();
    let out = borg(&root, &["update"], &cargo_bin.join("borg"), &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("services: off (borg service remove), left alone"), "{}", text(&out));
    assert!(log(&root).ends_with("borg-ai --locked --force --version 99.0.0\nborg@old doctor\n"), "{}", log(&root));
    let _ = std::fs::remove_dir_all(&root);
}

const OWNED_WEB: &str = "# managed by borg: rewritten by borg; edits are lost\n";
const FOREIGN_WEB: &str = "# Engineer's web service\n";
const OLD_SERVICES: &str = r#"{"version":"0.0.1","off":false}"#;
const REMOVED_SERVICES: &str = r#"{"version":"0.0.1","off":true}"#;

const SERVICE_MANAGER: &str = r#"
[ "$1" != --user ] || shift
printf 'manager %s\n' "$*" >> "$UPDATE_LOG"
case "$1" in
  show-environment) echo "HOME=${SERVICE_MANAGER_HOME:-$HOME}" ;;
  managername) echo Aqua ;;
  show) printf 'Id=borg-web.service\nActiveState=active\nMainPID=4242\n' ;;
  print) printf '\tstate = running\n\tpid = 4242\n' ;;
  restart|kickstart)
    [ "${FAIL_SERVICE_RESTART:-}" != yes ] || { echo 'fixture restart denied' >&2; exit 1; }
    shift
    for unit in "$@"; do
      case "$unit" in
        -k) ;;
        borg-web.service|*/borg.web) "${BORG_BIN%/*}/borg-web" served ;;
        borg-mesh-corp.service|*/borg.mesh.corp) "${BORG_BIN%/*}/borg-mesh" served ;;
        *) exit 2 ;;
      esac
    done ;;
  *) exit 2 ;;
esac
"#;

/// Cargo replaces the binaries with fixture scripts. The new borg delegates to the real CLI except
/// for doctor, whose success is independent of the fake manager's behavior.
fn service_update(name: &str, features: &[&str]) -> PathBuf {
    let root = tmp(name);
    installed(&root.join("cargo/bin"));
    feed(&root, &format!("v{LATEST}"));
    script(
        &root.join("release-borg"),
        r#"echo "borg@new $*" >> "$UPDATE_LOG"
[ "$1" != doctor ] || exit 0
if [ "$1" = install ] && [ -n "${SWITCH_FEATURES:-}" ]; then
  "$BORG_TEST_BIN" evolution --features "$SWITCH_FEATURES" --apply || exit $?
  "$BORG_TEST_BIN" "$@" || exit $?
  if [ "${INVALIDATE_POLICY:-}" = yes ]; then
    printf '%s\n' 'invalid policy' > "$HOME/.config/borg/evolution.json" || exit $?
  fi
  echo "harness refresh complete" >> "$UPDATE_LOG"
  exit 0
fi
exec "$BORG_TEST_BIN" "$@""#,
    );
    stub(&root.join("release-web"), "borg-web", "new");
    stub(&root.join("release-mesh"), "borg-mesh", "new");
    script(
        &root.join("bin/cargo"),
        r#"case "$2" in
  borg-ai) mv "${HOME%/*}/release-borg" "$BORG_BIN" ;;
  borg-web) mv "${HOME%/*}/release-web" "${BORG_BIN%/*}/borg-web" ;;
  borg-mesh) mv "${HOME%/*}/release-mesh" "${BORG_BIN%/*}/borg-mesh" ;;
  *) exit 0 ;;
esac"#,
    );
    for manager in ["systemctl", "launchctl"] {
        script(&root.join("bin").join(manager), SERVICE_MANAGER);
    }
    script(&root.join("bin/pgrep"), "printf '4242\\n4949\\n'");
    let policy = root.join("home/.config/borg/evolution.json");
    std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
    std::fs::write(policy, serde_json::json!({"features":features}).to_string()).unwrap();
    // Installing would provision a team daemon even when there is no existing mesh unit.
    let cfg = serde_json::json!({"default":"corp","collectives":[{"name":"corp","paths":[root.join("work")]}]});
    std::fs::write(root.join("collectives.json"), cfg.to_string()).unwrap();
    let mesh = root.join("store/collectives/corp/mesh");
    std::fs::create_dir_all(&mesh).unwrap();
    std::fs::write(mesh.join("node.key"), "00").unwrap();
    std::fs::write(mesh.join("membership.json"), "{}").unwrap();
    root
}

fn web_file(root: &Path) -> PathBuf {
    root.join(if cfg!(target_os = "macos") { "home/Library/LaunchAgents/borg.web.plist" } else { "home/.config/systemd/user/borg-web.service" })
}

fn seed_web(root: &Path, contents: &str) -> PathBuf {
    let file = web_file(root);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, contents).unwrap();
    file
}

fn update_with_services(root: &Path, extra: &[(&str, &str)]) -> Output {
    let runtime = root.join("run");
    let mut env = Vec::with_capacity(extra.len() + 1);
    env.push(("XDG_RUNTIME_DIR", runtime.to_str().unwrap()));
    env.extend_from_slice(extra);
    borg(root, &["update"], &root.join("cargo/bin/borg"), &env)
}

#[test]
fn update_restarts_only_existing_services_without_messaging_or_learning() {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return;
    }
    for (name, features) in [("restart-none", &[][..]), ("restart-scheduling", &["scheduling"][..])] {
        let root = service_update(name, features);
        let web = seed_web(&root, OWNED_WEB);
        let has_mesh = !features.is_empty();
        let mesh = web.with_file_name(if cfg!(target_os = "macos") { "borg.mesh.corp.plist" } else { "borg-mesh-corp.service" });
        if has_mesh {
            std::fs::write(&mesh, OWNED_WEB).unwrap();
        }
        let record = root.join("store/services.json");
        std::fs::write(&record, OLD_SERVICES).unwrap();
        let wired = borg(&root, &["install", "claude", "--apply", "--home", root.join("home").to_str().unwrap()], &root.join("cargo/bin/borg"), &[]);
        assert!(wired.status.success(), "{}", text(&wired));

        let out = update_with_services(&root, &[]);
        let said = text(&out);
        assert_eq!(out.status.code(), Some(0), "{said}");
        assert!(said.contains("4949") && said.contains("stop it") && !said.contains("4242"), "only the unmanaged PID is mentioned: {said}");
        let did = log(&root);
        assert!(did.contains("borg@new install claude --apply\nborg@new service restart\n"), "{did}");
        assert!(did.contains("borg-web@new served\nborg@new doctor\n") && !did.contains("borg-web@old"), "{did}");
        assert_eq!(did.contains("borg-mesh@new served\n"), has_mesh, "{did}");
        let writes: Vec<_> =
            did.lines().filter(|l| l.starts_with("manager ") && !l.contains("show") && !l.contains(" print ") && !l.contains("managername")).collect();
        if cfg!(target_os = "macos") {
            assert_eq!(writes.len(), 1 + usize::from(has_mesh), "{did}");
            assert!(writes.iter().all(|l| l.starts_with("manager kickstart -k gui/")), "{did}");
            assert!(writes.last().unwrap().ends_with("/borg.web"), "{did}");
        } else {
            let expected = if has_mesh { "manager restart borg-mesh-corp.service borg-web.service" } else { "manager restart borg-web.service" };
            assert_eq!(writes, [expected], "{did}");
        }
        assert_eq!(std::fs::read_to_string(&web).unwrap(), OWNED_WEB);
        assert_eq!(std::fs::read_to_string(&mesh).ok().as_deref(), has_mesh.then_some(OWNED_WEB));
        assert_eq!(std::fs::read_dir(web.parent().unwrap()).unwrap().count(), 1 + usize::from(has_mesh), "no new files or units");
        let current: serde_json::Value = serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
        assert_eq!(current, serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"off":false}));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn update_leaves_absent_foreign_and_opted_out_services_alone() {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return;
    }
    for (name, unit, record) in
        [("restart-absent", None, None), ("restart-foreign", Some(FOREIGN_WEB), None), ("restart-off", Some(OWNED_WEB), Some(REMOVED_SERVICES))]
    {
        let root = service_update(name, &["scheduling"]);
        if let Some(unit) = unit {
            seed_web(&root, unit);
        }
        let receipt = root.join("store/services.json");
        if let Some(record) = record {
            std::fs::write(&receipt, record).unwrap();
        }

        let out = update_with_services(&root, &[]);
        let said = text(&out);
        assert_eq!(out.status.code(), Some(0), "{said}");
        assert!(!said.contains("stop it"), "no managed web is being brought up: {said}");
        let did = log(&root);
        assert!(did.ends_with("borg@new doctor\n") && !did.contains("manager ") && !did.contains("borg-web@new"), "{did}");
        assert_eq!(did.contains("borg@new service restart\n"), record.is_none(), "{did}");
        let file = web_file(&root);
        assert_eq!(std::fs::read_to_string(&file).ok().as_deref(), unit);
        assert_eq!(std::fs::read_to_string(receipt).ok().as_deref(), record);
        let dir = file.parent().unwrap();
        if unit.is_some() {
            assert_eq!(std::fs::read_dir(dir).unwrap().count(), 1, "no new files or units");
        } else {
            assert!(!dir.exists(), "no service setup directory created");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn update_revalidates_automation_after_harness_refresh_before_provisioning() {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return;
    }
    for (name, selection, invalidate) in [("switch-scheduling", "scheduling", "no"), ("switch-none", "none", "no"), ("switch-invalid", "none", "yes")] {
        let root = service_update(name, &["messaging"]);
        script(&root.join("bin/claude"), "echo 2.1.350");
        let wired = borg(&root, &["install", "claude", "--apply", "--home", root.join("home").to_str().unwrap()], &root.join("cargo/bin/borg"), &[]);
        assert!(wired.status.success(), "{}", text(&wired));
        let out = update_with_services(&root, &[("SWITCH_FEATURES", selection), ("INVALIDATE_POLICY", invalidate)]);
        let said = text(&out);
        let invalid = invalidate == "yes";
        assert_eq!(out.status.code(), Some(i32::from(invalid)), "{said}");
        let did = log(&root);
        let service = if invalid { "" } else { "borg@new service restart\n" };
        assert_eq!(did, format!("borg@new install claude --apply\nharness refresh complete\n{service}borg@new doctor\n"));
        if invalid {
            assert!(said.contains("borg update:") && said.contains("evolution.json"), "{said}");
        }
        let skill = std::fs::read_to_string(root.join("home/.claude/skills/borg/SKILL.md")).unwrap();
        assert_eq!(skill.contains("borg schedule run"), selection == "scheduling");
        assert!(!web_file(&root).parent().unwrap().exists(), "no service setup directory created");
        assert!(!root.join("store/services.json").exists(), "no provisioning was recorded");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The skill of an install without a selection has no scheduling yet: an older borg wrote it.
#[test]
fn update_brings_scheduling_to_an_install_without_a_selection_only() {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return;
    }
    for (name, saved) in [("default-on", false), ("saved-off", true)] {
        let root = service_update(name, &["messaging", "learning"]);
        script(&root.join("bin/claude"), "echo 2.1.350");
        std::fs::create_dir_all(root.join("store")).unwrap();
        std::fs::write(root.join("store/services.json"), REMOVED_SERVICES).unwrap();
        let home = root.join("home");
        let wired = borg(&root, &["install", "claude", "--apply", "--home", home.to_str().unwrap()], &root.join("cargo/bin/borg"), &[]);
        assert!(wired.status.success(), "{}", text(&wired));
        let skill = || std::fs::read_to_string(home.join(".claude/skills/borg/SKILL.md")).unwrap();
        assert!(!skill().contains("borg schedule run"));
        let policy = home.join(".config/borg/evolution.json");
        let before = std::fs::read(&policy).unwrap();
        if !saved {
            std::fs::remove_file(&policy).unwrap();
        }
        let out = update_with_services(&root, &[]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        assert_eq!(skill().contains("borg schedule run"), !saved, "{}", text(&out));
        assert_eq!(std::fs::read(&policy).ok(), saved.then_some(before));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn update_reports_restart_failure_even_when_doctor_passes() {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return;
    }
    let root = service_update("restart-denied", &[]);
    let web = seed_web(&root, OWNED_WEB);
    let receipt = root.join("store/services.json");
    std::fs::write(&receipt, OLD_SERVICES).unwrap();
    let out = update_with_services(&root, &[("FAIL_SERVICE_RESTART", "yes")]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("fixture restart denied") && said.contains("run borg service restart") && !said.contains("stop it"), "{said}");
    let did = log(&root);
    assert!(did.ends_with("borg@new doctor\n") && !did.contains("borg-web@new"), "{did}");
    assert_eq!(std::fs::read_to_string(receipt).unwrap(), OLD_SERVICES);
    assert_eq!(std::fs::read_to_string(web).unwrap(), OWNED_WEB);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn update_never_restarts_through_another_homes_manager() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let root = service_update("restart-other-home", &[]);
    let web = seed_web(&root, OWNED_WEB);
    let receipt = root.join("store/services.json");
    std::fs::write(&receipt, OLD_SERVICES).unwrap();
    let wrong_home = root.join("another-home");
    let out = update_with_services(&root, &[("SERVICE_MANAGER_HOME", wrong_home.to_str().unwrap())]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("services left alone") && !said.contains("stop it"), "{said}");
    let did = log(&root);
    assert!(did.ends_with("borg@new service restart\nmanager show-environment\nborg@new doctor\n"), "{did}");
    assert_eq!(std::fs::read_to_string(receipt).unwrap(), OLD_SERVICES);
    assert_eq!(std::fs::read_to_string(web).unwrap(), OWNED_WEB);
    let _ = std::fs::remove_dir_all(&root);
}

/// A cargo install that stopped after `borg` left `borg-mesh` old: `borg update` on the current release
/// installs it again instead of saying all is current.
#[test]
fn an_install_that_stopped_part_way_is_completed() {
    let root = tmp("half");
    let cargo_bin = root.join("cargo/bin");
    installed(&cargo_bin);
    let version = env!("CARGO_PKG_VERSION");
    for (b, v) in [("borg-mesh", "0.0.1"), ("borg-web", version)] {
        script(&cargo_bin.join(b), &format!("[ \"$1\" = --version ] && echo \"{b} {v}\" && exit 0\necho \"{b}@old $*\" >> \"$UPDATE_LOG\""));
    }
    stub(&root.join("bin/cargo"), "cargo", "stub");
    feed(&root, &format!("v{version}"));
    let out = borg(&root, &["update"], &cargo_bin.join("borg"), &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("borg-mesh beside it is not"), "{}", text(&out));
    assert_eq!(log(&root), format!("cargo@stub install borg-mesh --locked --force --version {version}\nborg@old service install\nborg@old doctor\n"));

    // All three on the release: current, nothing runs.
    script(&cargo_bin.join("borg-mesh"), &format!("[ \"$1\" = --version ] && echo \"borg-mesh {version}\""));
    std::fs::remove_file(root.join("log")).unwrap();
    let out = borg(&root, &["update"], &cargo_bin.join("borg"), &[]);
    assert!(text(&out).contains("is current") && log(&root).is_empty(), "{} / {}", text(&out), log(&root));
    let _ = std::fs::remove_dir_all(&root);
}

/// `BORG_BIN` may be a symlink (install.rs `bin`): the build it names is what counts, so a symlink to a
/// development build is refused like that build, and the symlink stays.
#[test]
fn a_symlink_to_a_development_build_is_one() {
    if target().is_none() {
        return;
    }
    let root = tmp("symlink");
    let dev = root.join("repo/target/release");
    installed(&dev);
    let link = root.join("inst/borg");
    std::os::unix::fs::symlink(dev.join("borg"), &link).unwrap();
    feed(&root, &format!("v{LATEST}"));
    let out = borg(&root, &["update"], &link, &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(text(&out).contains("development build"), "{}", text(&out));
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the symlink is not replaced");
    assert_eq!(std::fs::read_dir(root.join("inst")).unwrap().count(), 1, "nothing installed beside it");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_development_build_gets_the_commands_and_nothing_changes() {
    let root = tmp("dev");
    let dev = root.join("repo/target/release");
    installed(&dev);
    stub(&root.join("bin/cargo"), "cargo", "stub");
    feed(&root, &format!("v{LATEST}"));
    let out = borg(&root, &["update"], &dev.join("borg"), &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let said = text(&out);
    assert!(said.contains("development build") && said.contains(&format!("cargo install borg-ai --locked --force --version {LATEST}")), "{said}");
    assert_eq!(log(&root), "", "nothing ran");
    assert!(std::fs::read_to_string(dev.join("borg")).unwrap().contains("borg@old"));
    let _ = std::fs::remove_dir_all(&root);
}

/// `borg hook claude prompt` in the store at `root`, with the release check on.
fn prompt(root: &Path, session: &str) -> String {
    let path = std::env::var("PATH").unwrap_or_default();
    let mut c = Command::new(env!("CARGO_BIN_EXE_borg"));
    c.args(["hook", "claude", "prompt"])
        .env_clear()
        // The stop's own check and its block (check_async.rs `on`), as these tests pin.
        .env("BORG_ASYNC", "off")
        .env("PATH", path)
        .env("HOME", root.join("home"))
        .env("BORG_HOME", root.join("store"))
        .env("BORG_CONFIG", root.join("collectives.json"))
        .env("BORG_RELEASES_URL", format!("file://{}", root.join("feed/latest.json").display()))
        .env("BORG_LEARN", "off")
        .env("BORG_QUEEN", "off")
        .env("BORG_VECTORS", "off")
        .env("BORG_EARLY", "off")
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn().unwrap();
    let input = serde_json::json!({"session_id": session, "cwd": root.join("work"), "prompt": "fix the parser"});
    use std::io::Write;
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let done = child.wait_with_output().unwrap();
    let out = String::from_utf8_lossy(&done.stdout).into_owned();
    assert!(done.status.success(), "hook claude prompt exited {:?}: {out}", done.status);
    serde_json::from_str::<serde_json::Value>(&out)
        .ok()
        .and_then(|v| v["hookSpecificOutput"]["additionalContext"].as_str().map(String::from))
        .unwrap_or_default()
}

#[test]
fn a_prompt_starts_the_daily_check_and_tells_the_drone_once_per_session() {
    let root = tmp("hook");
    std::fs::create_dir_all(root.join("work")).unwrap();
    feed(&root, &format!("v{LATEST}"));
    // No update.json yet: the prompt starts the check in the background and says nothing yet.
    assert_eq!(prompt(&root, "s1"), "");
    let update = root.join("store/update.json");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !update.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let written = std::fs::read_to_string(&update).expect("the detached check wrote update.json");
    assert!(written.contains(LATEST), "{written}");
    // The next prompt tells the drone, once; another session hears it once too.
    let said = prompt(&root, "s1");
    assert!(said.contains(&format!("borg {LATEST} is released")) && said.contains("offer to run `borg update`"), "{said}");
    assert_eq!(prompt(&root, "s1"), "", "once per session");
    assert!(prompt(&root, "s2").contains("is released"));
    // A fresh check is not repeated: the marker of a started check is gone, and no second one starts.
    assert!(!root.join("store/update.checking").exists());
    let _ = std::fs::remove_dir_all(&root);
}
