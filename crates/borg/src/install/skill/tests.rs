use super::*;
use crate::install::change::apply;

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("borg-skill-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

fn apply_all(changes: &[Change], stamp: &str) {
    for c in changes {
        apply(c, stamp).unwrap();
    }
}

fn at(path: &Path) -> Location {
    Location { path: path.to_path_buf(), root: PathBuf::new() }
}

fn run(action: Action, dir: &Path, stamp: &str) -> (usize, Vec<Note>) {
    let dir = at(dir);
    let (changes, notes) = plan(action, Some(&dir), Features::default()).unwrap();
    apply_all(&changes, stamp);
    tidy(&dir);
    (changes.len(), notes)
}

#[test]
fn the_skill_lands_in_each_harness_own_config_directory() {
    let home = Path::new("/h");
    for h in crate::harness::visible() {
        let d = dir(h, home, &|_| None).unwrap();
        assert!(d.starts_with(home) && d.ends_with("skills/borg"), "{}", d.display());
        // Its config-dir variable moves the skill along with the config (Antigravity's config has none).
        let moved = |_: &str| Some(PathBuf::from("/v"));
        let want = if h.target(home, &moved) == h.target(home, &|_| None) { d.clone() } else { PathBuf::from("/v/skills/borg") };
        assert_eq!(dir(h, home, &moved).unwrap(), want, "{}", h.name());
    }
    assert!(crate::harness::ALL.iter().filter(|h| h.hidden()).all(|h| dir(*h, home, &|_| None).is_none()));
}

#[test]
fn install_copies_every_file_once_and_uninstall_removes_exactly_them() {
    let home = tmp("cycle");
    let dir = home.join("skills/borg");
    let features = Features::default();
    assert!(matches!(state(&at(&dir), features), State::Absent));
    assert_eq!(run(Action::Install, &dir, "a").0, rendered(features).len());
    assert!(matches!(state(&at(&dir), features), State::Current));
    assert_eq!(run(Action::Install, &dir, "b").0, 0, "idempotent");
    assert_eq!(run(Action::Uninstall, &dir, "c").0, rendered(features).len());
    assert!(!dir.exists(), "the empty skill directory goes too");
    assert!(home.join("skills").is_dir(), "the harness's skills directory stays");
    assert_eq!(run(Action::Uninstall, &dir, "d").0, 0);
}

#[test]
fn an_edited_file_is_stale_replaced_with_a_backup_and_never_uninstalled() {
    let dir = tmp("edited").join("borg");
    run(Action::Install, &dir, "a");
    std::fs::write(dir.join("references/team.md"), "my notes").unwrap();
    let features = Features::default();
    assert!(matches!(state(&at(&dir), features), State::Stale));
    assert!(checks("x", Some(&at(&dir)), true, features)[0].1.contains("borg install x --apply"), "the harness's own fix, not all");
    let (n, notes) = run(Action::Uninstall, &dir, "u");
    assert_eq!((n, notes.len()), (rendered(features).len() - 1, 1), "{notes:?}");
    assert_eq!(std::fs::read_to_string(dir.join("references/team.md")).unwrap(), "my notes", "left alone");
    assert_eq!(run(Action::Install, &dir, "i").0, rendered(features).len());
    assert_eq!(std::fs::read_to_string(dir.join("references/team.md.borg-backup-i")).unwrap(), "my notes", "backed up");
    assert!(matches!(state(&at(&dir), features), State::Current));
}

#[test]
fn an_older_borgs_retired_file_goes_and_an_edited_one_stays() {
    let dir = tmp("retired").join("borg");
    run(Action::Install, &dir, "a");
    let old = dir.join("references/hive.md");
    let features = Features::default();
    let shipped = std::process::Command::new("git")
        .args(["show", "188c262:crates/borg/assets/skills/borg/references/hive.md"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|o| o.status.success());
    if let Some(o) = shipped {
        std::fs::write(&old, &o.stdout).unwrap();
        assert!(matches!(state(&at(&dir), features), State::Stale), "a leftover of an older borg asks for a reinstall");
        assert_eq!(run(Action::Install, &dir, "b").0, 1);
        assert!(!old.exists());
    }
    std::fs::write(&old, "my notes").unwrap();
    assert!(matches!(state(&at(&dir), features), State::Current), "the engineer's own file is not borg's");
    assert_eq!(run(Action::Install, &dir, "c").0, 0);
    assert_eq!(std::fs::read_to_string(&old).unwrap(), "my notes");
}

/// Else an update leaves the old guidance and an uninstall leaves files. The hashes of what a release installs go into
/// `RETIRED` with the first change after it.
#[test]
fn what_the_last_release_installed_is_known_for_every_selection() {
    const SKILL: &str = "crates/borg/assets/skills/borg/";
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).output().ok()?;
        out.status.success().then(|| String::from_utf8(out.stdout).unwrap())
    };
    let Some(tag) = git(&["describe", "--tags", "--abbrev=0", "--match", "v*"]) else {
        eprintln!("skipped: no release in this copy of the repository");
        return;
    };
    let tag = tag.trim();
    let mut unknown = std::collections::BTreeSet::new();
    for path in git(&["ls-tree", "-r", "--name-only", tag, SKILL]).unwrap().lines() {
        let (rel, text) = (path.strip_prefix(SKILL).unwrap(), git(&["show", &format!("{tag}:{path}")]).unwrap());
        for features in assets::variants() {
            let installed = assets::render(&text, features);
            if !assets::entries().any(|asset| asset.0 == rel && assets::owned(asset, &installed)) {
                unknown.insert(format!("{rel} {}", blake3::hash(installed.as_bytes()).to_hex()));
            }
        }
    }
    assert!(unknown.is_empty(), "{tag}: {unknown:#?}");
}

#[cfg(unix)]
#[test]
fn symlinks_a_linked_file_is_replaced_and_a_linked_directory_left_alone() {
    let home = tmp("links");
    let outside = home.join("checkout.md");
    std::fs::write(&outside, "checkout").unwrap();
    let dir = home.join("borg");
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("SKILL.md")).unwrap();
    run(Action::Install, &dir, "a");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "checkout", "not written through");
    assert!(matches!(state(&at(&dir), Features::default()), State::Current));

    let linked_dir = home.join("linked");
    std::os::unix::fs::symlink(home.join("elsewhere"), &linked_dir).unwrap();
    let (n, notes) = run(Action::Install, &linked_dir, "b");
    assert_eq!((n, notes.len()), (0, 1));
    assert!(!home.join("elsewhere").exists());
    assert!(matches!(state(&at(&linked_dir), Features::default()), State::Linked));
}

#[test]
fn refresh_can_restore_missing_guidance_and_remove_other_owned_variants() {
    let dir = tmp("refresh").join("borg");
    run(Action::Install, &dir, "full");
    let handoff = dir.join("references/handoff.md");
    let vectors = dir.join("references/vectors.md");
    std::fs::remove_file(&handoff).unwrap();
    let messaging = Features { messaging: true, ..Features::NONE };
    let (changes, notes) = refresh(&at(&dir), messaging).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    apply_all(&changes, "messaging");
    assert!(handoff.is_file(), "refresh repairs missing enabled guidance");
    assert!(!vectors.exists(), "refresh removes disabled guidance");
    assert!(managed(&at(&dir)));
    assert!(matches!(state(&at(&dir), messaging), State::Current));
    assert!(matches!(state(&at(&dir), Features::default()), State::Stale));
    assert!(refresh(&at(&dir), messaging).unwrap().0.is_empty());

    let (changes, notes) = plan(Action::Uninstall, Some(&at(&dir)), Features::NONE).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    apply_all(&changes, "uninstall");
    assert!(!handoff.exists());
    assert!(!dir.join("SKILL.md").exists());
    assert!(!managed(&at(&dir)), "backups alone do not mark a directory managed");
}

#[test]
fn refresh_warns_and_preserves_foreign_guidance_including_an_omitted_file() {
    let dir = tmp("refresh-foreign").join("borg");
    run(Action::Install, &dir, "full");
    let edited = [dir.join("SKILL.md"), dir.join("references/vectors.md")];
    for path in &edited {
        std::fs::write(path, "my notes").unwrap();
    }
    let (changes, notes) = refresh(&at(&dir), Features::NONE).unwrap();
    apply_all(&changes, "neutral");
    assert!(!dir.join("references/handoff.md").exists());
    for path in edited {
        assert!(notes.iter().any(|n| n.is_about(&path)), "{path:?}: {notes:?}");
        assert_eq!(std::fs::read_to_string(path).unwrap(), "my notes");
    }
    assert!(matches!(state(&at(&dir), Features::NONE), State::Stale));
}

#[cfg(unix)]
#[test]
fn refresh_and_uninstall_leave_exact_copies_behind_links_alone() {
    use std::os::unix::fs::symlink;
    let home = tmp("refresh-links");
    let outside = home.join("outside");
    run(Action::Install, &outside, "full");
    let dir = home.join("borg");
    std::fs::create_dir_all(&dir).unwrap();
    let skill = dir.join("SKILL.md");
    let refs = dir.join("references");
    symlink(outside.join("SKILL.md"), &skill).unwrap();
    symlink(outside.join("references"), &refs).unwrap();
    let linked_parent = home.join("alias");
    symlink(&home, &linked_parent).unwrap();

    assert!(!managed(&at(&dir)), "linked copies never count as managed");
    for (changes, notes) in [refresh(&at(&dir), Features::NONE).unwrap(), plan(Action::Uninstall, Some(&at(&dir)), Features::NONE).unwrap()] {
        assert!(changes.is_empty(), "{changes:?}");
        assert!(notes.iter().any(|n| n.is_about(&skill)) && notes.iter().any(|n| n.is_about(&refs)), "{notes:?}");
    }
    assert!(refresh(&at(&linked_parent.join("outside")), Features::NONE).unwrap().0.is_empty());
    assert!(matches!(state(&at(&outside), Features::default()), State::Current));
}

#[test]
fn doctor_warns_on_a_missing_skill_only_where_borg_is_wired() {
    let dir = tmp("doctor").join("borg");
    let features = Features::default();
    assert!(checks("x", Some(&at(&dir)), false, features).is_empty());
    assert_eq!(checks("x", Some(&at(&dir)), true, features)[0].0, Level::Warn);
    assert!(checks("x", None, true, features).is_empty(), "a harness without skills");
    assert_eq!(status("x", None, features), None);
    run(Action::Install, &dir, "a");
    assert_eq!(checks("x", Some(&at(&dir)), true, features)[0].0, Level::Ok);
    assert!(status("x", Some(&at(&dir)), features).unwrap().starts_with("skill installed"));
}
