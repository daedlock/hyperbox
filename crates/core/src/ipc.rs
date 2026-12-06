//! The path of a Unix socket in a profile folder (the launcher socket, the agents' socket). A
//! socket address holds at most [`SUN_PATH_MAX`] bytes, and a profile folder under a long XDG
//! path can be longer. On Linux a path that does not fit goes through the open folder's
//! `/proc/self/fd` entry, which is short for any folder; elsewhere the path is used as it is
//! (macOS has no `/proc`, and the profile's home folder, `~/.hyperbox`, is short).

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// The most bytes a Unix socket path can hold on Linux (`sun_path`); macOS allows 104.
pub const SUN_PATH_MAX: usize = 108;

/// A socket's path that fits a socket address. Keep it while the path is in use: the `/proc`
/// form names an open file descriptor.
#[derive(Debug)]
pub struct SocketPath {
    _folder: Option<File>,
    pub path: PathBuf,
}

impl SocketPath {
    /// The path of `name` in `dir`, in a form that fits a socket address.
    pub fn new(dir: &Path, name: &str) -> io::Result<Self> {
        let path = dir.join(name);
        if path.as_os_str().len() < SUN_PATH_MAX {
            return Ok(Self {
                _folder: None,
                path,
            });
        }
        Self::through_fd(dir, name)
    }

    #[cfg(target_os = "linux")]
    fn through_fd(dir: &Path, name: &str) -> io::Result<Self> {
        use std::os::fd::AsRawFd;
        let folder = File::open(dir)?;
        let path = PathBuf::from(format!("/proc/self/fd/{}/{name}", folder.as_raw_fd()));
        Ok(Self {
            _folder: Some(folder),
            path,
        })
    }

    #[cfg(not(target_os = "linux"))]
    fn through_fd(dir: &Path, name: &str) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the profile folder's path is too long for a socket ({} bytes at most): {}",
                SUN_PATH_MAX,
                dir.join(name).display()
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_path_is_used_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let socket = SocketPath::new(dir.path(), "a.sock").unwrap();
        assert_eq!(socket.path, dir.path().join("a.sock"));
        assert!(socket._folder.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_long_path_goes_through_the_open_folder_and_binds() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("x".repeat(120));
        std::fs::create_dir(&deep).unwrap();
        let socket = SocketPath::new(&deep, "a.sock").unwrap();
        assert!(
            socket.path.starts_with("/proc/self/fd/"),
            "{}",
            socket.path.display()
        );
        assert!(socket.path.as_os_str().len() < SUN_PATH_MAX);
        let bound = std::os::unix::net::UnixDatagram::bind(&socket.path).unwrap();
        drop(bound);
        assert!(deep.join("a.sock").exists(), "the socket is in the folder");
    }
}
