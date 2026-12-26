//! A command line as one line of text that is safe to show: no secret borg can recognise, nothing that
//! draws on the terminal, any bytes. notes.rs `redacted` knows secrets in text; a command line also has
//! secrets that only its arguments tell: the one after a flag (`--password x`), and where a value ends.
//!
//! What a secret's name or flag announces is hidden to the end of its argument, spaces included. Only the
//! script of `sh -c` is read further, word by word, since its first words are often `NAME=value`: there a
//! value ends with its shell word. Other scripts (`python -c`) follow other rules and count as one value.
//!
//! This is best effort: a secret in a form not known here is shown. Only live jobs are described this way,
//! to the user whose `ps` shows the same text.
//!
//! Cost: O(bytes), at most [`COMMAND_BYTES`].

use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::names;
use crate::notes::{REDACTED, names_secret, redacted};

/// Guard: the bytes of a command read for one line of a view that is redrawn every second. Only whole
/// arguments count, since the first half of a secret does not look like one.
const COMMAND_BYTES: usize = 4096;

/// Programs with a short flag whose value is a password, and whether that may be the next word; glued to
/// the flag it always may. The database clients are those of notes.rs, for a password with a space.
const CLIENTS: [(&str, &str, bool); 10] = [
    ("redis-cli", "-a", true),
    ("valkey-cli", "-a", true),
    ("http", "-a", true),
    ("https", "-a", true),
    ("xh", "-a", true),
    ("mysql", "-p", false),
    ("mysqldump", "-p", false),
    ("mysqladmin", "-p", false),
    ("mariadb", "-p", false),
    ("psql", "-p", false),
];

/// curl's short flags without a value, which may stand before `u` in one word: `-sSuann:password`.
const SWITCHES: &str = "#012346BGIJLMNORSafgijklnpqsv";

/// What opens or closes a nested string around a name or a flag.
const QUOTES: [char; 6] = ['"', '\'', '`', '\\', '(', ')'];

/// `argv` as one line: the program by its file name, then the arguments.
pub(super) fn text(argv: &[OsString]) -> String {
    let mut line = Line::default();
    let mut read = 0;
    let mut shell = false;
    let mut before = "";
    for (i, arg) in argv.iter().enumerate() {
        read += arg.len();
        if read > COMMAND_BYTES {
            line.gap();
            line.out.push('…');
            break;
        }
        let name = Path::new(arg).file_name().unwrap_or(arg);
        let script = shell && short_flag(before, &['c']);
        line.argument(if i == 0 { name } else { arg }, script);
        shell |= name.to_str().is_some_and(|n| n.ends_with("sh"));
        before = arg.to_str().unwrap_or_default();
    }
    // Once more over the whole line, for what spans arguments.
    redacted(&line.out).into_owned()
}

/// What the word after a flag is.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Next {
    #[default]
    Shown,
    Secret,
    /// `user:password`.
    Login,
}

#[derive(Default)]
struct Line {
    out: String,
    next: Next,
    /// The flag of the last of [`CLIENTS`] named so far.
    client: Option<(&'static str, bool)>,
}

impl Line {
    fn gap(&mut self) {
        if !self.out.is_empty() {
            self.out.push(' ');
        }
    }

    fn argument(&mut self, arg: &OsStr, script: bool) {
        let raw = arg.to_string_lossy();
        if script && self.next == Next::Shown {
            let text = names::plain(&raw);
            // A comment or a here-document may hold a lone quote, after which no word ends where it seems to.
            if !(text.contains("<<") || text.contains(" #") || text.starts_with('#')) {
                return self.script(&text);
            }
        }
        // notes.rs first, while the line ends it looks for are there.
        self.word(&names::plain(&redacted(&raw)));
    }

    /// The script of `sh -c`, word by word.
    fn script(&mut self, text: &str) {
        let mut rest = text;
        loop {
            let (word, tail) = rest.split_at(word_end(rest));
            self.word(word);
            let Some(tail) = tail.strip_prefix(' ') else { return };
            // `Authorization: Scheme value` outside quotes is no shell syntax: nothing tells its end.
            if self.next == Next::Secret && word.ends_with(':') {
                return self.word(tail);
            }
            rest = tail;
        }
    }

    /// One argument, or one word of a script, without the secret in it.
    fn word(&mut self, word: &str) {
        self.gap();
        let inside = self.secret_at(word);
        let from = match self.next {
            Next::Secret => Some(0),
            Next::Login => login(word).or(inside),
            Next::Shown => inside,
        };
        self.next = self.after(word);
        match from.filter(|&at| at == 0 || at < word.len()).and_then(|at| word.get(..at)) {
            Some(shown) => self.out.extend([shown, REDACTED]),
            None => self.out.push_str(word),
        }
    }

    fn after(&self, word: &str) -> Next {
        let word = word.trim_matches(QUOTES);
        let header = word.strip_suffix(':').is_some_and(|w| names_secret(w.rsplit(|c| !in_name(c)).next().unwrap_or_default()));
        if header { Next::Secret } else { self.flag(word) }
    }

    /// What follows `word` if that is a flag.
    fn flag(&self, word: &str) -> Next {
        if word.starts_with('-') && names_secret(word) || self.client.is_some_and(|(flag, apart)| apart && flag == word) {
            return Next::Secret;
        }
        if short_flag(word, &['u', 'U']) || login_flag(word) { Next::Login } else { Next::Shown }
    }

    /// Where the first secret in `text` starts; the end of `text` when only its name is there.
    fn secret_at(&mut self, text: &str) -> Option<usize> {
        let mut at = assignment(text);
        let mut rest = text;
        while at.is_none() {
            rest = rest.trim_start_matches(|c| !in_name(c));
            if rest.is_empty() {
                return None;
            }
            let (name, tail) = rest.split_at(rest.find(|c| !in_name(c)).unwrap_or(rest.len()));
            let offset = text.len() - rest.len();
            let opens = text.get(..offset).is_some_and(|before| before.chars().all(|c| QUOTES.contains(&c)));
            at = value(name, tail).or_else(|| self.flagged(rest, name, opens)).map(|within| offset + within);
            if let Some(&(_, flag, apart)) = CLIENTS.iter().find(|(client, ..)| *client == name && !tail.starts_with([':', '/'])) {
                self.client = Some((flag, apart));
            }
            rest = tail;
        }
        at
    }

    /// Where the secret behind the flag that `rest` starts with starts; `name` is that flag as far as it reads
    /// as a name, and `opens` that nothing but quotes stands before it in its argument or word.
    fn flagged(&self, rest: &str, name: &str, opens: bool) -> Option<usize> {
        if !name.starts_with('-') {
            return None;
        }
        self.glued(rest, opens).or_else(|| self.apart(rest, name))
    }

    /// The value follows a short flag directly, whatever character or quote it starts with. That of a flag
    /// that opens its word goes to the end of the word.
    fn glued(&self, rest: &str, opens: bool) -> Option<usize> {
        let after = |len: usize| rest.get(len..).filter(|v| !v.trim_matches(QUOTES).is_empty() && (opens || !v.starts_with(' ')));
        if let Some((own, _)) = self.client.filter(|(own, _)| rest.starts_with(own) && after(own.len()).is_some()) {
            return Some(own.len());
        }
        let switches = rest.strip_prefix('-')?;
        let at = switches.find(|c| !SWITCHES.contains(c)).filter(|&at| switches[at..].starts_with(['u', 'U']))?;
        let len = "-".len() + at + "u".len();
        let value = after(len).filter(|v| !v.starts_with('='))?;
        login(if opens { value } else { nested_word(value) }).map(|at| len + at)
    }

    /// The value comes after a space or a comma.
    fn apart(&self, rest: &str, name: &str) -> Option<usize> {
        let tail = rest.get(name.len()..)?;
        let found = tail.trim_start_matches(|c| c == ' ' || c == ',' || QUOTES.contains(&c));
        let gap = tail.len() - found.len();
        // Before the quote that opens the value, which tells where it ends.
        let start = tail.get(..gap)?.rfind([' ', ','])? + 1;
        if found.is_empty() {
            return None;
        }
        match self.flag(name) {
            Next::Shown => None,
            Next::Secret => Some(name.len() + gap),
            Next::Login => login(nested_word(tail.get(start..)?)).map(|at| name.len() + start + at),
        }
    }
}

/// The word `text` starts with, inside a string. After an escaped quote nothing tells its end: all of it.
fn nested_word(text: &str) -> &str {
    if text.starts_with('\\') { text } else { text.get(..word_end(text)).unwrap_or(text) }
}

fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')
}

/// `-c`, also as the last of several short flags in one word: `-lc`.
fn short_flag(word: &str, letters: &[char]) -> bool {
    word.strip_prefix('-').is_some_and(|w| w.ends_with(letters) && w.bytes().all(|b| b.is_ascii_alphabetic()))
}

fn login_flag(word: &str) -> bool {
    matches!(word, "--user" | "--proxy-user")
}

/// Where the password of `user:password` starts; a URL has none here, notes.rs knows those.
fn login(text: &str) -> Option<usize> {
    let at = text.find(':')? + 1;
    (!text.get(at..)?.starts_with("//")).then_some(at)
}

/// Where the value of `NAME=value` starts: as in an .env file, any upper-case name may hold a secret.
fn assignment(text: &str) -> Option<usize> {
    let (name, _) = text.split_once('=')?;
    let upper = name.starts_with(|c: char| c.is_ascii_uppercase()) && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    upper.then_some(name.len() + 1)
}

/// Where the secret assigned to `name` starts, counted from the name: `name=x`, `name: x`, `"name": "x"`,
/// `\"name\":\"x\"`, `[name]=x`.
fn value(name: &str, tail: &str) -> Option<usize> {
    let assigned = tail.trim_start_matches(['"', '\'', '\\', ']', '+', '?', ' ']);
    let value = assigned.trim_start_matches([':', '=', '>']).trim_start();
    if !assigned.starts_with([':', '=']) {
        return None;
    }
    let at = name.len() + tail.len() - value.len();
    if login_flag(name) {
        return login(value).map(|within| at + within);
    }
    names_secret(name).then_some(at)
}

/// Where the shell word `text` starts with ends: at a space outside quotes, `$(…)`, `(…)`, `${…}` and
/// backticks. One that is never closed takes the rest, so that more is hidden rather than less.
fn word_end(text: &str) -> usize {
    let mut open: Vec<char> = Vec::new();
    let mut escaped = false;
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        let inner = open.last().copied();
        if std::mem::take(&mut escaped) {
            before = ' ';
            continue;
        }
        match (inner, c) {
            (None, ' ') => return at,
            (Some('\''), '\\') => {}
            (_, '\\') => escaped = true,
            (Some(ANSI), '\'') => drop(open.pop()),
            (Some(close), _) if close == c => drop(open.pop()),
            (Some('\'' | ANSI), _) => {}
            _ => open.extend(closer(inner == Some('"'), before, c)),
        }
        before = c;
    }
    text.len()
}

/// Stands for the end of `$'…'`, in which, unlike in `'…'`, a backslash escapes.
const ANSI: char = '$';

/// What ends the nesting that `c`, after `before`, opens; inside double quotes only `$(`, `${` and backticks do.
fn closer(quoted: bool, before: char, c: char) -> Option<char> {
    match c {
        '`' => Some('`'),
        '(' if !quoted || before == '$' => Some(')'),
        '{' if before == '$' => Some('}'),
        '"' if !quoted => Some('"'),
        '\'' if !quoted => Some(if before == '$' { ANSI } else { '\'' }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt as _;

    use super::*;

    fn line(args: &[&str]) -> String {
        text(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn a_harmless_command_is_shown_as_it_is() {
        assert_eq!(line(&["/opt/tools/gradlew", ":test", "--rerun", "--tests", "a.b.C"]), "gradlew :test --rerun --tests a.b.C");
        assert_eq!(line(&["cargo", "test", "-p", "widgets", "--test=api"]), "cargo test -p widgets --test=api");
        assert_eq!(line(&["sh", "-c", "exec make -j\"$CPUS\" all"]), "sh -c exec make -j\"$CPUS\" all");
        assert_eq!(line(&["train", "--tokenizer", "small", "--author", "x"]), "train --tokenizer small --author x");
        assert_eq!(line(&["gradlew", "-Pbundle:a", "-Dsun.x:b", ":unit:test"]), "gradlew -Pbundle:a -Dsun.x:b :unit:test");
    }

    #[test]
    fn no_form_of_a_secret_is_shown() {
        let cases: &[&[&str]] = &[
            &["tool", "--password", "hunter2"],
            &["tool", "--token", "hunter2", "run"],
            &["tool", "--api-key", "hunter2 hunter2"],
            &["tool", "-password", "hunter2"],
            &["tool", "--password", "--token", "hunter2"],
            &["tool", "--password=hunter2"],
            &["tool", "--password=correct hunter2"],
            &["tool", "--db.password=a,hunter2"],
            &["env", "DB_PASS=one hunter2", "tool"],
            &["curl", "-H", "Authorization: Basic hunter2"],
            &["curl", "-HX-Api-Key: one hunter2"],
            &["mysql", "-u", "root", "-phunter2", "shop"],
            &["curl", "-sSuann:hunter2", "https://x"],
            &["curl", "-sSu'ann b:hunter2'", "https://x"],
            &["sh", "-c", "curl -sSuann:hunter2 https://x"],
            &["bash", "-c", "sh -c 'curl -fsuann:hunter2 https://x'"],
            &["/usr/bin/mysqldump", "-phunter2"],
            &["curl", "https://ann:hunter2@example.com/"],
            &["sh", "-c", "cd x && tool --password hunter2 && echo done"],
            &["sh", "-c", "tool --password 'one hunter2' run"],
            &["sh", "-c", "tool --password \"a\\\" hunter2\" run"],
            &["sh", "-c", "tool --password one\\ hunter2 run"],
            &["sh", "-c", "tool --password\nhunter2"],
            &["sh", "-c", "bash -c 'tool --token hunter2'"],
            &["sh", "-c", "(--password --token hunter2)"],
            &["sh", "-c", "export PLAIN=1\nANYTHING=hunter2 tool"],
            &["--password", "hunter2"],
            // The name of the secret behind the name of an option.
            &["wget", "--header=Authorization: ApiKey hunter2-hunter2"],
            &["wget", "--header=Authorization: Basic hunter2"],
            &["tool", "--env=DB_PASSWORD=one hunter2"],
            &["tool", "--from-literal=password=one hunter2"],
            &["tool", "--set=db.password=one,hunter2"],
            &["tool", "--set=a=1,db.password=one,hunter2"],
            &["env", "GREETING=one hunter2", "tool"],
            &["tool", "Authorization:", "ApiKey hunter2"],
            // In a script, however it is quoted.
            &["sh", "-c", "curl -H \"Authorization: ApiKey hunter2-hunter2\" https://x"],
            &["sh", "-c", "curl -H 'Authorization: ApiKey hunter2' https://x"],
            &["sh", "-c", "curl -H Authorization:\\ ApiKey\\ hunter2 https://x"],
            &["sh", "-c", "echo Authorization: ApiKey hunter2 | nc x 80"],
            &["sh", "-c", "curl -d \"{\\\"password\\\":\\\"hunter2\\\"}\" https://x"],
            &["sh", "-c", "curl -d '{\"password\": \"one hunter2\"}' https://x"],
            &["sh", "-c", "bash -c \"tool --password \\\"one hunter2\\\" run\""],
            &["sh", "-c", "tool --password=$(echo hunter2)"],
            &["sh", "-c", "tool --password \"$(show \"one hunter2\")\""],
            &["sh", "-c", "tool --password `echo hunter2`"],
            &["sh", "-c", "tool --password ${X:-one hunter2}"],
            &["sh", "-c", "tool --password $'a\\' hunter2'"],
            &["sh", "-c", "grep '\\' f && tool '--password=one hunter2'"],
            &["sh", "-c", "tool --password --token hunter2"],
            &["sh", "-c", "tool --password \\\n  hunter2"],
            &["sh", "-c", "# don't\ntool '--password=one hunter2'"],
            &["sh", "-c", "cat <<E\npassword: one hunter2\nE"],
            &["sh", "-c", "GREETING='one hunter2' tool"],
            &["python3", "-c", "import subprocess; subprocess.run([\"tool\", \"--password\", \"hunter2\"])"],
            &["python3", "-c", "password: str = 'one hunter2'"],
            &["node", "-e", "f({'password': g('one', 'hunter2')})"],
            // A client's own short flag.
            &["curl", "-u", "ann:hunter2", "https://x"],
            &["curl", "-u", "ann:one hunter2"],
            &["curl", "-uann:hunter2"],
            &["curl", "-uann@example.com:hunter2"],
            &["curl", "-sSu", "ann:hunter2"],
            &["curl", "-U", ":hunter2"],
            &["curl", "--user", "ann:hunter2"],
            &["curl", "--proxy-user=ann:hunter2"],
            &["curl", "--proxy-user= ann:hunter2"],
            &["redis-cli", "-h", "x", "-a", "hunter2"],
            &["http", "-a", "ann:hunter2", "x"],
            &["mysql", "-pone hunter2"],
            &["sh", "-c", "curl -u ann:hunter2 https://x"],
            &["sh", "-c", "curl -u 'ann:one hunter2' https://x"],
            &["sh", "-c", "bash -c 'curl -u ann:hunter2 https://x'"],
            &["sh", "-c", "/usr/bin/redis-cli -a hunter2 ping"],
            &["sh", "-c", "bash -c 'redis-cli -a hunter2 ping'"],
            // Glued to it, whatever character the value or its quoting starts with.
            &["sh", "-c", "http -a'ann:hunter2' x"],
            &["sh", "-c", "xh -a\"ann:one hunter2\" x"],
            &["sh", "-c", "redis-cli -a\\ hunter2 ping"],
            &["sh", "-c", "mysql -u root -p'one hunter2' shop"],
            &["sh", "-c", "mysql '-p'\"one hunter2\" shop"],
            &["sh", "-c", "bash -c \"mysql -p'one hunter2' shop\""],
            &["sh", "-c", "mysql -p'one hunter2' shop # nightly"],
            &["mysql", "-p@one hunter2"],
            &["mysql", "-p one hunter2"],
            &["mysql", "-p\u{fc}one hunter2"],
            // A user name with a space.
            &["curl", "-uann b:hunter2"],
            &["sh", "-c", "curl -u'ann b:hunter2' x"],
            &["sh", "-c", "bash -c 'curl -u\"ann b:hunter2\" x'"],
            &["sh", "-c", "bash -c 'curl -u \"ann b:hunter2\" x'"],
            &["sh", "-c", "bash -c \"curl -u \\\"ann b:hunter2\\\" x\""],
            &["python3", "-c", "run(['curl', '-u', 'ann b:hunter2'])"],
        ];
        for case in cases {
            let shown = line(case);
            assert!(!shown.contains("hunter2") && shown.contains(REDACTED), "{case:?} -> {shown}");
        }
        let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
        assert_eq!(line(&["tool", token]), "tool [REDACTED]");
        assert_eq!(line(&["sh", "-c", "tool --password x run"]), "sh -c tool --password [REDACTED] run", "what follows stays");
    }

    #[test]
    fn a_script_shows_what_it_runs_around_a_hidden_value() {
        let cases = [
            ("LEAN_NUM_THREADS=\"$BORG_SCHEDULE_CPU\" exec lake build \"$@\"", "LEAN_NUM_THREADS=[REDACTED] exec lake build \"$@\""),
            ("export A='1 2' B=3\nmake all", "export A=[REDACTED] B=[REDACTED] make all"),
            ("DB_PASS=$(show x) tool run", "DB_PASS=[REDACTED] tool run"),
            ("curl -H \"Authorization: ApiKey x\" https://x && make", "curl -H \"Authorization: [REDACTED] https://x && make"),
            ("curl -u ann:x https://x && make", "curl -u ann:[REDACTED] https://x && make"),
            ("http -a'ann:x' https://x && make", "http -a[REDACTED] https://x && make"),
            ("mysql -p'1 2' shop && make", "mysql -p[REDACTED] shop && make"),
            ("bash -c 'redis-cli -a' && make", "bash -c 'redis-cli -a' && make"),
            ("bash -c 'docker run -u ann img:1'", "bash -c 'docker run -u ann img:1'"),
        ];
        for (script, shown) in cases {
            assert_eq!(line(&["/bin/bash", "-c", script]), format!("bash -c {shown}"));
            assert_eq!(line(&["env", "bash", "-e", "-lc", script, "x"]), format!("env bash -e -lc {shown} x"));
        }
        assert_eq!(line(&["docker", "run", "-u", "ann", "-a", "x", "img"]), "docker run -u ann -a x img");
        assert_eq!(line(&["tool", "-u", "https://x/y"]), "tool -u https://x/y");
    }

    #[test]
    fn a_command_cannot_draw_on_the_terminal() {
        let shown = line(&["/x/\x1b[2Jrm", "a\nb\tc", "\u{9b}31m", "\u{202e}txt\u{2066}", "\u{7}", "\u{2028}z"]);
        assert_eq!(shown, "[2Jrm a b c 31m txt  z");
        assert!(!shown.chars().any(char::is_control));
    }

    #[test]
    fn any_bytes_and_any_length_give_a_line() {
        let argv = [OsString::from("tool"), OsStr::from_bytes(b"a\xff\x1bb").to_owned()];
        assert_eq!(text(&argv), "tool a\u{fffd} b");
        assert_eq!(line(&["sh", "-c", &"x".repeat(COMMAND_BYTES), "tail"]), "sh -c …");
        assert_eq!(text(&[]), "");
        assert_eq!(line(&["/"]), "/");
    }
}
