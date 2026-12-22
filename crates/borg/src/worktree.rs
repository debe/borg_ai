//! Read a physical work tree and its shared Git directory without invoking Git, consulting remotes
//! or registering a clone. Scheduling and hand-offs use the same linked-worktree identity.

use std::fs::File;
use std::io::{self, Read as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

/// Guard: allow a whole OS path plus Git's prefix and line ending, not an arbitrary payload.
const POINTER_BYTES_LIMIT: u64 = 8 * 1024;

fn read_pointer(path: &Path) -> io::Result<Vec<u8>> {
    // Preserve Git's symlink resolution while checking the opened object before reading it.
    let file = File::options().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a regular Git pointer"));
    }
    let too_large = || io::Error::new(io::ErrorKind::FileTooLarge, "Git pointer exceeds byte limit");
    if meta.len() > POINTER_BYTES_LIMIT {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    let mut bounded = file.take(POINTER_BYTES_LIMIT + 1);
    bounded.read_to_end(&mut bytes)?;
    if bounded.limit() == 0 {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Git stores native path bytes, not necessarily UTF-8. Only the line ending is not part of the path.
fn pointer(base: &Path, bytes: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    let line = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let path = line.strip_suffix(b"\r").unwrap_or(line);
    (!path.is_empty()).then(|| base.join(std::ffi::OsStr::from_bytes(path)))
}

fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    let meta = dot.metadata().ok()?;
    if meta.is_dir() {
        return Some(dot);
    }
    if !meta.is_file() {
        return None;
    }
    let text = read_pointer(&dot).ok()?;
    pointer(root, text.strip_prefix(b"gitdir: ")?)
}

/// The work tree `cwd` is in and its common git directory (where the config is). An invalid
/// `.git` pointer stops discovery: never attribute a nested repository to a surrounding one.
pub(crate) fn git_dirs(cwd: &Path) -> Option<(PathBuf, PathBuf)> {
    let root = cwd.ancestors().find(|d| d.join(".git").symlink_metadata().is_ok())?;
    let dir = git_dir(root)?;
    let commondir = dir.join("commondir");
    let common = match read_pointer(&commondir) {
        Ok(bytes) => pointer(&dir, &bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => dir,
        Err(_) => return None,
    };
    Some((root.to_path_buf(), std::fs::canonicalize(&common).unwrap_or(common)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::ffi::OsStrExt as _;

    #[test]
    fn pointer_limits_preserve_opaque_linked_worktree_identity() {
        let sandbox = std::env::temp_dir().join(format!("borg-worktree-pointers-{}", std::process::id()));
        fs::create_dir(&sandbox).unwrap();
        let sandbox = sandbox.canonicalize().unwrap();
        fs::create_dir(sandbox.join(".git")).unwrap();
        let root = sandbox.join("tree");
        // macOS refuses a file name that is not UTF-8.
        let (repo_end, common_end): (&[u8], &[u8]) = if cfg!(target_os = "linux") { (b"\xff", b"\xfe") } else { (b"r", b"c") };
        let git = sandbox.join(std::ffi::OsStr::from_bytes(&[b"repo-", repo_end].concat()));
        let common = sandbox.join(std::ffi::OsStr::from_bytes(&[b"common-", common_end].concat()));
        for dir in [&root, &git, &common] {
            fs::create_dir(dir).unwrap();
        }
        let gitfile = sandbox.join("gitfile");
        let commonfile = git.join("commondir");
        std::os::unix::fs::symlink(&gitfile, root.join(".git")).unwrap();
        let valid_git = [b"gitdir: ../repo-", repo_end, b"\r\n"].concat();
        let valid_common = [b"../common-", common_end, b"\n"].concat();
        fs::write(&gitfile, &valid_git).unwrap();
        fs::write(&commonfile, &valid_common).unwrap();
        let expected = Some((root.clone(), common));
        assert_eq!(git_dirs(&root), expected);

        for (marker, valid) in [(&gitfile, valid_git.as_slice()), (&commonfile, valid_common.as_slice())] {
            let file = File::options().write(true).open(marker).unwrap();
            file.set_len(POINTER_BYTES_LIMIT + 1).unwrap();
            assert_eq!(read_pointer(marker).unwrap_err().kind(), io::ErrorKind::FileTooLarge);
            assert_eq!(git_dirs(&root), None, "no fallback to the surrounding Git directory");
            fs::write(marker, valid).unwrap();
            assert_eq!(git_dirs(&root), expected);
        }
        fs::remove_dir_all(sandbox).unwrap();
    }
}
