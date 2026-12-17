//! The processes this one runs under: a process's command name, parent and start time, and the
//! command names of this process's ancestors. listen.rs finds the harness process of a hook here;
//! harness/mod.rs `innermost` tells nested harnesses apart by them.
//!
//! Costs: [`stat`] reads one small file (one syscall on macOS); [`ancestry`] at most [`ANCESTRY`] of them.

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
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (l, r) = (s.find('(')?, s.rfind(')')?);
    let rest: Vec<&str> = s.get(r + 2..)?.split_whitespace().collect();
    // After the command: state, ppid, ..., starttime (field 22 of stat(5), the 20th after it).
    Some((s.get(l + 1..r)?.to_string(), rest.get(1)?.parse().ok()?, rest.get(19)?.parse().ok()?))
}

/// The command names of this process's ancestors, its parent first, at most [`ANCESTRY`] of them: up to
/// init, or to a process that cannot be read. Shells and wrappers included, so a caller matches what
/// it looks for and skips the rest.
#[must_use]
pub fn ancestry() -> Vec<String> {
    let mut out = Vec::new();
    let mut pid = std::os::unix::process::parent_id();
    while out.len() < ANCESTRY && pid > 1 {
        let Some((comm, parent, _)) = stat(pid) else { break };
        out.push(comm);
        pid = parent;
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
}
