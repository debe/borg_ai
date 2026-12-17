//! `borg install|status|doctor --home` as a process: the environment it inherits must not reach
//! outside the given HOME (install.rs `home_overrides`).

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("borg-install-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// borg with a clean, fully redirected environment: nothing of the caller's borg/harness config leaks in.
fn borg(args: &[&str], env: &[(&str, &Path)]) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_borg"));
    c.args(args).env_clear().env("PATH", "").env("BORG_UPDATE_CHECK", "off");
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().unwrap()
}

#[test]
fn home_flag_never_touches_borg_home_or_config_from_the_environment() {
    let root = tmp("isolate");
    let (home, real_store, real_cfg) = (root.join("home"), root.join("real-store"), root.join("real-cfg.json"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(&real_cfg, r#"{"collectives":[{"name":"corp","paths":["/w"]}]}"#).unwrap();
    let env = [("BORG_HOME", real_store.as_path()), ("BORG_CONFIG", real_cfg.as_path()), ("BORG_BIN", root.as_path())];

    let out = borg(&["doctor", "--home", home.to_str().unwrap()], &env);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!real_store.exists(), "doctor probed the real store:\n{text}");
    assert!(!text.contains("real-cfg") && !text.contains("BORG_BIN="), "{text}");
    assert!(text.contains(&home.join(".local/share/borg").display().to_string()), "{text}");

    let out = borg(&["status", "--home", home.to_str().unwrap()], &env);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains("real-store") && !text.contains("real-cfg"), "{text}");
    assert!(!real_store.exists());
}

#[test]
fn install_refuses_a_binary_not_named_borg() {
    let home = tmp("borg-ai");
    let bin = home.join("borg-ai");
    for _ in 0..3 {
        let out = borg(&["install", "claude", "--apply", "--home", home.to_str().unwrap()], &[("BORG_BIN", &bin)]);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("not named borg"));
    }
    assert!(!home.join(".claude/settings.json").exists());
}

/// A stand-in for harness CLI `name` in `dir`: it records each call in `dir/calls` and answers with the
/// line in `dir/<name>.version` (shell builtins only, so it runs with nothing else on PATH).
#[cfg(unix)]
fn fake_cli(dir: &Path, name: &str, answer: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let p = dir.join(name);
    if !p.exists() {
        let body = format!("#!/bin/sh\necho \"{name} $*\" >> '{d}/calls'\nread -r v < '{d}/{name}.version'\necho \"$v\"\n", d = dir.display());
        std::fs::write(&p, body).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(dir.join(format!("{name}.version")), format!("{answer}\n")).unwrap();
}

#[cfg(unix)]
/// What the stand-ins were asked since the last call, each `<cli> <args>`, sorted; the record is cleared.
fn calls(dir: &Path) -> Vec<String> {
    let mut got: Vec<String> = std::fs::read_to_string(dir.join("calls")).unwrap_or_default().lines().map(str::to_string).collect();
    let _ = std::fs::remove_file(dir.join("calls"));
    got.sort();
    got
}

/// Install asks the version only of the CLIs with something gated on it (Claude Code's display hook,
/// opencode's TUI plugin), once each; uninstall, dry or applied, asks no CLI and removes both.
#[cfg(unix)]
#[test]
fn uninstall_asks_no_cli_and_install_only_the_gated_ones() {
    let root = tmp("probe-calls");
    let (home, bin) = (root.join("home"), root.join("bin"));
    std::fs::create_dir_all(&bin).unwrap();
    for (cli, answer) in [("claude", "2.1.350 (Claude Code)"), ("opencode", "2.5.1"), ("omp", "omp 19.7.0"), ("codex", "codex-cli 0.153.2")] {
        fake_cli(&bin, cli, answer);
    }
    let h = home.to_str().unwrap();
    let env = [("PATH", bin.as_path())];
    let tui = home.join(".config/opencode/plugins/borg-tui/tui.tsx");
    let settings = home.join(".claude/settings.json");

    let out = borg(&["install", "all", "--apply", "--home", h], &env);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(calls(&bin), ["claude --version", "opencode --version"]);
    assert!(tui.is_file() && std::fs::read_to_string(&settings).unwrap().contains("MessageDisplay"));

    for args in [&["uninstall", "all", "--home", h][..], &["uninstall", "all", "--apply", "--home", h][..]] {
        let out = borg(args, &env);
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(calls(&bin), Vec::<String>::new(), "{args:?}: no CLI is asked");
    }
    assert!(!tui.parent().unwrap().exists(), "the TUI plugin and its directory went");
    assert!(!std::fs::read_to_string(&settings).unwrap_or_default().contains("hook claude"));
}

/// opencode's TUI plugin goes in only for an opencode that answers 2.4.0 or later, comes out again on
/// an older or unreadable one, and doctor says which it is.
#[cfg(unix)]
#[test]
fn the_tui_plugin_follows_the_opencode_that_answers() {
    let root = tmp("tui-gate");
    let (home, bin) = (root.join("home"), root.join("bin"));
    std::fs::create_dir_all(&bin).unwrap();
    let h = home.to_str().unwrap();
    let env = [("PATH", bin.as_path())];
    let tui = home.join(".config/opencode/plugins/borg-tui/tui.tsx");
    for (answer, want) in [("opencode 2.3.0", false), ("2.4.0", true), ("1.19.0", false), ("0.0.0-dev (nightly)", false), ("", false), ("v2.5.1", true)] {
        fake_cli(&bin, "opencode", answer);
        let out = borg(&["install", "opencode", "--apply", "--home", h], &env);
        assert!(out.status.success(), "{answer:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(tui.is_file(), want, "{answer:?}: {}", String::from_utf8_lossy(&out.stdout));
        assert!(home.join(".config/opencode/plugins/borg.ts").is_file(), "{answer:?}: the adapter stays");
    }
    fake_cli(&bin, "opencode", "2.3.0");
    let doctor = String::from_utf8_lossy(&borg(&["doctor", "--home", h], &env).stdout).into_owned();
    assert!(doctor.contains("tui.tsx needs opencode 2.4.0 or later, this one is 2.3.0 (borg install opencode --apply takes it out)"), "{doctor}");
    fake_cli(&bin, "opencode", "2.5.1");
    let doctor = String::from_utf8_lossy(&borg(&["doctor", "--home", h], &env).stdout).into_owned();
    assert!(doctor.contains("tui.tsx installed") && !doctor.contains("needs opencode"), "{doctor}");
}

/// A TUI plugin of another text (an older borg's, or edited): doctor names the fix that clears its
/// warning on each side of the version it needs. On an opencode that loads it, `borg install --apply`
/// writes this borg's; on an older one install leaves what is not this borg's, so doctor asks for it to
/// be removed by hand, never for the install that would leave it.
#[cfg(unix)]
#[test]
fn doctor_s_fix_for_a_tui_plugin_of_another_text_clears_its_warning() {
    let root = tmp("tui-other");
    let (home, bin) = (root.join("home"), root.join("bin"));
    std::fs::create_dir_all(&bin).unwrap();
    let h = home.to_str().unwrap();
    let env = [("PATH", bin.as_path())];
    let tui = home.join(".config/opencode/plugins/borg-tui/tui.tsx");
    let run = |args: &[&str]| {
        let out = borg(args, &env);
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // Doctor's exit code is not the point here: with no borg on PATH the adapter check fails.
    let ask = || String::from_utf8_lossy(&borg(&["doctor", "--home", h], &env).stdout).into_owned();
    let edit = || std::fs::write(&tui, std::fs::read_to_string(&tui).unwrap() + "// mine\n").unwrap();
    let warned = |doctor: &str| doctor.lines().any(|l| l.starts_with("WARN") && l.contains("tui.tsx"));

    // An opencode that loads it: install, as doctor says, puts this borg's back.
    fake_cli(&bin, "opencode", "2.5.1");
    run(&["install", "opencode", "--apply", "--home", h]);
    edit();
    let doctor = ask();
    assert!(doctor.contains("tui.tsx differs from this borg's (borg install opencode --apply)"), "{doctor}");
    run(&["install", "opencode", "--apply", "--home", h]);
    let doctor = ask();
    assert!(!warned(&doctor) && doctor.contains("tui.tsx installed"), "{doctor}");

    // A downgrade: install leaves the other text, so doctor asks for it to go by hand.
    edit();
    fake_cli(&bin, "opencode", "2.3.0");
    let install = run(&["install", "opencode", "--apply", "--home", h]);
    assert!(install.contains("tui.tsx: left alone, its content is not this borg's") && tui.is_file(), "{install}");
    let doctor = ask();
    let line = doctor.lines().find(|l| l.contains("tui.tsx")).unwrap_or_else(|| panic!("{doctor}"));
    assert!(line.starts_with("WARN") && line.contains("needs opencode 2.4.0 or later, this one is 2.3.0, and is not this borg's copy"), "{doctor}");
    assert!(line.ends_with("remove it by hand") && !line.contains("borg install"), "{doctor}");
    std::fs::remove_file(&tui).unwrap();
    let doctor = ask();
    assert!(!warned(&doctor), "removed by hand: the warning clears: {doctor}");
}
