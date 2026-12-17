//! `borg setup --home --yes` as a process: the collectives config, the wiring and the skill it writes,
//! and a second run that changes nothing (install/setup.rs).

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use borg::install::Targets;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("borg-setup-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// borg with a clean environment and no stdin: nothing of the caller's config leaks in. PATH holds
/// only `bin` (borg itself, which the adapters need to find).
fn borg(args: &[&str], bin: &Path) -> std::process::Output {
    let out =
        Command::new(env!("CARGO_BIN_EXE_borg")).args(args).env_clear().env("BORG_UPDATE_CHECK", "off").env("PATH", bin).stdin(Stdio::null()).output().unwrap();
    eprintln!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    out
}

fn all_files(d: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            all_files(&p, out);
        } else {
            out.push((p.clone(), std::fs::read(&p).unwrap()));
        }
    }
    out.sort();
}

#[test]
fn setup_yes_writes_config_wiring_and_skill_and_a_second_run_changes_nothing() {
    let root = tmp("yes");
    let (home, bin) = (root.join("home"), root.join("bin"));
    std::fs::create_dir_all(home.join("src/app")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_borg"), bin.join("borg")).unwrap();
    let h = home.to_str().unwrap();
    let args = ["setup", "--home", h, "--yes", "--no-vectors", "--harness", "claude,opencode", "--private", &format!("{h}/src")];

    let out = borg(&args, &bin);
    assert_eq!(out.status.code(), Some(0));
    let cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(home.join(".config/borg/collectives.json")).unwrap()).unwrap();
    assert_eq!(cfg, serde_json::json!({"default": "off", "collectives": [{"name": "private", "paths": ["~/src"], "share": "local"}], "personal": "private"}));
    let settings = std::fs::read_to_string(home.join(".claude/settings.json")).unwrap();
    assert!(settings.contains("hook claude stop"), "{settings}");
    let t = Targets::under(&home);
    for name in ["claude", "opencode"] {
        let h = borg::harness::by_name(name).unwrap();
        assert!(t.path(h).is_file(), "{name} wired");
        assert!(t.skill_dir(h).unwrap().join("SKILL.md").is_file(), "{name} skill");
    }
    assert!(!home.join(".codex").exists(), "only the named harnesses");

    let mut before = Vec::new();
    all_files(&home, &mut before);
    let out = borg(&args, &bin);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("nothing to change"));
    let mut after = Vec::new();
    all_files(&home, &mut after);
    assert_eq!(before.iter().map(|f| &f.0).collect::<Vec<_>>(), after.iter().map(|f| &f.0).collect::<Vec<_>>());
    assert!(before == after, "a second run changes nothing");
}

#[test]
fn setup_without_a_terminal_needs_yes() {
    let home = tmp("tty");
    let out = borg(&["setup", "--home", home.to_str().unwrap(), "--no-vectors"], Path::new(""));
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--yes"));
    assert!(std::fs::read_dir(&home).unwrap().next().is_none(), "nothing written");
}

/// A stand-in `opencode` in `bin` that answers `--version` with `version`.
#[cfg(unix)]
fn opencode_at(bin: &Path, version: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let p = bin.join("opencode");
    std::fs::write(&p, format!("#!/bin/sh\necho '{version}'\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// opencode's TUI plugin is borg's own text, as the adapter is: setup's plan names it in one line and
/// never shows its diff. A setup on an opencode below the plugin's minimum takes this borg's copy out and
/// its directory with it, as `borg install` does (install/own.rs, the one list both write by); with no
/// plugin left, a third run changes nothing.
#[cfg(unix)]
#[test]
fn setup_names_an_adapter_part_in_one_line_and_takes_it_out_on_an_older_cli() {
    let root = tmp("parts");
    let (home, bin) = (root.join("home"), root.join("bin"));
    std::fs::create_dir_all(home.join("src")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_borg"), bin.join("borg")).unwrap();
    let h = home.to_str().unwrap();
    let args = ["setup", "--home", h, "--yes", "--no-vectors", "--harness", "opencode", "--private", &format!("{h}/src")];
    let plugins = home.join(".config/opencode/plugins");
    let tui = plugins.join("borg-tui/tui.tsx");

    opencode_at(&bin, "2.5.1");
    let out = borg(&args, &bin);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(0), "{text}");
    let named: Vec<&str> = text.lines().filter(|l| l.contains("tui.tsx (") && l.contains("lines of borg's own")).collect();
    assert_eq!(named.len(), 1, "one line for the plugin: {text}");
    assert!(!text.contains("registerCodeBlockRenderer"), "never its diff: {text}");
    assert!(tui.is_file() && plugins.join("borg.ts").is_file(), "{text}");

    opencode_at(&bin, "2.3.0");
    let out = borg(&args, &bin);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains(&format!("opencode: remove {} (borg's own)", tui.display())), "{text}");
    assert!(!tui.exists() && !tui.parent().unwrap().exists(), "the plugin and its directory went: {text}");
    assert!(plugins.join("borg.ts").is_file(), "the adapter stays");

    let out = borg(&args, &bin);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("nothing to change") && !text.contains("tui.tsx ("), "{text}");
    assert!(!tui.parent().unwrap().exists());
}
