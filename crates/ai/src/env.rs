//! Where the backends are and what their processes get: the search path, the environment and the
//! empty working folder.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::backend::AiBackend;

/// Variables that a Claude Code or Codex session exports to the programs it starts. A backend
/// started with them acts as a part of that session (its id, its socket, its effort), so a
/// Hyperbox started from such a session removes them.
const HOST_SESSION_VARIABLES: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
    "CLAUDE_AGENT_SDK_VERSION",
    "CODEX_THREAD_ID",
    "CODEX_SANDBOX",
    "CODEX_SANDBOX_NETWORK_DISABLED",
];

/// How Hyperbox finds and starts the backends. Make one with [`Env::new`] in the app; tests use
/// [`Env::with_search_path`] so that only fake backends can ever be found.
#[derive(Debug, Clone)]
pub struct Env {
    search_path: Vec<PathBuf>,
    work_root: PathBuf,
    vars: Vec<(OsString, OsString)>,
}

impl Env {
    /// The process's environment and the usual install folders.
    ///
    /// `work_root` is a folder that Hyperbox owns (the profile's cache, `…/ai`). Each backend runs
    /// in its own empty folder in it, never in a folder of the person's.
    pub fn new(work_root: impl Into<PathBuf>) -> Env {
        let vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let path = std::env::var_os("PATH");
        Env {
            search_path: default_search_path(path.as_deref(), home.as_deref()),
            work_root: work_root.into(),
            vars,
        }
        .scrubbed()
    }

    /// Only these folders are searched, and the processes see only `HOME`, `LANG` and
    /// `TMPDIR` of this process. For tests.
    pub fn with_search_path(work_root: impl Into<PathBuf>, search_path: Vec<PathBuf>) -> Env {
        let vars = ["HOME", "LANG", "TMPDIR"]
            .into_iter()
            .filter_map(|name| std::env::var_os(name).map(|value| (OsString::from(name), value)))
            .collect();
        Env {
            search_path,
            work_root: work_root.into(),
            vars,
        }
    }

    /// Sets one variable for the backend processes (tests use it to talk to fake backends).
    pub fn set_var(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Env {
        let name = name.into();
        self.vars.retain(|(n, _)| *n != name);
        self.vars.push((name, value.into()));
        self
    }

    fn scrubbed(mut self) -> Env {
        self.vars
            .retain(|(name, _)| !HOST_SESSION_VARIABLES.iter().any(|v| name == *v));
        self
    }

    pub fn search_path(&self) -> &[PathBuf] {
        &self.search_path
    }

    /// The backend's executable, or `None` when it is not installed.
    pub fn find(&self, backend: AiBackend) -> Option<PathBuf> {
        find_program(backend.program(), &self.search_path)
    }

    /// The environment of a backend process: this environment, with a `PATH` that starts with the
    /// tool's own folder (an npm install is a script that needs `node` from there).
    pub(crate) fn vars_for(&self, program: &Path) -> Vec<(OsString, OsString)> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(dir) = program.parent() {
            dirs.push(dir.to_path_buf());
        }
        for dir in &self.search_path {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        let mut vars: Vec<(OsString, OsString)> = self
            .vars
            .iter()
            .filter(|(name, _)| name != "PATH")
            .cloned()
            .collect();
        if let Ok(path) = std::env::join_paths(dirs) {
            vars.push((OsString::from("PATH"), path));
        }
        vars
    }

    /// The backend's working folder: `<work_root>/<tool>`, empty. One fixed folder, not a new one
    /// for each run: Claude Code keeps a project entry for every folder it runs in.
    pub(crate) fn work_dir(&self, backend: AiBackend) -> std::io::Result<PathBuf> {
        let dir = self.work_root.join(backend.id());
        std::fs::create_dir_all(&dir)?;
        restrict(&self.work_root)?;
        // The tools run with no file tools, so nothing should be here; a left-over is removed so
        // that no run ever sees another run's file.
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(dir)
    }

    /// A folder for files that Hyperbox passes to a backend (Codex's schema file), outside the
    /// tool's working folder.
    pub(crate) fn scratch_dir(&self) -> std::io::Result<PathBuf> {
        let dir = self.work_root.join("files");
        std::fs::create_dir_all(&dir)?;
        restrict(&self.work_root)?;
        Ok(dir)
    }
}

fn restrict(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// `PATH`, then the folders where the backends' installers put them. An app started from a
/// desktop launcher or a macOS app bundle gets a short `PATH` (`/usr/bin:/bin` on macOS), so
/// the installers' folders are searched too.
pub(crate) fn default_search_path(
    path: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = path
        .map(|p| {
            std::env::split_paths(p)
                .filter(|d| d.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    let mut extra: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        for rel in [
            ".local/bin",
            ".claude/local",
            ".npm-global/bin",
            ".npm/bin",
            ".local/share/pnpm",
            "Library/pnpm",
            ".bun/bin",
            ".volta/bin",
            ".yarn/bin",
            ".cargo/bin",
            ".local/share/mise/shims",
            ".asdf/shims",
            ".nix-profile/bin",
        ] {
            extra.push(home.join(rel));
        }
        extra.extend(nvm_bins(&home.join(".nvm/versions/node")));
    }
    for abs in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/home/linuxbrew/.linuxbrew/bin",
        "/run/current-system/sw/bin",
        "/usr/bin",
        "/bin",
    ] {
        extra.push(PathBuf::from(abs));
    }
    for dir in extra {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// nvm's node versions, newest first by name.
fn nvm_bins(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut versions: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    versions.sort_by_key(|p| std::cmp::Reverse(version_key(p)));
    versions.into_iter().map(|p| p.join("bin")).collect()
}

fn version_key(path: &Path) -> Vec<u64> {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

pub(crate) fn find_program(program: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    dirs.iter().map(|dir| dir.join(program)).find(|candidate| {
        std::fs::metadata(candidate)
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn search_path_adds_install_folders_after_path() {
        let dirs = default_search_path(
            Some(std::ffi::OsStr::new("/usr/bin:/bin:relative")),
            Some(Path::new("/home/someone")),
        );
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("/bin"));
        assert!(dirs.contains(&PathBuf::from("/home/someone/.local/bin")));
        assert!(dirs.contains(&PathBuf::from("/home/someone/.claude/local")));
        assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
        assert!(!dirs.iter().any(|d| d == Path::new("relative")));
        assert_eq!(
            dirs.iter().filter(|d| *d == Path::new("/usr/bin")).count(),
            1
        );
    }

    #[test]
    fn finds_only_executable_files() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("claude");
        std::fs::write(&plain, "x").unwrap();
        assert_eq!(find_program("claude", &[dir.path().to_path_buf()]), None);
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            find_program("claude", &[dir.path().to_path_buf()]),
            Some(plain)
        );
        std::fs::create_dir(dir.path().join("codex")).unwrap();
        assert_eq!(find_program("codex", &[dir.path().to_path_buf()]), None);
    }

    #[test]
    fn nvm_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        for v in ["v18.20.1", "v22.3.0", "v9.0.0"] {
            std::fs::create_dir_all(dir.path().join(v).join("bin")).unwrap();
        }
        let bins = nvm_bins(dir.path());
        assert!(bins[0].ends_with("v22.3.0/bin"));
        assert!(bins[2].ends_with("v9.0.0/bin"));
    }

    #[test]
    fn host_session_variables_are_removed() {
        let env = Env {
            search_path: vec![PathBuf::from("/usr/bin")],
            work_root: PathBuf::from("/nowhere"),
            vars: vec![
                ("CLAUDECODE".into(), "1".into()),
                ("HOME".into(), "/home/someone".into()),
                ("PATH".into(), "/old".into()),
            ],
        }
        .scrubbed();
        let vars = env.vars_for(Path::new("/opt/tool/bin/claude"));
        assert!(!vars.iter().any(|(n, _)| n == "CLAUDECODE"));
        let path = vars.iter().find(|(n, _)| n == "PATH").unwrap();
        assert_eq!(path.1, OsString::from("/opt/tool/bin:/usr/bin"));
    }

    #[test]
    fn work_dir_is_emptied() {
        let root = tempfile::tempdir().unwrap();
        let env = Env::with_search_path(root.path(), Vec::new());
        let dir = env.work_dir(AiBackend::ClaudeCode).unwrap();
        std::fs::write(dir.join("left-over"), "x").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        let again = env.work_dir(AiBackend::ClaudeCode).unwrap();
        assert_eq!(dir, again);
        assert_eq!(std::fs::read_dir(&again).unwrap().count(), 0);
    }
}
