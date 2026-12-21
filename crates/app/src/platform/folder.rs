//! A folder's contents for a draft's zip, walked through open handles so that no link leads out
//! of the folder, even one made while the walk runs: Unix opens each entry relative to its open
//! folder with `O_NOFOLLOW`; Windows opens each entry as itself (not what a reparse point names),
//! leaves the reparse points out, and holds every folder on the path open without delete
//! sharing, so none of them can be renamed or replaced under the walk. An entry's type is always
//! the open handle's. Special files are left out. Only the folders on the current path are open
//! (a subfolder opens when the walk reaches it), so a wide folder cannot use up the handles.

use std::fs::File;
use std::io::Result;
use std::path::Path;

/// One part of a folder, in name order: each folder before its files, its files before its
/// subfolders. Paths start with the folder's own name and use `/`.
pub enum Part {
    Folder(String),
    File(File, String),
}

/// How deep the walk goes: one open handle per level.
const MAX_DEPTH: usize = 64;

/// Walks `dir` (the folder the person chose, which may itself be a link) under the name `name`.
/// `visit` returns `false` to stop the walk, which then returns `false`; a folder nested deeper
/// than [`MAX_DEPTH`] stops it too.
pub fn walk(dir: &Path, name: &str, visit: &mut dyn FnMut(Part) -> Result<bool>) -> Result<bool> {
    imp::walk(dir, name, visit)
}

#[cfg(unix)]
mod imp {
    use super::{MAX_DEPTH, Part};
    use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, fstat, openat};
    use std::fs::File;
    use std::io::Result;
    use std::os::fd::OwnedFd;
    use std::path::Path;

    pub fn walk(
        dir: &Path,
        name: &str,
        visit: &mut dyn FnMut(Part) -> Result<bool>,
    ) -> Result<bool> {
        let root = openat(
            CWD,
            dir,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        walk_fd(&root, name, 0, visit)
    }

    fn walk_fd(
        dir: &OwnedFd,
        prefix: &str,
        depth: usize,
        visit: &mut dyn FnMut(Part) -> Result<bool>,
    ) -> Result<bool> {
        if depth > MAX_DEPTH || !visit(Part::Folder(format!("{prefix}/")))? {
            return Ok(false);
        }
        let mut names = Vec::new();
        for entry in Dir::read_from(dir)? {
            let name = entry?.file_name().to_owned();
            if name.as_bytes() != b"." && name.as_bytes() != b".." {
                names.push(name);
            }
        }
        names.sort();
        let mut folders = Vec::new();
        // NONBLOCK: opening a pipe for reading would wait for a writer.
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        for name in names {
            let path = format!("{prefix}/{}", name.to_string_lossy());
            let fd = match openat(dir, name.as_c_str(), flags, Mode::empty()) {
                Ok(fd) => fd,
                // A link, or a socket.
                Err(rustix::io::Errno::LOOP | rustix::io::Errno::NXIO) => continue,
                Err(e) => return Err(e.into()),
            };
            let kind = FileType::from_raw_mode(fstat(&fd)?.st_mode as _);
            if kind == FileType::Directory {
                folders.push((name, path));
            } else if kind == FileType::RegularFile && !visit(Part::File(File::from(fd), path))? {
                return Ok(false);
            }
        }
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        for (name, path) in folders {
            let fd = match openat(dir, name.as_c_str(), flags, Mode::empty()) {
                Ok(fd) => fd,
                // It became a link or a file, or went, since the listing.
                Err(
                    rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR | rustix::io::Errno::NOENT,
                ) => continue,
                Err(e) => return Err(e.into()),
            };
            if !walk_fd(&fd, &path, depth + 1, visit)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(windows)]
mod imp {
    use super::{MAX_DEPTH, Part};
    use std::fs::{File, OpenOptions};
    use std::io::Result;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::Path;

    // Win32 values (winnt.h, winbase.h).
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    /// The entry itself, never what a reparse point names; a folder opens too (backup
    /// semantics). No delete sharing: nothing can rename or replace it while it is open.
    fn open(path: &Path, follow: bool) -> Result<File> {
        let flags = FILE_FLAG_BACKUP_SEMANTICS
            | if follow {
                0
            } else {
                FILE_FLAG_OPEN_REPARSE_POINT
            };
        OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(flags)
            .open(path)
    }

    pub fn walk(
        dir: &Path,
        name: &str,
        visit: &mut dyn FnMut(Part) -> Result<bool>,
    ) -> Result<bool> {
        let root = open(dir, true)?;
        if !root.metadata()?.is_dir() {
            return Err(std::io::Error::other("Not a folder."));
        }
        walk_held(&root, dir, name, 0, visit)
    }

    /// `path` opened as itself, if it is still a folder and not a reparse point.
    fn open_folder(path: &Path) -> Result<Option<File>> {
        let file = match open(path, false) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let meta = file.metadata()?;
        let plain = meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0;
        Ok((plain && meta.is_dir()).then_some(file))
    }

    /// `_held` is `dir`, open, so that `dir` names it until the walk is done.
    fn walk_held(
        _held: &File,
        dir: &Path,
        prefix: &str,
        depth: usize,
        visit: &mut dyn FnMut(Part) -> Result<bool>,
    ) -> Result<bool> {
        if depth > MAX_DEPTH || !visit(Part::Folder(format!("{prefix}/")))? {
            return Ok(false);
        }
        let mut names = std::fs::read_dir(dir)?
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<Result<Vec<_>>>()?;
        names.sort();
        let mut folders = Vec::new();
        for name in names {
            let full = dir.join(&name);
            let path = format!("{prefix}/{}", name.to_string_lossy());
            let file = open(&full, false)?;
            let meta = file.metadata()?;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            if meta.is_dir() {
                folders.push((full, path));
            } else if meta.is_file() && !visit(Part::File(file, path))? {
                return Ok(false);
            }
        }
        for (full, path) in folders {
            let Some(held) = open_folder(&full)? else {
                continue;
            };
            if !walk_held(&held, &full, &path, depth + 1, visit)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
