use std::path::Path;

use super::{FILE, Home, fs, json, text};

const CONFIG: &str = ".config/borg/collectives.json";
const STORE: &str = ".local/share/borg";
const RECOVERY: &str = "borg memory forget --text - --apply --dir";
const NOT_CARRIED: &str = "not carried by 1 member(s)";

fn choose(h: &Home, features: &[&str]) {
    let policy = h.path(FILE);
    fs::create_dir_all(policy.parent().unwrap()).unwrap();
    fs::write(policy, json!({"features": features}).to_string()).unwrap();
}

fn diagnose(h: &Home, command: &str) -> String {
    let out = h.command(&[command]).env("PATH", h.path("no-executables")).output().unwrap();
    let out_text = text(&out);
    assert!(out.status.success(), "{command}: {out_text}");
    for unexpected in ["collectives:", "COLLECTIVES CONFIG INVALID", "runs borg", "vectors:", "no model CLI", "services:"] {
        assert!(!out_text.contains(unexpected), "{command}: {out_text}");
    }
    out_text
}

fn seed(store: &Path) {
    use borg::{forget, protocol};
    let peer = protocol::versions_path(store);
    fs::create_dir_all(peer.parent().unwrap()).unwrap();
    // A held membership can outlive node.pub. Looking up the role must not create stats/node.
    let member = json!({"key":"a".repeat(64), "role":"observe"});
    fs::write(store.join("mesh/membership.json"), json!({"members":[member]}).to_string()).unwrap();
    fs::write(peer, json!({"peer": {"engineer":"peer@example.com", "borg":"0.7.0", "protocol":protocol::ERASES - 1, "ms":1}}).to_string()).unwrap();
    let erase = forget::Record { kind: forget::KIND, by: "erasing@example.com".into(), lessons: vec!["Lpending".into()], text: true, ..Default::default() };
    fs::write(store.join(forget::PENDING), format!("{}\n", json!(erase))).unwrap();
    let carried = forget::Record { kind: forget::KIND, ms: 1, by: "team@example.com".into(), lessons: vec!["Lteam".into()], mesh: true, ..Default::default() };
    fs::write(store.join(forget::FILE), format!("{}\n", json!(carried))).unwrap();
}

#[test]
fn erase_recovery_and_lagging_peers_survive_disabled_automation() {
    let h = Home::new("erase-diagnostics");
    seed(&h.path(STORE));
    seed(&h.path(STORE).join("collectives/app"));
    let records = [STORE.to_owned(), format!("{STORE}/collectives/app")].map(|subdir| {
        let pending = h.path(&subdir).join(borg::forget::PENDING);
        let ledger = h.path(&subdir).join(borg::forget::FILE);
        [(fs::read(&pending).unwrap(), pending), (fs::read(&ledger).unwrap(), ledger)]
    });
    for features in [&[][..], &["scheduling"]] {
        choose(&h, features);
        for command in ["status", "doctor"] {
            let out = diagnose(&h, command);
            let prefix = if command == "doctor" { "WARN " } else { "  " };
            for (path, routed) in [(h.path(STORE), features.is_empty()), (h.path(STORE).join("collectives/app"), false)] {
                let store = format!("store \"{}\"", path.as_os_str().as_encoded_bytes().escape_ascii());
                let title = if routed { "collective default" } else { &store };
                let line = out.lines().find(|l| l.starts_with(&format!("{prefix}{title}:")) && l.contains(RECOVERY)).unwrap_or_else(|| panic!("{out}"));
                assert_eq!(line.contains("restore routing"), !routed, "{line}");
                let mesh = if routed { "default" } else { &store };
                assert!(
                    out.lines()
                        .any(|l| l.starts_with(&format!("{prefix}mesh {mesh}: erase of Lteam")) && l.contains(NOT_CARRIED) && l.contains("peer@example.com")),
                    "{out}"
                );
            }
        }
        // The next selection still diagnoses both stores even when routing cannot load.
        fs::write(h.path(CONFIG), "invalid").unwrap();
    }
    for (before, path) in records.iter().flatten() {
        assert_eq!(&fs::read(path).unwrap(), before, "diagnostics must not rewrite {}", path.display());
    }
    for store in [h.path(STORE), h.path(STORE).join("collectives/app")] {
        assert!(!store.join("stats").exists(), "diagnostics created a node identity in {}", store.display());
    }
}

#[test]
fn interrupted_erase_names_the_collective_not_the_sanitized_directory() {
    let h = Home::new("erase-spaces");
    choose(&h, &["scheduling"]);
    let store = borg::collective::store(&h.path(STORE), "my team");
    seed(&store);
    fs::write(h.path(CONFIG), json!({"default":"my team","collectives":[{"name":"my team","paths":[],"share":"team"}]}).to_string()).unwrap();
    for command in ["doctor", "status"] {
        let out = diagnose(&h, command);
        assert!(out.contains("collective my team:") && out.contains(&format!("{RECOVERY} <a repo of my team>")), "{out}");
        assert!(out.contains("mesh my team: erase of Lteam"), "{out}");
        assert!(!out.contains("restore routing"), "{out}");
    }
    assert!(h.run(&["collective", h.0.to_str().unwrap()], 0).contains("my team"));
}

#[test]
fn erase_diagnostics_without_stores_do_not_create_or_require_them() {
    let h = Home::new("erase-diagnostics-empty");
    for features in [&[][..], &["scheduling"]] {
        choose(&h, features);
        for command in ["status", "doctor"] {
            let out = diagnose(&h, command);
            assert!(!out.contains(RECOVERY) && !out.contains(NOT_CARRIED), "{out}");
            assert!(!h.path(".local").exists(), "{command} created a store or state directory");
        }
        fs::write(h.path(CONFIG), json!({"default":"unused", "collectives":[{"name":"unused", "paths":[], "share":"team"}]}).to_string()).unwrap();
    }
}
