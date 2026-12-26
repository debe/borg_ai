//! Project Linux cgroup membership into mountinfo's visible hierarchy before reading limits.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use super::{KernelLimits, invalid};

/// A subtree mount can locate an existing leaf without exposing all its ancestor limits.
#[derive(Debug)]
pub(super) struct Location {
    pub(super) paths: (PathBuf, PathBuf),
    complete: bool,
}

pub(super) fn current(pid: u32) -> io::Result<Option<Location>> {
    // The kernel projects even another process's membership into the reader's namespace. Use
    // the reader's mount points too: no path from the operator is resolved in the job's root.
    let groups = if pid == 0 { fs::read("/proc/self/cgroup") } else { fs::read(format!("/proc/{pid}/cgroup")) }?;
    let mounts = fs::read("/proc/self/mountinfo")?;
    resolve(&groups, &mounts)
}

fn resolve(groups: &[u8], mounts: &[u8]) -> io::Result<Option<Location>> {
    let Some(mut location) = locate(groups, mounts)? else { return Ok(None) };
    let (mount, member) = &location.paths;
    let root = fs::metadata(mount)?;
    let core = fs::metadata(member.join("cgroup.controllers"))?;
    if !core.is_file() || core.dev() != root.dev() {
        return Err(invalid("resolved cgroup is not on the cgroup2 mount"));
    }
    // A namespace can project a subtree as / in *both* proc files. Kernfs allocates inode 1
    // to the hierarchy root, never to a descendant. cgroup.type exists only on non-root groups.
    location.complete &= root.ino() == 1 && !mount.join("cgroup.type").try_exists()?;
    Ok(Some(location))
}

fn locate(groups: &[u8], mounts: &[u8]) -> io::Result<Option<Location>> {
    let member = membership(groups)?;
    let mut depth = usize::MAX;
    let mut best = None;
    for (root, point) in lines(mounts).filter_map(mount_fields) {
        let member = member.ok_or_else(|| invalid("cgroup2 mount without unified membership"))?;
        let root = mount_path(root)?;
        let Ok(relative) = member.strip_prefix(&root) else { continue };
        let count = root.components().count();
        // A bind mount deeper in the same hierarchy hides more ancestor limits.
        if count < depth {
            let mount = mount_path(point)?.into_owned();
            let leaf = mount.join(relative);
            best = Some(Location { paths: (mount, leaf), complete: root.as_ref() == Path::new("/") });
            depth = count;
        }
    }
    if member.is_some() && best.is_none() {
        return Err(invalid("no visible cgroup2 mount contains the inherited cgroup"));
    }
    Ok(best)
}

fn lines(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.split(|&byte| byte == b'\n').filter(|line| !line.is_empty())
}

fn membership(groups: &[u8]) -> io::Result<Option<&Path>> {
    let mut unified = None;
    for line in lines(groups) {
        let Some(path) = unified_path(line)? else { continue };
        if unified.is_some() {
            return Err(invalid("ambiguous cgroup2 membership"));
        }
        // /proc/self/cgroup prints path bytes verbatim, unlike mountinfo.
        unified = Some(absolute(path)?);
    }
    Ok(unified)
}

fn unified_path(line: &[u8]) -> io::Result<Option<&[u8]>> {
    let mut fields = line.splitn(3, |&byte| byte == b':');
    let hierarchy = fields.next().unwrap_or_default();
    if hierarchy.is_empty() || !hierarchy.iter().all(u8::is_ascii_digit) {
        return Err(invalid("invalid cgroup hierarchy ID"));
    }
    let controllers = fields.next().ok_or_else(|| invalid("invalid cgroup membership record"))?;
    let path = fields.next().ok_or_else(|| invalid("missing cgroup membership path"))?;
    match hierarchy {
        b"0" if controllers.is_empty() => Ok(Some(path)),
        b"0" => Err(invalid("ambiguous cgroup2 membership")),
        // Those v1 controllers do not expose v2 limit files. Host totals would not be a bound.
        _ if controllers.split(|&byte| byte == b',').any(|controller| matches!(controller, b"cpu" | b"memory")) => {
            Err(io::Error::new(ErrorKind::Unsupported, "scheduler cannot determine inherited cgroup v1 CPU or memory limits"))
        }
        _ => Ok(None),
    }
}

fn mount_fields(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut fields = line.split(|&byte| byte == b' ');
    // mountinfo(5): ID, parent, major:minor, root, mount point, options, ... - fstype ...
    let root = fields.nth(3)?;
    let point = fields.next()?;
    fields.by_ref().find(|&field| field == b"-")?;
    (fields.next()? == b"cgroup2").then_some((root, point))
}

fn absolute(bytes: &[u8]) -> io::Result<&Path> {
    if bytes.first() != Some(&b'/') || bytes.contains(&0) || bytes.split(|&byte| byte == b'/').any(|part| matches!(part, b"." | b"..")) {
        return Err(invalid("cgroup path is not a resolved absolute path"));
    }
    Ok(Path::new(OsStr::from_bytes(bytes)))
}

fn mount_path(bytes: &[u8]) -> io::Result<Cow<'_, Path>> {
    let Some(backslash) = bytes.iter().position(|&b| b == b'\\') else { return absolute(bytes).map(Cow::Borrowed) };
    let mut decoded = bytes[..backslash].to_vec();
    let mut tail = &bytes[backslash + 1..];
    loop {
        // Protocol: show_mountinfo/cgroup_show_path escape just space, tab, LF and backslash.
        let value = match tail.get(..3) {
            Some(b"040") => b' ',
            Some(b"011") => b'\t',
            Some(b"012") => b'\n',
            Some(b"134") => b'\\',
            _ => return Err(invalid("invalid escape in cgroup mountinfo path")),
        };
        decoded.push(value);
        tail = &tail[3..];
        let Some(next) = tail.iter().position(|&b| b == b'\\') else { break };
        decoded.extend_from_slice(&tail[..next]);
        tail = &tail[next + 1..];
    }
    decoded.extend_from_slice(tail);
    Ok(Cow::Owned(absolute(&decoded)?.to_owned()))
}

fn physical_memory(meminfo: &str) -> io::Result<u64> {
    memory_field(meminfo, "MemTotal:")?.ok_or_else(|| invalid("unknown physical memory total"))
}

pub(super) fn effective(cpu: u32, location: Option<&Location>, meminfo: &str) -> io::Result<KernelLimits> {
    let mut caps = KernelLimits { cpu, memory: physical_memory(meminfo)?, available: memory_field(meminfo, "MemAvailable:")? };
    if let Some(location) = location {
        Reader::default().constrain(location, &mut caps, true)?;
    }
    Ok(caps)
}

/// Only potentially comparable CPU runs need a continuing check of the effective totals.
/// Reuse the original hierarchy and scratch space: no mount discovery, meminfo, online list
/// or transient usage on idle ticks. This evidence can invalidate learning, never grant a lane.
pub(in crate::schedule) struct Comparison {
    location: Location,
    memory: u64,
    reader: Reader,
}

impl Comparison {
    pub(in crate::schedule) fn begin() -> io::Result<Self> {
        let location = current(0)?.ok_or_else(|| invalid("missing cpuset hierarchy"))?;
        let memory = physical_memory(&fs::read_to_string("/proc/meminfo")?)?;
        Ok(Self { location, memory, reader: Reader::default() })
    }

    /// A private leaf can have a tighter quota than its supervisor. Read that level through
    /// the owner's pinned descriptor, never by resolving the leaf's name a second time.
    pub(in crate::schedule) fn total(&mut self, leaf: impl FnMut(&'static str, &mut String) -> io::Result<()>) -> io::Result<crate::schedule::Demand> {
        let allowed = super::affinity(0)?;
        let policy = crate::evolution::load().map_err(io::Error::other)?;
        let mut caps = KernelLimits { cpu: allowed.len(), memory: self.memory, available: None };
        self.reader.constrain(&self.location, &mut caps, false)?;
        constrain_leaf(&mut caps, false, &mut self.reader.buf, leaf)?;
        Ok(caps.apply(allowed, &policy)?.capacity.total())
    }
}

pub(super) fn constrain_leaf(
    caps: &mut KernelLimits,
    headroom: bool,
    buffer: &mut String,
    mut leaf: impl FnMut(&'static str, &mut String) -> io::Result<()>,
) -> io::Result<()> {
    constrain_level(caps, headroom, buffer, |name, buf| match leaf(name, buf) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    })
}

#[derive(Default)]
struct Reader {
    path: PathBuf,
    buf: String,
}

impl Reader {
    fn constrain(&mut self, location: &Location, caps: &mut KernelLimits, headroom: bool) -> io::Result<()> {
        if !location.complete {
            return Err(invalid("cgroup2 subtree mount hides inherited CPU or memory limits"));
        }
        let (mount, member) = &location.paths;
        for dir in member.ancestors().take_while(|dir| dir.starts_with(mount)) {
            self.path.clear();
            self.path.push(dir);
            constrain_level(caps, headroom, &mut self.buf, |name, buf| read_setting(&mut self.path, name, buf))?;
        }
        Ok(())
    }
}

fn read_setting(dir: &mut PathBuf, name: &str, buf: &mut String) -> io::Result<bool> {
    dir.push(name);
    let file = File::open(dir.as_path());
    dir.pop();
    match file {
        Ok(mut file) => {
            buf.clear();
            file.read_to_string(buf)?;
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false), // controller not enabled at this level
        Err(error) => Err(error),
    }
}

fn unsigned(text: Option<&str>, message: &'static str) -> io::Result<u64> {
    let text = text.ok_or_else(|| invalid(message))?;
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid(message));
    }
    text.parse().map_err(|_| invalid(message))
}

fn memory_field(text: &str, key: &str) -> io::Result<Option<u64>> {
    let Some(value) = text.lines().find_map(|line| line.strip_prefix(key)) else { return Ok(None) };
    let mut fields = value.split_ascii_whitespace();
    let kib = unsigned(fields.next(), "invalid /proc/meminfo value")?;
    if fields.next() != Some("kB") || fields.next().is_some() {
        return Err(invalid("invalid /proc/meminfo unit"));
    }
    // Derived: /proc/meminfo calls KiB "kB".
    kib.checked_mul(1024).map(Some).ok_or_else(|| invalid("memory total exceeds the scheduler's byte range"))
}

fn cpu_width(text: &str) -> io::Result<u32> {
    let mut fields = text.split_ascii_whitespace();
    let quota = fields.next();
    let period = unsigned(fields.next(), "invalid cgroup cpu.max period")?;
    if period == 0 || fields.next().is_some() {
        return Err(invalid("invalid cgroup cpu.max record"));
    }
    if quota == Some("max") {
        return Ok(u32::MAX);
    }
    let quota = unsigned(quota, "invalid cgroup cpu.max quota")?;
    if quota == 0 {
        return Err(invalid("cgroup cpu.max quota is zero"));
    }
    // Baseline: floor fractional lanes, but allow one lane even if it runs below one core's speed.
    Ok(u32::try_from((quota / period).max(1)).unwrap_or(u32::MAX))
}

fn constrain_level(
    caps: &mut KernelLimits,
    headroom: bool,
    buf: &mut String,
    mut read: impl FnMut(&'static str, &mut String) -> io::Result<bool>,
) -> io::Result<()> {
    if read("cpu.max", buf)? {
        caps.cpu = caps.cpu.min(cpu_width(buf)?);
    }
    constrain_memory(caps, headroom, buf, read)
}

fn constrain_memory(
    caps: &mut KernelLimits,
    headroom: bool,
    buf: &mut String,
    mut read: impl FnMut(&'static str, &mut String) -> io::Result<bool>,
) -> io::Result<()> {
    if !read("memory.max", buf)? || buf.trim_ascii() == "max" {
        return Ok(());
    }
    let max = unsigned(Some(buf.trim_ascii()), "invalid cgroup memory.max")?;
    caps.memory = caps.memory.min(max);
    if headroom && read("memory.current", buf)? {
        let charged = unsigned(Some(buf.trim_ascii()), "invalid cgroup memory.current")?;
        let cache = if read("memory.stat", buf)? { file_cache(buf)? } else { 0 };
        let used = charged.saturating_sub(cache);
        let free = max.saturating_sub(used);
        caps.available = Some(caps.available.map_or(free, |known| known.min(free)));
    }
    Ok(())
}

/// Cached files count toward the limit, but the kernel drops them when a program needs the memory, as
/// `MemAvailable` assumes for the whole machine. Counted as used, what finished jobs read would keep
/// the next job waiting for ever: nothing shrinks the cache while nothing runs.
fn file_cache(stat: &str) -> io::Result<u64> {
    let mut bytes = 0_u64;
    for line in stat.lines() {
        let Some((key, value)) = line.split_once(' ') else { continue };
        if matches!(key, "inactive_file" | "active_file") {
            bytes = bytes.saturating_add(unsigned(Some(value), "invalid cgroup memory.stat")?);
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::num::{NonZeroU32, NonZeroU64};

    use super::*;
    use crate::evolution::Policy;
    use crate::schedule::platform::{MIB, parse_ids};

    #[test]
    fn projects_membership_from_escaped_mount_root_and_point() {
        let groups = b"5:name=systemd:/\n0::/org/team build\\data/worker:2\n";
        let mounts = br"32 17 0:27 /org/team\040build\134data/worker:2 /bind ro - cgroup2 cgroup rw
33 17 0:27 /org/team\040build\134data /sys/fs/cgroup\011private\012view ro,nosuid shared:8 - cgroup2 cgroup rw
34 17 0:28 / /legacy rw - cgroup cgroup rw,name=systemd
";
        let mount = PathBuf::from("/sys/fs/cgroup\tprivate\nview");
        let member = mount.join("worker:2");
        let location = locate(groups, mounts).unwrap().unwrap();
        assert_eq!(location.paths, (mount, member));
        assert!(!location.complete);
    }

    #[test]
    fn a_matching_subtree_mount_is_not_authority_to_spend_host_capacity() {
        let fixture = Fixture::new();
        let hierarchy = fixture.hierarchy();
        fixture.write("mount/session/cpu.max", "100000 100000\n");
        fixture.write("mount/session/memory.max", (128 * MIB).to_string());
        fixture.write("mount/session/worker/cpu.max", "max 100000\n");
        fixture.write("mount/session/worker/memory.max", "max\n");
        let (mount, worker) = hierarchy.paths;
        let mut mounts = format!("32 17 0:27 /session/worker {} ro - cgroup2 cgroup rw\n", worker.display());
        let locate_worker = |mounts: &str| locate(b"0::/session/worker\n", mounts.as_bytes()).unwrap().unwrap();
        let read = |location: &Location| effective(8, Some(location), "MemTotal: 8192000 kB\n");
        let partial = locate_worker(&mounts);
        assert_eq!(partial.paths.1, worker);
        assert!(read(&partial).is_err());
        mounts.push_str(&format!("33 17 0:27 / {} ro - cgroup2 cgroup rw\n", mount.display()));
        let caps = read(&locate_worker(&mounts)).unwrap();
        assert_eq!((caps.cpu, caps.memory), (1, 128 * MIB));
    }

    #[test]
    fn a_namespace_projected_slash_is_not_the_authority_for_host_totals() {
        let fixture = Fixture::new();
        let (_, worker) = fixture.hierarchy().paths;
        fixture.write("mount/session/cpu.max", "100000 100000\n");
        fixture.write("mount/session/memory.max", (128 * MIB).to_string());
        fixture.write("mount/session/worker/cgroup.controllers", "cpu memory\n");
        fixture.write("mount/session/worker/cgroup.type", "domain\n");
        let mounts = format!("32 17 0:27 / {} ro - cgroup2 cgroup rw\n", worker.display());
        let projected = resolve(b"0::/\n", mounts.as_bytes()).unwrap().unwrap();
        assert_eq!(projected.paths.1, worker);
        let denied = effective(8, Some(&projected), "MemTotal: 8192000 kB\n").err().unwrap();
        assert!(denied.to_string().contains("hides inherited"));
    }

    #[test]
    fn hidden_or_invalid_hierarchy_does_not_fall_back_to_host_limits() {
        let mount = b"32 17 0:27 /team /sys/fs/cgroup ro - cgroup2 cgroup rw\n";
        for groups in [b"0::/teams/work\n".as_slice(), b"0::/team/../other\n", b"0::/team/a\n0::/team/b\n", b"2:cpu,cpuacct:/work\n", b""] {
            assert!(locate(groups, mount).is_err(), "{groups:?}");
        }
        assert!(locate(b"0::/worker\n", b"32 17 0:27 / /sys/invalid\\777 ro - cgroup2 cgroup rw\n").is_err());
        assert!(locate(b"0::/worker\n", b"").is_err());
    }

    #[test]
    fn preserves_non_utf8_mount_names_and_raw_membership_backslashes() {
        let groups = b"0::/team\xff/worker\\040\n";
        let mounts = b"32 17 0:27 /team\xff /sys/mount\xff ro - cgroup2 cgroup rw\n";
        let (mount, member) = locate(groups, mounts).unwrap().unwrap().paths;
        assert_eq!(mount.as_os_str().as_bytes(), b"/sys/mount\xff");
        assert_eq!(member.as_os_str().as_bytes(), b"/sys/mount\xff/worker\\040");
    }

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            loop {
                let root = std::env::temp_dir().join(format!("borg-schedule-platform-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
                match fs::create_dir(&root) {
                    Ok(()) => return Self(root),
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                    Err(error) => panic!("create cgroup fixture: {error}"),
                }
            }
        }

        fn write(&self, relative: &str, value: impl AsRef<[u8]>) {
            fs::write(self.0.join(relative), value).unwrap();
        }

        fn hierarchy(&self) -> Location {
            let mount = self.0.join("mount");
            let member = mount.join("session/worker");
            fs::create_dir_all(&member).unwrap();
            Location { paths: (mount, member), complete: true }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ancestor_quotas_headroom_and_current_usage_follow_shrinking_limits() {
        let fixture = Fixture::new();
        let location = fixture.hierarchy();
        fixture.write("memory.max", "0\n"); // Outside the mount and must never be read.
        fixture.write("mount/cpu.max", "299999 100000\n");
        fixture.write("mount/session/cpu.max", "max 100000\n");
        fixture.write("mount/session/worker/cpu.max", "800000 100000\n");
        fixture.write("mount/session/memory.max", format!("{}\n", 4000 * MIB));
        fixture.write("mount/session/memory.current", format!("{}\n", 2300 * MIB));
        fixture.write("mount/session/worker/memory.max", "max\n");
        let allowed = parse_ids("2,4,8,15").unwrap();
        let read =
            |policy| effective(allowed.len(), Some(&location), "MemTotal: 9216000 kB\nMemAvailable: 8192000 kB\n").unwrap().apply(allowed, &policy).unwrap();
        let auto = read(Policy::default());
        assert_eq!(auto.allowed, allowed);
        assert_eq!((auto.capacity.cpu, auto.capacity.memory_mib, auto.capacity.available_mib), (1, 3200, Some(900)));
        fixture.write("mount/session/memory.stat", format!("anon 7\nfile {0}\ninactive_file {1}\nactive_file {2}\n", 1700 * MIB, 900 * MIB, 600 * MIB));
        assert_eq!(read(Policy::default()).capacity.available_mib, Some(2400), "cached files are free to the next job");
        fs::remove_file(fixture.0.join("mount/session/memory.stat")).unwrap();
        let explicit = Policy { max_cpu: NonZeroU32::new(4), max_memory_mib: NonZeroU64::new(1100), ..Policy::default() };
        let caps = read(explicit).capacity;
        assert_eq!((caps.cpu, caps.memory_mib, caps.available_mib), (2, 1100, Some(1100)));

        fixture.write("mount/session/cpu.max", "90000 100000\n");
        fixture.write("mount/session/memory.max", format!("{}\n", 900 * MIB));
        let caps = read(explicit).capacity;
        assert_eq!((caps.cpu, caps.memory_mib, caps.available_mib), (1, 900, Some(0)));
    }

    #[test]
    fn undelegated_hierarchy_uses_available_host_evidence_without_inventing_free_space() {
        let fixture = Fixture::new();
        let location = fixture.hierarchy();
        let mountinfo = b"32 17 0:27 /slice /sys/fs/cgroup ro - cgroup2 cgroup ro\n";
        let projected = locate(b"0::/slice/session/worker\n", mountinfo).unwrap().unwrap();
        assert_eq!(projected.paths.1, Path::new("/sys/fs/cgroup/session/worker"));
        let allowed = parse_ids("13").unwrap();
        let read = |meminfo| effective(1, Some(&location), meminfo).unwrap().apply(allowed, &Policy::default()).unwrap().capacity;
        let caps = read("MemTotal: 1024000 kB\nMemAvailable: 307200 kB\n");
        assert_eq!((caps.cpu, caps.memory_mib, caps.available_mib), (1, 800, Some(100)));
        assert_eq!(read("MemTotal: 1024000 kB\n").available_mib, None);
        assert_eq!(read("MemTotal: 1024000 kB\nMemAvailable: 0 kB\n").available_mib, Some(0));
        assert!(locate(b"6:name=systemd:/\n", b"32 17 0:28 / /legacy rw - cgroup cgroup rw,name=systemd\n").unwrap().is_none());
    }

    #[test]
    fn known_but_invalid_caps_fail_closed() {
        let fixture = Fixture::new();
        let location = fixture.hierarchy();
        let read = || effective(2, Some(&location), "MemTotal: 1024000 kB\n");
        fixture.write("mount/session/cpu.max", "max 0\n");
        assert!(read().is_err());
        fixture.write("mount/session/cpu.max", "max 100000\n");
        fixture.write("mount/session/memory.max", "18446744073709551616\n");
        assert!(read().is_err());
        fixture.write("mount/session/memory.max", "0\n");
        assert!(read().unwrap().apply(parse_ids("2,4").unwrap(), &Policy::default()).is_err());
        assert!(effective(2, None, "MemAvailable: 307200 kB\n").is_err());
    }
}
