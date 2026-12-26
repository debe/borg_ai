//! The kind of a command: what it has in common with others that need about as much. Two runs are of one kind
//! if they are in one repository, in any of its work trees and directories, and start the same program with
//! the same subcommand. A kind is a hash, like a command's own key (model.rs `profile_key`): its text is
//! never stored.
//!
//! **The subcommand** is the first argument that is no option (`-q`, `+nightly`), if it is a plain lower-case
//! word: `cargo test` from `cargo -q test -p api`. A path, a file name, a number or an assignment is none, and
//! the program then is the whole kind. An option's value that is a plain word is taken for one, which only
//! makes a kind narrower. For a program whose words are tasks ([`TASKS`]) they are left out: there are too
//! many of them, and in any order.
//!
//! A program that only starts another one ([`STARTERS`]) has no kind: `sh -c` may be anything.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use super::ProfileKey;
use super::model::hash_field;

/// Protocol: what the hash is about. Another rule needs another word, or old and new kinds mix.
const DOMAIN: &[u8] = b"borg-schedule-kind-v1";
const TASKS: [&str; 10] = ["gradle", "gradlew", "gmake", "just", "make", "mvn", "mvnw", "ninja", "rake", "task"];
pub(super) const STARTERS: [&str; 18] =
    ["ash", "bash", "dash", "doas", "env", "fish", "ionice", "ksh", "nice", "nohup", "setsid", "sh", "stdbuf", "sudo", "time", "timeout", "xargs", "zsh"];

/// The key of the kind of `argv` run in `cwd`, which the caller resolved.
pub(super) fn key(cwd: &Path, argv: &[OsString]) -> Option<ProfileKey> {
    let (program, subcommand) = kind(argv)?;
    let repo = crate::worktree::git_dirs(cwd);
    let (place, path) = repo.as_ref().map_or((&b"dir"[..], cwd), |(_, common)| (b"git", common.as_path()));
    let mut hash = blake3::Hasher::new();
    let fields = [DOMAIN, place, path.as_os_str().as_encoded_bytes(), program.as_encoded_bytes()];
    fields.into_iter().chain(subcommand.map(str::as_bytes)).for_each(|field| hash_field(&mut hash, field));
    Some(hash.finalize().to_hex().as_str().to_owned())
}

fn kind(argv: &[OsString]) -> Option<(&OsStr, Option<&str>)> {
    let (first, rest) = argv.split_first()?;
    let program = Path::new(first).file_name()?;
    let one_of = |names: &[&str]| program.to_str().is_some_and(|name| names.contains(&name));
    if one_of(&STARTERS) {
        return None;
    }
    let option = |arg: &&OsString| matches!(arg.as_encoded_bytes().first(), Some(b'-' | b'+')) && *arg != "--";
    let subcommand = rest.iter().find(|arg| !option(arg)).and_then(|arg| arg.to_str()).filter(|word| plain(word));
    Some((program, subcommand.filter(|_| !one_of(&TASKS))))
}

fn plain(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase()) && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::schedule::journal::bench::Files;

    fn words(line: &str) -> Vec<OsString> {
        line.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn a_kind_is_the_program_and_its_subcommand() {
        let of = |line: &str| kind(&words(line)).map(|(program, sub)| (program.to_str().unwrap().to_owned(), sub.map(str::to_owned)));
        for (line, program, sub) in [
            ("cargo test", "cargo", "test"),
            ("/opt/bin/cargo +nightly -q test -p api --lib", "cargo", "test"),
            ("npm run-script build", "npm", "run-script"),
            ("cargo", "cargo", ""),
            ("cargo --version", "cargo", ""),
            ("cargo -- test", "cargo", ""),
            ("cargo --manifest-path a/Cargo.toml test", "cargo", ""),
            ("./gradlew build test", "gradlew", ""),
            ("make -j4 all", "make", ""),
            ("python train.py fast", "python", ""),
            ("sleep 5", "sleep", ""),
            ("tool KEY=value run", "tool", ""),
            ("tool Test", "tool", ""),
        ] {
            assert_eq!(of(line), Some((program.to_owned(), Some(sub.to_owned()).filter(|sub| !sub.is_empty()))), "{line}");
        }
        for line in ["sh -c x", "/bin/bash build.sh", "env A=1 cargo test", "timeout 9 cargo test", "/"] {
            assert_eq!(of(line), None, "{line}");
        }
        assert_eq!(kind(&[]), None);
    }

    #[test]
    fn a_kind_is_the_same_all_over_one_repository_and_nowhere_else() {
        let root = Files(std::env::temp_dir().join(format!("borg-kind-{}", std::process::id())));
        for dir in ["a/.git/objects", "a/deep", "b/.git/objects", "c", "a/.git/worktrees/w", "w"] {
            fs::create_dir_all(root.0.join(dir)).unwrap();
        }
        fs::write(root.0.join("w/.git"), format!("gitdir: {}\n", root.0.join("a/.git/worktrees/w").display())).unwrap();
        fs::write(root.0.join("a/.git/worktrees/w/commondir"), "../..\n").unwrap();
        let of = |dir: &str, line: &str| key(&root.0.join(dir).canonicalize().unwrap(), &words(line)).unwrap();
        let test = of("a", "cargo test -p api");
        assert_eq!([of("a/deep", "cargo test"), of("w", "/usr/bin/cargo -v test")], [test.clone(), test.clone()]);
        for other in [of("b", "cargo test"), of("c", "cargo test"), of("a", "cargo build"), of("a", "cargo"), of("a", "go test")] {
            assert_ne!(other, test);
        }
        assert!(crate::schedule::types::key_ok(&test), "a hash and no text: {test}");
        assert_ne!(test, crate::schedule::model::profile_key(&root.0.join("a"), &words("cargo test")));
    }
}
