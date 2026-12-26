//! Commands that let a daemon outside the job do their work: Borg sees a client that only waits, so what such a
//! run used says nothing about what it needs. What it asked for counts (sizing.rs), and it teaches nobody a need.
//!
//! Known by the command line: the program, or any word after a program that only starts another one, such as
//! `sh -c` or `timeout`. Else by the names of the job's processes, looked at once a second, which finds the client
//! that a script or a `make` target starts, but not Gradle's, which is called `java`. A word that only looks like a client (`sh -c 'cd docker; ls'`) costs
//! nothing but the smaller share. A client in a library, as test containers have it, shows in neither.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use super::kind::STARTERS;

/// Protocol: as their processes are called, so at most 15 bytes.
const CLIENTS: [&str; 17] = [
    "bazel",
    "bazelisk",
    "buck2",
    "buildctl",
    "dagger",
    "docker",
    "docker-buildx",
    "docker-compose",
    "earthly",
    "lxc",
    "minikube",
    "mvnd",
    "nerdctl",
    "pants",
    "podman",
    "podman-compose",
    "systemd-run",
];
/// Their processes are called `java` or like the script, with `--no-daemon` too: known by the command line only.
const GRADLE: [&str; 2] = ["gradle", "gradlew"];

pub(super) fn client(program: &str) -> bool {
    CLIENTS.contains(&program)
}

/// Whether the command line starts such a client.
pub(super) fn starts_client(argv: &[OsString]) -> bool {
    let Some((first, rest)) = argv.split_first() else { return false };
    let Some(program) = Path::new(first).file_name().and_then(OsStr::to_str) else { return false };
    if STARTERS.contains(&program) {
        let words = || rest.iter().filter_map(|arg| arg.to_str()).flat_map(words);
        return words().any(client) || (words().any(|word| GRADLE.contains(&word)) && !words().any(|word| word == "--no-daemon"));
    }
    client(program) || (GRADLE.contains(&program) && !rest.iter().take_while(|arg| *arg != "--").any(|arg| arg == "--no-daemon"))
}

/// The words of a shell line, a path by its last part.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let between = |c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '{' | '}' | '`' | '"' | '\'' | '$' | '=');
    text.split(between).map(|word| word.rsplit('/').next().unwrap_or(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_is_known_by_the_program_or_by_a_word_after_a_starter() {
        let of = |argv: &[&str]| starts_client(&argv.iter().map(OsString::from).collect::<Vec<_>>());
        for argv in [
            &["docker", "build", "."][..],
            &["/usr/bin/docker", "compose", "up"],
            &["docker-compose", "up"],
            &["bazel", "test", "//..."],
            &["./gradlew", "test"],
            &["gradle", "test", "--", "--no-daemon"],
            &["sh", "-c", "cd app && /usr/bin/docker build ."],
            &["bash", "-c", "x=$(docker ps);make"],
            &["timeout", "600", "docker", "build", "."],
            &["env", "A=1", "./gradlew", "test"],
        ] {
            assert!(of(argv), "{argv:?}");
        }
        for argv in [
            &["cargo", "test", "docker"][..],
            &["./gradlew", "--no-daemon", "test"],
            &["sh", "-c", "exec ./gradlew --no-daemon test"],
            &["sh", "-c", "make dockerfile"],
            &["make", "image"],
            &["/"],
            &[],
        ] {
            assert!(!of(argv), "{argv:?}");
        }
        assert!(!GRADLE.into_iter().any(client), "docs/commands.md says that only the command line tells");
        assert!(CLIENTS.iter().all(|name| name.len() <= 15), "the kernel cuts a longer name");
    }
}
