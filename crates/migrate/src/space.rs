//! Free disk space, for the check before a run.

use std::io;
use std::path::Path;

/// The bytes that this user can write on the disk that holds `path`.
pub fn free_space(path: &Path) -> io::Result<u64> {
    let stat = rustix::fs::statvfs(path).map_err(io::Error::from)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_temp_disk() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::free_space(dir.path()).unwrap() > 0);
        assert!(super::free_space(&dir.path().join("missing")).is_err());
    }
}
