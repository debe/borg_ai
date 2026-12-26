//! The private self-exec route only releases an already placed child into its actual argv.

use std::ffi::{CStr, CString, OsStr, OsString, c_char};
use std::fs::File;
use std::io::{self, IsTerminal as _, PipeReader, PipeWriter, Read as _, Write as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _, RawFd};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::{env, ptr};

use crate::schedule::{Demand, LeafId, leaf::Leaf, protocol::Go};

// Wire: preparation is S (static) or C/P (descendant/sibling) plus a parent key, followed
// by the optional leaf identity report. After GO, a pre-exec marker and then a native i32
// only on exec failure.
const GO: u8 = 1;
const READY: u8 = 1;

pub(super) fn spawn(argv: &[OsString], ticket: u64, demand: Demand) -> io::Result<(Child, PipeWriter, PipeReader)> {
    let (permit, gate) = io::pipe()?;
    let (errors, report) = io::pipe()?;
    let (permit_fd, report_fd) = (permit.as_raw_fd(), report.as_raw_fd());
    let mut cmd = Command::new(program()?);
    cmd.args(["schedule", "--launch", &permit_fd.to_string(), &report_fd.to_string(), "--"])
        .args(argv)
        .env("BORG_SCHEDULE_CPU", demand.cpu.to_string())
        .env("BORG_SCHEDULE_MEMORY_MIB", demand.memory_mib.to_string())
        .env("BORG_SCHEDULE_TICKET", ticket.to_string())
        .process_group(0);
    if io::stdin().is_terminal() {
        cmd.stdin(Stdio::null());
    }
    // SAFETY: the two owned child pipe ends stay open across spawn. This post-fork closure only
    // uses fcntl and captures errno; it does not allocate, lock, or consult process state.
    unsafe {
        cmd.pre_exec(move || {
            set_fd_flags(permit_fd, 0)?;
            set_fd_flags(report_fd, 0)
        });
    }
    Ok((cmd.spawn()?, gate, errors))
}

/// This very program, also if another version has been put in its place.
pub(in crate::schedule) fn program() -> io::Result<PathBuf> {
    if cfg!(target_os = "linux") { Ok("/proc/self/exe".into()) } else { env::current_exe() }
}

fn set_fd_flags(fd: RawFd, flags: libc::c_int) -> io::Result<()> {
    // SAFETY: F_SETFD uses only integer arguments and does not dereference memory.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// SIGINT, TERM and HUP restart blocking reads. Poll before *each* fill, even if the helper
/// stopped in the middle of a large offer. The following exec result cannot arrive before go.
struct Offer<'a, F> {
    pipe: &'a mut PipeReader,
    cancelled: F,
}

impl<F: FnMut() -> bool> io::Read for Offer<'_, F> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut fd = libc::pollfd { fd: self.pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let ms = libc::c_int::try_from(super::POLL.as_millis()).unwrap_or(libc::c_int::MAX);
        while !(self.cancelled)() {
            // SAFETY: one writable pollfd referring to our only reader; the pipe stays open.
            match unsafe { libc::poll(&raw mut fd, 1, ms) } {
                0 => {}
                -1 => return Err(io::Error::last_os_error()),
                _ => return self.pipe.read(bytes),
            }
        }
        Err(io::Error::other("cancelled before launch"))
    }
}

pub(super) fn offer(pipe: &mut PipeReader, cancelled: impl FnMut() -> bool) -> io::Result<Option<LeafId>> {
    use serde::Deserialize as _;
    let reader = io::BufReader::new(Offer { pipe, cancelled });
    Option::<LeafId>::deserialize(&mut serde_json::Deserializer::from_reader(reader)).map_err(io::Error::other)
}

pub(super) fn prepare(gate: &mut PipeWriter, authorization: Option<(bool, blake3::Hash)>) -> io::Result<()> {
    let Some((sibling, key)) = authorization else { return gate.write_all(b"S") };
    // The gate is a fresh empty pipe with one writer. This whole frame fits in a single
    // write below POSIX's minimum PIPE_BUF, even if the helper has stopped before reading.
    let mut frame = [0; 1 + blake3::OUT_LEN];
    frame[0] = if sibling { b'P' } else { b'C' };
    frame[1..].copy_from_slice(key.as_bytes());
    gate.write_all(&frame)
}

/// Spend the only permission on the only gate. A helper whose gate closes unopened exits instead.
pub(super) fn release(mut gate: PipeWriter, _go: Go<'_>) -> io::Result<()> {
    gate.write_all(&[GO])
}

fn create(sibling: bool, key: blake3::Hash) -> io::Result<Option<Leaf>> {
    let ticket = env::var("BORG_SCHEDULE_TICKET").ok().and_then(|s| s.parse().ok()).ok_or_else(|| io::Error::other("missing ticket"))?;
    let owner = super::process::identity(std::os::unix::process::parent_id())?;
    Leaf::create(owner, ticket, sibling, key)
}

pub(super) fn await_go(mut permit: File, report: &mut File) -> io::Result<bool> {
    // The owner must have armed recovery before mkdir. Preparation is never permission to exec.
    let mut byte = [0];
    permit.read_exact(&mut byte)?;
    let leaf = match byte[0] {
        b'C' | b'P' => {
            let mut key = [0; blake3::OUT_LEN];
            permit.read_exact(&mut key)?;
            create(byte[0] == b'P', blake3::Hash::from_bytes(key))?
        }
        b'S' => None,
        _ => return Ok(false),
    };
    let offer = serde_json::to_vec(&leaf.as_ref().map(Leaf::id)).map_err(io::Error::other)?;
    if report.write_all(&offer).is_ok() && permit.read_exact(&mut byte).is_ok() && byte[0] == GO {
        return Ok(true);
    }
    if let Some(leaf) = leaf {
        // Removal requires an empty, still-owned leaf. After placement the published row
        // handles recovery; before placement this descriptor is our only proof of ownership.
        let _ = leaf.remove();
    }
    Ok(false)
}

pub(in crate::schedule) fn launch(invocation: &[OsString]) -> i32 {
    let Some((permit, mut report, argv)) = launch_args(invocation) else { return 125 };
    match await_go(permit, &mut report) {
        Ok(true) => {}
        Ok(false) => return 125,
        Err(e) => {
            let _ = writeln!(io::stderr(), "schedule: launch preparation failed: {e}");
            return 125;
        }
    }
    if report.write_all(&[READY]).is_err() {
        return 125;
    }
    // SAFETY: reset the Rust runtime's ignored SIGPIPE to the ordinary Unix child disposition.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let errno = exec(argv).raw_os_error().unwrap_or(libc::EIO);
    let _ = report.write_all(&errno.to_ne_bytes());
    exec_code(errno)
}

fn launch_args(invocation: &[OsString]) -> Option<(File, File, &[OsString])> {
    let [permit, report, sep, argv @ ..] = invocation else { return None };
    let fd = |s: &OsStr| s.to_str()?.parse::<RawFd>().ok().filter(|&n| n > libc::STDERR_FILENO);
    let (permit, report) = (fd(permit)?, fd(report)?);
    if sep != "--" || argv.is_empty() || permit == report || !pipe_end(permit, libc::O_RDONLY) || !pipe_end(report, libc::O_WRONLY) {
        return None;
    }
    set_fd_flags(report, libc::FD_CLOEXEC).ok()?;
    // SAFETY: early private CLI entry; the two distinct inherited descriptors were verified open
    // with the expected pipe directions, and no Rust object owns either of them in this image.
    Some(unsafe { (File::from_raw_fd(permit), File::from_raw_fd(report), argv) })
}

fn pipe_end(fd: RawFd, access: libc::c_int) -> bool {
    // SAFETY: F_GETFL takes only integers. fstat fills an output struct of precisely this size.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        let mut stat: libc::stat = std::mem::zeroed();
        flags >= 0 && flags & libc::O_ACCMODE == access && libc::fstat(fd, &raw mut stat) == 0 && stat.st_mode & libc::S_IFMT == libc::S_IFIFO
    }
}

fn exec(argv: &[OsString]) -> io::Error {
    let Ok(strings) = argv.iter().map(|arg| CString::new(arg.as_bytes())).collect::<Result<Vec<_>, _>>() else {
        return io::Error::from_raw_os_error(libc::EINVAL);
    };
    let Some(program) = strings.first() else { return io::Error::from_raw_os_error(libc::ENOENT) };
    if program.to_bytes().is_empty() {
        return io::Error::from_raw_os_error(libc::ENOENT);
    }
    let ptrs: Vec<_> = strings.iter().map(|s| s.as_ptr()).chain([ptr::null()]).collect();
    if program.to_bytes().contains(&b'/') { exec_at(program, &ptrs) } else { exec_path(argv[0].as_os_str(), &ptrs) }
}

fn exec_path(program: &OsStr, argv: &[*const c_char]) -> io::Error {
    let path = env::var_os("PATH");
    let mut last = libc::ENOENT;
    for mut dir in env::split_paths(path.as_deref().unwrap_or(OsStr::new("/usr/bin:/bin"))) {
        dir.push(program);
        let Ok(file) = CString::new(dir.into_os_string().into_vec()) else { continue };
        let error = exec_at(&file, argv);
        match error.raw_os_error() {
            Some(libc::ENOENT | libc::ENOTDIR) => (),
            Some(libc::EACCES) => last = libc::EACCES,
            _ => return error,
        }
    }
    io::Error::from_raw_os_error(last)
}

fn exec_at(file: &CStr, argv: &[*const c_char]) -> io::Error {
    // SAFETY: both arrays are alive during execv; argv ends in NULL and points to C strings.
    // Unlike execvp, execv never invokes a shell on ENOEXEC; it inherits the actual environment.
    unsafe { libc::execv(file.as_ptr(), argv.as_ptr()) };
    io::Error::last_os_error()
}

fn exec_code(errno: i32) -> i32 {
    if errno == libc::ENOENT { 127 } else { 126 }
}

pub(super) fn outcome(mut errors: PipeReader, status: i32) -> (i32, bool) {
    let mut ready = [0];
    if let Err(error) = errors.read_exact(&mut ready) {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            return (if status >= 128 { status } else { 125 }, false);
        }
        let _ = writeln!(io::stderr(), "schedule: could not read launch result: {error}");
        return (status, false);
    }
    if ready[0] != READY {
        return (status, false);
    }
    let mut errno = [0; size_of::<i32>()];
    match errors.read(&mut errno[..1]) {
        Ok(0) => (status, true), // exec closed the reporter; even real exits 126/127 stay intact.
        Ok(_) if errors.read_exact(&mut errno[1..]).is_ok() => {
            let errno = i32::from_ne_bytes(errno);
            let _ = writeln!(io::stderr(), "schedule: exec: {}", io::Error::from_raw_os_error(errno));
            (exec_code(errno), false)
        }
        _ => (status, false),
    }
}
