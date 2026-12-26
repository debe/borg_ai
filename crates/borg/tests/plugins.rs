//! The plugins that offer borg in the harnesses' own catalogues: `plugins/borg` (Claude Code, omp,
//! Antigravity) and `plugins/opencode` (npm). Each holds the setup skill, and nothing keeps their copies in
//! step but these tests. That the commands and flags the skill names exist: tests/skill_cli.rs.

// Not production code: tests, benches and examples may unwrap, expect and panic (docs/design/errors.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unreachable)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn json(path: &str) -> Value {
    serde_json::from_str(&read(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

const SKILL: &str = "plugins/borg/skills/setup/SKILL.md";

/// The files scripts/release.sh sets the version in.
const MANIFESTS: [&str; 3] = ["plugins/borg/.claude-plugin/plugin.json", "plugins/borg/plugin.json", "plugins/opencode/package.json"];

#[test]
fn every_manifest_has_borgs_version_and_the_release_sets_it() {
    let release = read("scripts/release.sh");
    for m in MANIFESTS {
        assert_eq!(json(m)["version"], env!("CARGO_PKG_VERSION"), "{m}");
        assert!(release.contains(m), "scripts/release.sh does not name {m}");
    }
}

#[test]
fn the_catalogue_offers_the_plugin_folder() {
    let catalogue = json(".claude-plugin/marketplace.json");
    let entry = &catalogue["plugins"][0];
    let plugin = json(MANIFESTS[0]);
    assert_eq!((&entry["name"], &entry["description"]), (&plugin["name"], &plugin["description"]));
    let source = entry["source"].as_str().unwrap().strip_prefix("./").expect("a path from the repo's root");
    assert!(root().join(source).join("skills/setup/SKILL.md").is_file());
}

#[test]
fn the_skill_installs_borg_as_borg_itself_says() {
    let command = format!("{} -s -- --no-setup\n", borg::protocol::INSTALL_SH);
    assert!(read(SKILL).contains(&command), "{SKILL} does not hold {command}");
}

#[test]
fn both_plugins_give_the_same_instructions() {
    assert_eq!(read(SKILL), read("plugins/opencode/SKILL.md"), "copy {SKILL} to plugins/opencode/");
}

/// Setup keeps a saved selection unless it is told another one, so the command has to name the user's answer.
#[test]
fn the_skills_setup_command_carries_the_answer_over_a_saved_selection() {
    let skill = read(SKILL);
    let command = skill.lines().find(|line| line.starts_with("borg setup --yes ")).expect("the setup command");
    let root = std::env::temp_dir().join(format!("borg-plugins-{}", std::process::id()));
    let selection = root.join(".config/borg/evolution.json");
    std::fs::create_dir_all(selection.parent().unwrap()).unwrap();
    std::fs::create_dir_all(root.join("code")).unwrap();
    std::fs::write(&selection, r#"{"features":["messaging","learning"]}"#).unwrap();
    let home = root.to_str().unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_borg"))
        .args(command.replace('~', home).split_whitespace().skip(1))
        .args(["--no-vectors", "--harness", "claude", "--home", home])
        .env_clear()
        .env("BORG_UPDATE_CHECK", "off")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&selection).unwrap()).unwrap();
    let guidance = std::fs::read_to_string(root.join(".claude/skills/borg/SKILL.md")).unwrap_or_default();
    std::fs::remove_dir_all(&root).unwrap();

    assert_eq!(saved["features"], serde_json::json!(["messaging", "learning", "scheduling"]), "{command}: {out:?}");
    assert!(guidance.contains("borg schedule run"), "{command}: {out:?}");
}

/// Whoever removes borg with its data has to know every folder that holds some.
#[test]
fn every_removal_section_names_all_the_data_that_stays() {
    for (page, heading) in [
        ("README.md", "\n## Upgrade and uninstall\n"),
        ("docs/configuration.md", "\n### Uninstall\n"),
        (SKILL, "\n## Removing Borg\n"),
        ("crates/borg/assets/skills/borg/references/troubleshooting.md", "\n## Undo\n"),
    ] {
        let text = read(page);
        let (_, section) = text.split_once(heading).unwrap_or_else(|| panic!("{page}: no {heading:?}"));
        let section = section.split("\n## ").next().unwrap_or_default();
        for folder in ["`~/.local/share/borg`", "`~/.config/borg`", "`~/.local/state/borg`"] {
            assert!(section.contains(folder), "{page} leaves out {folder}");
        }
    }
}

/// Claude's plugin directory refuses links, and npm leaves them out.
#[test]
fn the_plugins_hold_no_links() {
    let mut dirs = vec![root().join("plugins")];
    let mut files = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let kind = entry.file_type().unwrap();
            assert!(!kind.is_symlink(), "{} is a link", entry.path().display());
            if kind.is_dir() {
                dirs.push(entry.path());
            } else {
                files += 1;
            }
        }
    }
    assert!(files > 8, "{files} files under plugins/");
}
