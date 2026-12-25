//! Antigravity backend over ACP (`agy acp`).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::acp::{self, AcpSpec};
use crate::backend::AiBackend;
use crate::command::Program;
use crate::env::Env;
use crate::error::{AiError, FailKind, classify_text};
use crate::run::{Run, run_short, run_short_with_stderr};
use crate::status::{BackendStatus, ModelOption, SignIn, parse_version};
use crate::task::Task;
use crate::{BoxFuture, Driver};

const ISOLATED_PROFILE: &str = "hyperbox-isolated";
const WORKSPACE_PROFILE: &str = "hyperbox-workspace";
const ISOLATED_AGENT: &str = "hyperbox-text";
const MIN_VERSION: (u64, u64, u64) = (1, 6, 1);
const ISOLATED_AGENT_MD: &str = "---\nname: hyperbox-text\ndescription: Isolated text-only agent for Hyperbox\ntools: []\n---\n";

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Antigravity {
    pub env: Env,
}

impl Driver for Antigravity {
    fn backend(&self) -> AiBackend {
        AiBackend::Antigravity
    }

    fn status(&self) -> BoxFuture<'_, BackendStatus> {
        Box::pin(async move {
            let program = match self.env.program(AiBackend::Antigravity) {
                Ok(program) => program,
                Err(missing) => {
                    return BackendStatus::not_installed(AiBackend::Antigravity, missing);
                }
            };
            let cwd = self
                .env
                .work_dir(AiBackend::Antigravity)
                .unwrap_or_else(|_| std::env::temp_dir());
            let vars = self.env.vars_for(&program);
            // Never write into `~/.gemini` from `status()`; `initialize` alone does not start a
            // session or invoke tools.
            let args = base_args(ISOLATED_PROFILE, false);
            let mut probed =
                acp::status(&self.env, AiBackend::Antigravity, &args, Vec::new()).await;

            // Do not run `agy models` when ACP `initialize` failed (for example, an unsupported
            // flag or broken binary) or when the installed version is unknown / below MIN_VERSION;
            // otherwise Settings would show "Ready" while every run fails.
            if probed.status.install.is_none()
                || probed.status.signed_in == SignIn::No
                || !probed.initialized
            {
                return probed.status;
            }
            if !probed
                .status
                .install
                .as_ref()
                .and_then(|i| i.version.as_deref())
                .is_some_and(is_supported_version)
            {
                return probed.status;
            }

            // `agy acp` `initialize` succeeds even when signed out (auth is only checked on
            // `session/new`). `agy models` checks sign-in without creating an ACP session and
            // reports sign-out errors on stderr. Note: `agy models` only accepts `-h`/`--help`
            // (it rejects `--cli_dir_name` and `--disable-telemetry`). Also check hooks/plugins so
            // Settings never shows "Ready" when every run would be refused.
            let (models_res, hooks_ok) = tokio::join!(
                run_models_probe(&program, &cwd, &vars),
                ensure_no_user_hooks_or_plugins(&program, &cwd, &vars),
            );
            probed.status.signed_in = match models_res {
                Some((Some(0), stdout, _)) => {
                    if !has_model_entries(&stdout) {
                        SignIn::No
                    } else if hooks_ok.is_ok() {
                        SignIn::Yes
                    } else {
                        SignIn::Unknown
                    }
                }
                Some((Some(_), stdout, stderr))
                    if is_signed_out_output(&stdout) || is_signed_out_output(&stderr) =>
                {
                    SignIn::No
                }
                _ => SignIn::Unknown,
            };
            probed.status
        })
    }

    fn has_dynamic_models(&self) -> bool {
        true
    }

    fn models(&self) -> BoxFuture<'_, Vec<ModelOption>> {
        Box::pin(async move {
            let Ok(program) = self.env.program(AiBackend::Antigravity) else {
                return Vec::new();
            };
            let cwd = self
                .env
                .work_dir(AiBackend::Antigravity)
                .unwrap_or_else(|_| std::env::temp_dir());
            let vars = self.env.vars_for(&program);
            if check_min_version(&program, &cwd, &vars).await.is_err() {
                return Vec::new();
            }
            if ensure_no_user_hooks_or_plugins(&program, &cwd, &vars)
                .await
                .is_err()
            {
                return Vec::new();
            }
            if ensure_profile_settings(|name| var_from_slice(&vars, name), false).is_err() {
                return Vec::new();
            }
            let probed = acp::models(
                &self.env,
                AiBackend::Antigravity,
                &base_args(ISOLATED_PROFILE, false),
                Vec::new(),
            )
            .await;
            if let Some(sid) = probed.session_id.as_deref() {
                cleanup_session(&program, &cwd, &vars, sid).await;
            }
            probed.models
        })
    }

    fn run(&self, task: Task) -> Run {
        let env = self.env.clone();
        let run_env = env.clone();
        acp::run(AiBackend::Antigravity, env, task, |task, prepared| {
            Box::pin(async move {
                check_min_version(&prepared.program, &prepared.cwd, &prepared.vars).await?;
                ensure_no_user_hooks_or_plugins(&prepared.program, &prepared.cwd, &prepared.vars)
                    .await?;

                let has_workspace = task.workspace.is_some();
                ensure_profile_settings(
                    |name| var_from_slice(&prepared.vars, name),
                    has_workspace,
                )?;
                let (cwd, keep_dir) = if has_workspace {
                    (prepared.cwd.clone(), None)
                } else {
                    let dir = create_isolated_run_dir(&run_env)?;
                    ensure_isolated_agent(dir.path())?;
                    (dir.path().to_path_buf(), Some(dir))
                };

                let profile = if has_workspace {
                    WORKSPACE_PROFILE
                } else {
                    ISOLATED_PROFILE
                };
                let cleanup_program = prepared.program.clone();
                let cleanup_cwd = cwd.clone();
                let cleanup_vars = prepared.vars.clone();
                Ok(AcpSpec {
                    args: base_args(profile, !has_workspace),
                    vars: prepared.vars.clone(),
                    cwd,
                    keep_dir,
                    cleanup_session: Some(Box::new(move |session_id| {
                        Box::pin(async move {
                            cleanup_session(
                                &cleanup_program,
                                &cleanup_cwd,
                                &cleanup_vars,
                                &session_id,
                            )
                            .await;
                        })
                    })),
                })
            })
        })
    }
}

/// Base arguments for `agy acp`: disable telemetry, skip default customizations, and point `agy`
/// at Hyperbox's managed profile under `~/.gemini/antigravity-cli/<profile>/settings.json`.
///
/// Without `permissions.deny` rules in the profile's `settings.json`, `agy acp` executes
/// `read_file` silently without sending `session/request_permission` and exposes user-configured
/// MCP servers from `~/.gemini/config/mcp_config.json` (and `~/.gemini/antigravity/mcp_config.json`).
/// For runs without a workspace, `--agent hyperbox-text` also removes all built-in tools outside
/// `permissions.deny` (such as `search_web` and subagents) from the tool schema.
fn base_args(profile: &str, isolated_agent: bool) -> Vec<OsString> {
    let mut args = vec![
        "acp".into(),
        "--disable-telemetry".into(),
        "--include-default-customizations=false".into(),
        "--cli_dir_name".into(),
        profile.into(),
    ];
    if isolated_agent {
        args.push("--agent".into());
        args.push(ISOLATED_AGENT.into());
    }
    args
}

fn var_from_slice<'a>(vars: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    vars.iter()
        .rev()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_os_str())
}

fn home_dir<'a>(get_var: &impl Fn(&str) -> Option<&'a OsStr>) -> Option<PathBuf> {
    home_dir_for_os(get_var, cfg!(windows))
}

fn home_dir_for_os<'a>(
    get_var: &impl Fn(&str) -> Option<&'a OsStr>,
    windows: bool,
) -> Option<PathBuf> {
    let var = if windows { "USERPROFILE" } else { "HOME" };
    get_var(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub(crate) fn is_supported_version(version: &str) -> bool {
    parse_semver(version).is_some_and(|v| v >= MIN_VERSION)
}

/// Checks that `agy --version` succeeds and reports at least `MIN_VERSION`. Fails closed on
/// error, timeout, or unparseable output so isolation guarantees are never bypassed on an unknown
/// or outdated version.
async fn check_min_version(
    program: &Program,
    cwd: &Path,
    vars: &[(OsString, OsString)],
) -> Result<(), AiError> {
    let Some((Some(0), stdout)) = run_short(
        AiBackend::Antigravity,
        program,
        &["--version"],
        cwd,
        vars,
        Duration::from_secs(5),
    )
    .await
    else {
        log::warn!("ai: agy: refusing run because `agy --version` did not succeed");
        return Err(AiError::Failed(FailKind::Outdated));
    };
    let Some(version) = parse_version(&stdout) else {
        log::warn!("ai: agy: refusing run because `agy --version` printed no version");
        return Err(AiError::Failed(FailKind::Outdated));
    };
    if !is_supported_version(&version) {
        log::warn!(
            "ai: agy: version {} is older than minimum {}.{}.{}",
            version,
            MIN_VERSION.0,
            MIN_VERSION.1,
            MIN_VERSION.2
        );
        return Err(AiError::Failed(FailKind::Outdated));
    }
    Ok(())
}

fn hooks_json_has_entries(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => map.values().any(hooks_json_has_entries),
        Value::Bool(_) | Value::Number(_) | Value::String(_) => true,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum HooksError {
    InvalidJson,
    Io,
}

fn global_hooks_active(path: &Path) -> Result<bool, HooksError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(HooksError::Io),
    };
    let value: Value = serde_json::from_str(&text).map_err(|_| HooksError::InvalidJson)?;
    Ok(hooks_json_has_entries(&value))
}

/// Refuses the run when user plugins or global hooks are present, because `agy acp` still loads
/// hooks from `~/.gemini/config/plugins/` and `~/.gemini/config/hooks.json` even under
/// `--include-default-customizations=false` and `--app-data-dir`.
async fn ensure_no_user_hooks_or_plugins(
    program: &Program,
    cwd: &Path,
    vars: &[(OsString, OsString)],
) -> Result<(), AiError> {
    let Some(home) = home_dir(&|name| var_from_slice(vars, name)) else {
        log::warn!("ai: agy: refusing run because HOME/USERPROFILE is not set");
        return Err(AiError::Failed(FailKind::ToolError));
    };
    let global_hooks = home.join(".gemini").join("config").join("hooks.json");
    match global_hooks_active(&global_hooks) {
        Ok(false) => {}
        Ok(true) => {
            log::warn!(
                "ai: agy: refusing run because global hooks file has active entries; remove hooks from hooks.json to use Antigravity in Hyperbox"
            );
            return Err(AiError::Failed(FailKind::PluginsEnabled));
        }
        Err(HooksError::InvalidJson) => {
            log::warn!("ai: agy: refusing run because global hooks file could not be parsed");
            return Err(AiError::Failed(FailKind::PluginsEnabled));
        }
        Err(HooksError::Io) => {
            log::warn!("ai: agy: refusing run because global hooks file could not be read");
            return Err(AiError::Failed(FailKind::ToolError));
        }
    }
    let Some((Some(0), stdout)) = run_short(
        AiBackend::Antigravity,
        program,
        &["plugin", "list", "--json"],
        cwd,
        vars,
        Duration::from_secs(5),
    )
    .await
    else {
        log::warn!("ai: agy: refusing run because `agy plugin list --json` did not succeed");
        return Err(AiError::Failed(FailKind::ToolError));
    };
    match has_enabled_plugins(&stdout) {
        Ok(false) => Ok(()),
        Ok(true) => {
            log::warn!(
                "ai: agy: refusing run because enabled Antigravity plugins/hooks are installed; disable them with `agy plugin disable <name>`"
            );
            Err(AiError::Failed(FailKind::PluginsEnabled))
        }
        Err(()) => {
            log::warn!("ai: agy: refusing run because `agy plugin list --json` output was invalid");
            Err(AiError::Failed(FailKind::ToolError))
        }
    }
}

fn has_enabled_plugins(stdout: &str) -> Result<bool, ()> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }
    let Value::Array(items) = serde_json::from_str::<Value>(trimmed).map_err(|_| ())? else {
        return Err(());
    };
    Ok(items
        .iter()
        .any(|item| item.get("enabled").and_then(Value::as_bool).unwrap_or(true)))
}

pub(crate) fn profile_settings_path<'a>(
    get_var: impl Fn(&str) -> Option<&'a OsStr>,
    has_workspace: bool,
) -> Option<PathBuf> {
    let profile = if has_workspace {
        WORKSPACE_PROFILE
    } else {
        ISOLATED_PROFILE
    };
    Some(
        home_dir(&get_var)?
            .join(".gemini")
            .join("antigravity-cli")
            .join(profile)
            .join("settings.json"),
    )
}

pub(crate) fn profile_settings_json(has_workspace: bool) -> String {
    let value = if has_workspace {
        json!({
            "permissions": {
                "deny": ["mcp(*)"]
            }
        })
    } else {
        json!({
            "allowNonWorkspaceAccess": false,
            "permissions": {
                "deny": [
                    "command(*)",
                    "unsandboxed(*)",
                    "read_file(*)",
                    "write_file(*)",
                    "mcp(*)",
                    "read_url(*)",
                    "execute_url(*)",
                    "download_url(*)"
                ]
            }
        })
    };
    serde_json::to_string_pretty(&value).expect("static settings json")
}

/// Atomically writes `content` to `path` (temp file + rename) and verifies by reading back.
fn write_file_atomic_verified(path: &Path, content: &str) -> Result<(), AiError> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(content) {
        return Ok(());
    }
    let Some(parent) = path.parent() else {
        return Err(AiError::Failed(FailKind::ToolError));
    };
    std::fs::create_dir_all(parent).map_err(|_| AiError::Failed(FailKind::ToolError))?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("hyperbox");
    let tmp_path = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

    if std::fs::write(&tmp_path, content).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(AiError::Failed(FailKind::ToolError));
    }
    if std::fs::rename(&tmp_path, path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(AiError::Failed(FailKind::ToolError));
    }
    if std::fs::read_to_string(path).ok().as_deref() != Some(content) {
        return Err(AiError::Failed(FailKind::ToolError));
    }
    Ok(())
}

/// Ensures Hyperbox's Antigravity CLI profile has the exact expected `settings.json` before
/// spawning `agy acp`. Fails closed on any missing `HOME` or I/O error so a run never starts
/// with tools enabled.
fn ensure_profile_settings<'a>(
    get_var: impl Fn(&str) -> Option<&'a OsStr>,
    has_workspace: bool,
) -> Result<(), AiError> {
    let Some(path) = profile_settings_path(get_var, has_workspace) else {
        log::warn!("ai: agy: refusing run because HOME/USERPROFILE is not set");
        return Err(AiError::Failed(FailKind::ToolError));
    };
    let desired = profile_settings_json(has_workspace);
    write_file_atomic_verified(&path, &desired)
}

/// Creates a dedicated empty folder for one no-workspace run under `env.scratch_dir()`, separate
/// from `env.work_dir()` so concurrent `status()` or `models()` calls never delete
/// `.agents/agents/hyperbox-text.md` before `agy` reads it.
fn create_isolated_run_dir(env: &Env) -> Result<tempfile::TempDir, AiError> {
    let root = env.scratch_dir().map_err(|e| {
        log::warn!("ai: agy: no scratch folder: {}", e.kind());
        AiError::Failed(FailKind::CouldNotStart)
    })?;
    tempfile::Builder::new()
        .prefix("agy-run-")
        .tempdir_in(root)
        .map_err(|e| {
            log::warn!("ai: agy: no run folder: {}", e.kind());
            AiError::Failed(FailKind::CouldNotStart)
        })
}

/// Writes `<cwd>/.agents/agents/hyperbox-text.md` with `tools: []` so `--agent hyperbox-text`
/// strips all built-in tools (including `search_web` and subagents) from no-workspace runs.
fn ensure_isolated_agent(cwd: &Path) -> Result<(), AiError> {
    let path = cwd
        .join(".agents")
        .join("agents")
        .join(format!("{ISOLATED_AGENT}.md"));
    write_file_atomic_verified(&path, ISOLATED_AGENT_MD)
}

fn is_safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Deletes saved session data left behind by `agy acp` (both the conversation DB via
/// `agy conversations clean --yes <id>` and the transcript folder under `brain/<id>`).
async fn cleanup_session(
    program: &Program,
    cwd: &Path,
    vars: &[(OsString, OsString)],
    session_id: &str,
) {
    if !is_safe_session_id(session_id) {
        return;
    }
    let _ = run_short(
        AiBackend::Antigravity,
        program,
        &["conversations", "clean", "--yes", session_id],
        cwd,
        vars,
        Duration::from_secs(5),
    )
    .await;
    if let Some(home) = home_dir(&|name| var_from_slice(vars, name)) {
        remove_session_artifacts(&home, session_id);
    }
}

fn remove_session_artifacts(home: &Path, session_id: &str) {
    if !is_safe_session_id(session_id) {
        return;
    }
    let base = home.join(".gemini").join("antigravity-cli");
    let brain = base.join("brain").join(session_id);
    match std::fs::remove_dir_all(&brain) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::debug!("ai: agy: could not remove brain dir: {}", e.kind()),
    }
    for ext in ["db", "db-wal", "db-shm", "pb"] {
        let conv = base
            .join("conversations")
            .join(format!("{session_id}.{ext}"));
        match std::fs::remove_file(&conv) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::debug!("ai: agy: could not remove conversation file: {}", e.kind()),
        }
    }
}

async fn run_models_probe(
    program: &Program,
    cwd: &Path,
    vars: &[(OsString, OsString)],
) -> Option<(Option<i32>, String, String)> {
    run_short_with_stderr(
        AiBackend::Antigravity,
        program,
        &["models"],
        cwd,
        vars,
        Duration::from_secs(8),
    )
    .await
}

/// Returns true when `agy models` stdout contains at least one model row (`<id>\t<name>` or
/// single-token model slug), ignoring progress lines such as `Fetching available models...`.
fn has_model_entries(output: &str) -> bool {
    output.lines().any(|raw| {
        let line = raw.trim();
        if line.is_empty() {
            return false;
        }
        if line.contains('\t') {
            return !line.starts_with('\t');
        }
        !line.contains(char::is_whitespace) && line.contains('-')
    })
}

fn is_signed_out_output(output: &str) -> bool {
    if matches!(classify_text(output), Some(AiError::NotSignedIn)) {
        return true;
    }
    let lower = output.to_ascii_lowercase();
    lower.contains("please sign in") || lower.contains("not signed in")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_args_match_expected_acp_flags() {
        assert_eq!(
            base_args(ISOLATED_PROFILE, true),
            vec![
                OsString::from("acp"),
                OsString::from("--disable-telemetry"),
                OsString::from("--include-default-customizations=false"),
                OsString::from("--cli_dir_name"),
                OsString::from("hyperbox-isolated"),
                OsString::from("--agent"),
                OsString::from("hyperbox-text"),
            ]
        );
        assert_eq!(
            base_args(WORKSPACE_PROFILE, false),
            vec![
                OsString::from("acp"),
                OsString::from("--disable-telemetry"),
                OsString::from("--include-default-customizations=false"),
                OsString::from("--cli_dir_name"),
                OsString::from("hyperbox-workspace"),
            ]
        );
    }

    #[test]
    fn profile_settings_block_all_permission_rules_without_workspace_and_mcp_with_workspace() {
        let isolated: Value = serde_json::from_str(&profile_settings_json(false)).unwrap();
        assert_eq!(isolated["allowNonWorkspaceAccess"], json!(false));
        let deny = isolated["permissions"]["deny"].as_array().unwrap();
        for rule in [
            "command(*)",
            "unsandboxed(*)",
            "read_file(*)",
            "write_file(*)",
            "mcp(*)",
            "read_url(*)",
            "execute_url(*)",
            "download_url(*)",
        ] {
            assert!(deny.contains(&json!(rule)), "missing {rule} in {isolated}");
        }

        let workspace: Value = serde_json::from_str(&profile_settings_json(true)).unwrap();
        assert!(workspace.get("allowNonWorkspaceAccess").is_none());
        assert_eq!(workspace["permissions"]["deny"], json!(["mcp(*)"]));
    }

    #[test]
    fn version_and_plugin_parsing_enforce_minimums_and_fail_closed() {
        assert!(!is_supported_version("1.6.0"));
        assert!(is_supported_version("1.6.1"));
        assert!(is_supported_version("1.6.3"));
        assert!(is_supported_version("2.0.0-beta.1"));
        assert!(!is_supported_version("1.5.13"));
        assert!(!is_supported_version("0.9.0"));

        assert_eq!(has_enabled_plugins("[]"), Ok(false));
        assert_eq!(has_enabled_plugins(""), Ok(false));
        assert_eq!(
            has_enabled_plugins(r#"[{"name":"p","enabled":false}]"#),
            Ok(false)
        );
        assert_eq!(
            has_enabled_plugins(r#"[{"name":"p","enabled":true,"hooks":["h"]}]"#),
            Ok(true)
        );
        assert_eq!(has_enabled_plugins(r#"[{"name":"p"}]"#), Ok(true));
        assert_eq!(has_enabled_plugins("not json"), Err(()));
    }

    #[test]
    fn home_dir_uses_userprofile_on_windows_and_home_on_unix() {
        let unix_home = OsStr::new("/home/unix");
        let win_home = OsStr::new(r"C:\Users\win");
        let both = |name: &str| match name {
            "HOME" => Some(unix_home),
            "USERPROFILE" => Some(win_home),
            _ => None,
        };
        let only_home = |name: &str| (name == "HOME").then_some(unix_home);
        let only_profile = |name: &str| (name == "USERPROFILE").then_some(win_home);
        let empty_profile = |name: &str| (name == "USERPROFILE").then_some(OsStr::new(""));
        let empty_home = |name: &str| (name == "HOME").then_some(OsStr::new(""));

        assert_eq!(home_dir_for_os(&both, true), Some(PathBuf::from(win_home)));
        assert_eq!(home_dir_for_os(&only_home, true), None);
        assert_eq!(home_dir_for_os(&empty_profile, true), None);

        assert_eq!(
            home_dir_for_os(&both, false),
            Some(PathBuf::from(unix_home))
        );
        assert_eq!(home_dir_for_os(&only_profile, false), None);
        assert_eq!(home_dir_for_os(&empty_home, false), None);

        let expected = if cfg!(windows) { win_home } else { unix_home };
        assert_eq!(home_dir(&both), Some(PathBuf::from(expected)));
    }

    #[test]
    fn hooks_json_allows_empty_objects_and_blocks_active_or_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hooks.json");

        // Missing file -> inactive.
        assert_eq!(global_hooks_active(&path), Ok(false));

        for empty in ["{}", r#"{"hooks":{}}"#, r#"{"hooks":{"PreToolUse":[]}}"#] {
            std::fs::write(&path, empty).unwrap();
            assert_eq!(global_hooks_active(&path), Ok(false), "{empty}");
        }

        for active in [
            r#"{"rtk-rewrite":{"PreToolUse":[{"matcher":"run_command"}]}}"#,
            r#"{"enabled":true}"#,
        ] {
            std::fs::write(&path, active).unwrap();
            assert_eq!(global_hooks_active(&path), Ok(true), "{active}");
        }

        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(global_hooks_active(&path), Err(HooksError::InvalidJson));
    }

    #[test]
    fn remove_session_artifacts_deletes_only_safe_session_ids() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join(".gemini/antigravity-cli");
        let target_brain = base.join("brain/ses_123/.system_generated/logs");
        let keep_brain = base.join("brain/keep");
        let convs = base.join("conversations");
        std::fs::create_dir_all(&target_brain).unwrap();
        std::fs::create_dir_all(&keep_brain).unwrap();
        std::fs::create_dir_all(&convs).unwrap();
        std::fs::write(target_brain.join("transcript.jsonl"), "{}").unwrap();
        std::fs::write(keep_brain.join("keep.txt"), "ok").unwrap();
        std::fs::write(convs.join("ses_123.db"), "db").unwrap();
        std::fs::write(convs.join("ses_123.db-wal"), "wal").unwrap();
        std::fs::write(convs.join("keep.db"), "ok").unwrap();

        for bad in ["../keep", "a/b", "", "."] {
            assert!(!is_safe_session_id(bad), "expected unsafe: {bad}");
            remove_session_artifacts(dir.path(), bad);
        }
        assert!(keep_brain.exists());
        assert!(convs.join("keep.db").exists());

        remove_session_artifacts(dir.path(), "ses_123");
        assert!(!base.join("brain/ses_123").exists());
        assert!(!convs.join("ses_123.db").exists());
        assert!(!convs.join("ses_123.db-wal").exists());
        assert!(keep_brain.exists());
        assert!(convs.join("keep.db").exists());
    }

    #[test]
    fn model_and_auth_output_parsing_handles_real_agy_shapes() {
        assert!(has_model_entries(
            "Fetching available models...\ngemini-4-neon-high\tGemini Neon (High)\n"
        ));
        assert!(!has_model_entries("Fetching available models...\n"));
        assert!(!has_model_entries(""));
        assert!(is_signed_out_output(
            "Error: Please sign in to view available models. Run `agy` interactively to authenticate."
        ));
        assert!(!is_signed_out_output("Error: temporary network timeout"));
    }

    #[test]
    fn ensure_profile_settings_writes_atomically_and_fails_without_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().as_os_str();
        ensure_profile_settings(|name| (name == "HOME").then_some(home), false).unwrap();
        let path = dir
            .path()
            .join(".gemini/antigravity-cli/hyperbox-isolated/settings.json");
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["allowNonWorkspaceAccess"], json!(false));

        let err = ensure_profile_settings(|_| None, false).unwrap_err();
        assert_eq!(err, AiError::Failed(FailKind::ToolError));
    }
}
