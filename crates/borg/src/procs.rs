//! What the kernel says about a process: its command name, parent and start time, the command names of
//! its ancestors, and what it was started with. listen.rs finds the harness process of a hook here;
//! harness/mod.rs `innermost` tells nested harnesses apart by the ancestors; schedule/describe.rs names
//! the drone and the purpose of a local job by [`started`].
//!
//! Costs: [`stat`] reads one small file (one syscall on macOS); [`ancestry`] at most [`ANCESTRY`] of
//! them; [`started`] two small files and a link (three syscalls on macOS).

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;

/// Guard: the most processes an ancestry walk goes up (listen.rs `ancestor`, [`ancestry`]); a chain
/// deeper than this is no harness's, and the walk ends whatever `/proc` reports.
pub const ANCESTRY: usize = 16;

/// A process's command name, parent and start time (`/proc/<pid>/stat` on Linux, `proc_pidinfo` on
/// macOS).
#[cfg(target_os = "macos")]
#[must_use]
pub fn stat(pid: u32) -> Option<(String, u32, u64)> {
    // SAFETY: a plain C struct, all zeroes valid.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: proc_pidinfo writes at most `size` bytes into `info`, a plain C struct of that size.
    let n = unsafe { libc::proc_pidinfo(libc::c_int::try_from(pid).ok()?, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    if n != size {
        return None;
    }
    let comm: Vec<u8> = info.pbi_comm.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    Some((String::from_utf8_lossy(&comm).into_owned(), info.pbi_ppid, info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec))
}

/// A process's command name, parent and start time (`/proc/<pid>/stat` on Linux, `proc_pidinfo` on
/// macOS).
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn stat(pid: u32) -> Option<(String, u32, u64)> {
    // The name can be any bytes: the kernel cuts it, also inside a character.
    let bytes = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let s = String::from_utf8_lossy(&bytes);
    let (l, r) = (s.find('(')?, s.rfind(')')?);
    let rest: Vec<&str> = s.get(r + 2..)?.split_whitespace().collect();
    // After the command: state, ppid, ..., starttime (field 22 of stat(5), the 20th after it).
    Some((s.get(l + 1..r)?.to_string(), rest.get(1)?.parse().ok()?, rest.get(19)?.parse().ok()?))
}

/// The command names of process `pid`'s ancestors, its parent first, at most [`ANCESTRY`] of them: up to
/// init, or to a process that cannot be read. Shells and wrappers included, so a caller matches what
/// it looks for and skips the rest.
#[must_use]
pub fn ancestry_of(pid: u32) -> Vec<String> {
    let mut out = Vec::new();
    let mut next = stat(pid).map(|(_, parent, _)| parent);
    while let Some(pid) = next.filter(|&pid| pid > 1 && out.len() < ANCESTRY) {
        next = stat(pid).map(|(comm, parent, _)| {
            out.push(comm);
            parent
        });
    }
    out
}

/// [`ancestry_of`] this process.
#[must_use]
pub fn ancestry() -> Vec<String> {
    ancestry_of(std::process::id())
}

/// What a live process was started with, and the directory it is in now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Started {
    /// The program as it was called, then its arguments: any bytes but NUL.
    pub argv: Vec<OsString>,
    /// None when the kernel does not tell.
    pub cwd: Option<PathBuf>,
    /// The variables the caller asked for that were set at the start, in the process's order. An
    /// environment holds secrets, so no other variable leaves this module.
    pub env: Vec<(&'static str, OsString)>,
}

/// What process `pid` was started with; of its environment only `names`. None when it is gone or
/// another user's. The pid may be reused at any time: compare [`stat`]'s start time before and after.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn started(pid: u32, names: &[&'static str]) -> Option<Started> {
    let argv = strings(&std::fs::read(format!("/proc/{pid}/cmdline")).ok()?).map(owned).collect();
    let env = std::fs::read(format!("/proc/{pid}/environ")).map(|bytes| only(strings(&bytes), names)).unwrap_or_default();
    Some(Started { argv, cwd: std::fs::read_link(format!("/proc/{pid}/cwd")).ok(), env })
}

/// What process `pid` was started with; of its environment only `names`. None when it is gone or
/// another user's. The pid may be reused at any time: compare [`stat`]'s start time before and after.
#[cfg(target_os = "macos")]
#[must_use]
pub fn started(pid: u32, names: &[&'static str]) -> Option<Started> {
    let native = libc::c_int::try_from(pid).ok()?;
    let mut size = [0; size_of::<libc::c_int>()];
    sysctl(&mut [libc::CTL_KERN, libc::KERN_ARGMAX], &mut size)?;
    let mut bytes = vec![0; usize::try_from(libc::c_int::from_ne_bytes(size)).ok()?];
    let answer = sysctl(&mut [libc::CTL_KERN, libc::KERN_PROCARGS2, native], &mut bytes)?;
    Some(Started { cwd: cwd(native), ..procargs2(answer, names)? })
}

#[cfg(target_os = "macos")]
fn sysctl<'a>(mib: &mut [libc::c_int], bytes: &'a mut [u8]) -> Option<&'a [u8]> {
    let depth = libc::c_uint::try_from(mib.len()).ok()?;
    let mut size = bytes.len();
    // SAFETY: `mib` holds `depth` integers, `bytes` is writable for `size` bytes, and the null new-value
    // pointer asks for no change.
    let result = unsafe { libc::sysctl(mib.as_mut_ptr(), depth, bytes.as_mut_ptr().cast(), &raw mut size, std::ptr::null_mut(), 0) };
    if result == 0 { bytes.get(..size) } else { None }
}

#[cfg(target_os = "macos")]
fn cwd(pid: libc::c_int) -> Option<PathBuf> {
    // SAFETY: a plain C struct of integers and character arrays, all zeroes valid.
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(size_of::<libc::proc_vnodepathinfo>()).ok()?;
    // SAFETY: proc_pidinfo writes at most `size` bytes into `info`, a plain C struct of that size.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size) };
    if n != size {
        return None;
    }
    let path: Vec<u8> = info.pvi_cdir.vip_path.as_flattened().iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    (!path.is_empty()).then(|| PathBuf::from(owned(&path)))
}

/// The arguments and the wanted variables in a `KERN_PROCARGS2` answer: the argument count, the path of
/// the executable, NUL padding, the arguments, then the environment up to an empty string. It holds no directory.
#[cfg(any(test, target_os = "macos"))]
fn procargs2(bytes: &[u8], names: &[&'static str]) -> Option<Started> {
    let (count, rest) = bytes.split_first_chunk()?;
    let count = usize::try_from(libc::c_int::from_ne_bytes(*count)).ok()?;
    let padding = rest.get(rest.iter().position(|&b| b == 0)?..)?;
    let mut all = strings(padding.get(padding.iter().position(|&b| b != 0)?..)?);
    let argv = all.by_ref().take(count).map(owned).collect();
    Some(Started { argv, cwd: None, env: only(all.take_while(|s| !s.is_empty()), names) })
}

/// NUL-terminated strings, empty ones included.
fn strings(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.split_inclusive(|&b| b == 0).map(|s| s.strip_suffix(&[0]).unwrap_or(s))
}

fn owned(bytes: &[u8]) -> OsString {
    OsStr::from_bytes(bytes).to_owned()
}

/// The `NAME=value` entries called one of `names`; the first of a repeated name, as `getenv` reads it.
fn only<'a>(entries: impl Iterator<Item = &'a [u8]>, names: &[&'static str]) -> Vec<(&'static str, OsString)> {
    let mut out: Vec<(&'static str, OsString)> = Vec::new();
    for entry in entries {
        let Some(at) = entry.iter().position(|&b| b == b'=') else { continue };
        let (name, value) = entry.split_at(at);
        if let Some(&name) = names.iter().find(|n| n.as_bytes() == name)
            && !out.iter().any(|(seen, _)| *seen == name)
        {
            out.push((name, owned(value.get(1..).unwrap_or_default())));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_has_a_readable_parent() {
        let (_, ppid, _) = stat(std::process::id()).unwrap();
        assert_eq!(ppid, std::os::unix::process::parent_id());
        let chain = ancestry();
        assert!(!chain.is_empty() && chain.len() <= ANCESTRY, "{chain:?}");
        assert_eq!(chain[0], stat(ppid).unwrap().0);
    }

    #[test]
    fn a_process_whose_name_is_cut_inside_a_character_is_read() {
        let dir = std::env::temp_dir().join(format!("borg-procs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Linux keeps 15 bytes of a name: the first half of the last letter.
        let program = dir.join("aaaaaaaaaaaaaa\u{e4}");
        std::os::unix::fs::symlink("/bin/cat", &program).unwrap();
        let mut child = std::process::Command::new(&program).stdin(std::process::Stdio::piped()).spawn().unwrap();
        let read = stat(child.id());
        drop(child.stdin.take());
        child.wait().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read.map(|(_, parent, _)| parent), Some(std::process::id()));
    }

    #[test]
    fn the_ancestors_of_another_process_start_at_its_own_parent() {
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let chain = ancestry_of(child.id());
        let own = stat(std::process::id()).unwrap().0;
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(chain[0], own);
        assert_eq!(chain[1..], ancestry()[..chain.len() - 1]);
        assert!(ancestry_of(child.id()).is_empty(), "a dead process has none");
    }

    #[test]
    fn a_process_is_read_with_only_the_variables_asked_for() {
        let odd = OsStr::from_bytes(b"\xff\xfe");
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let mut child = std::process::Command::new("/bin/sh")
            .args([OsStr::new("-c"), OsStr::new("echo; read x"), OsStr::new(""), odd])
            .env_clear()
            .envs([("WANTED", "a=b"), ("API_TOKEN", "hunter2")])
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // It runs once it wrote its line: until then the kernel may show no arguments yet.
        std::io::Read::read_exact(child.stdout.as_mut().unwrap(), &mut [0]).unwrap();
        let read = started(child.id(), &["WANTED", "ABSENT"]);
        drop(child.stdin.take());
        child.wait().unwrap();
        let read = read.unwrap();
        assert_eq!(read.argv, [OsStr::new("/bin/sh"), OsStr::new("-c"), OsStr::new("echo; read x"), OsStr::new(""), odd]);
        assert_eq!(read.cwd, Some(dir));
        assert_eq!(read.env, [("WANTED", OsString::from("a=b"))]);
        assert_eq!(started(child.id(), &["WANTED"]), None, "a dead process");
    }

    #[test]
    fn a_darwin_answer_splits_into_arguments_and_variables() {
        let mut bytes = 3_i32.to_ne_bytes().to_vec();
        bytes.extend_from_slice(b"/bin/borg\0\0\0\0borg\0\0-x\0WANTED=1\0SECRET=2\0WANTED=3\0\0WANTED=stack\0");
        let Started { argv, cwd: None, env } = procargs2(&bytes, &["WANTED"]).unwrap() else { panic!("the answer holds no directory") };
        assert_eq!(argv, ["borg", "", "-x"]);
        assert_eq!(env, [("WANTED", OsString::from("1"))]);
        for cut in [&bytes[..0], &bytes[..3], &bytes[..8], &bytes[..16]] {
            assert_eq!(procargs2(cut, &["WANTED"]), None, "{cut:?}");
        }
        assert_eq!(procargs2(&(-1_i32).to_ne_bytes(), &[]), None);
    }
}
