//! Antigravity backend over ACP (`agy acp`).

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::acp::{self, AcpSpec};
use crate::backend::AiBackend;
use crate::env::Env;
use crate::error::{AiError, FailKind, classify_text};
use crate::run::{Run, run_short};
use crate::status::{BackendStatus, ModelOption, SignIn, parse_version};
use crate::task::Task;
use crate::{BoxFuture, Driver};

const ISOLATED_PROFILE: &str = "hyperbox-isolated";
const WORKSPACE_PROFILE: &str = "hyperbox-workspace";
const ISOLATED_AGENT: &str = "hyperbox-text";
const MIN_VERSION: (u64, u64, u64) = (1, 6, 0);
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
            let Some(program) = self.env.find(AiBackend::Antigravity) else {
                return BackendStatus::not_installed(AiBackend::Antigravity);
            };
            let cwd = self
                .env
                .work_dir(AiBackend::Antigravity)
                .unwrap_or_else(|_| std::env::temp_dir());
            let vars = self.env.vars_for(&program);
            // Never write into `~/.gemini` from `status()`; `initialize` alone does not start a
            // session or invoke tools.
            let args = base_args(ISOLATED_PROFILE, false);

            let (cli_version, probe) = tokio::join!(
                run_short(
                    AiBackend::Antigravity,
                    &program,
                    &["--version"],
                    &cwd,
                    &vars,
                    Duration::from_secs(5),
                ),
                acp::probe(AiBackend::Antigravity, &program, &args, &cwd, &vars, false),
            );
            let version_from_cli = cli_version
                .and_then(|(code, out)| (code == Some(0)).then_some(out))
                .as_deref()
                .and_then(parse_version);

            let version = match probe {
                Ok(probe) => version_from_cli.or(probe.version),
                Err(AiError::NotSignedIn) => {
                    return BackendStatus::installed(
                        AiBackend::Antigravity,
                        program,
                        version_from_cli,
                        SignIn::No,
                    );
                }
                Err(_) => {
                    // Do not run `agy models` when ACP `initialize` failed (for example, an
                    // unsupported flag or broken binary); otherwise Settings would show "Ready"
                    // while every run fails.
                    return BackendStatus::installed(
                        AiBackend::Antigravity,
                        program,
                        version_from_cli,
                        SignIn::Unknown,
                    );
                }
            };

            if version.as_deref().is_some_and(|v| !is_supported_version(v)) {
                return BackendStatus::installed(
                    AiBackend::Antigravity,
                    program,
                    version,
                    SignIn::Unknown,
                );
            }

            // `agy acp` `initialize` succeeds even when signed out (auth is only checked on
            // `session/new`). `agy models` checks sign-in without creating an ACP session and
            // reports sign-out errors on stderr. Note: `agy models` only accepts `-h`/`--help`
            // (it rejects `--cli_dir_name` and `--disable-telemetry`).
            let signed_in = match run_models_probe(&program, &cwd, &vars).await {
                Some((Some(0), stdout, _)) => {
                    if has_model_entries(&stdout) {
                        SignIn::Yes
                    } else {
                        SignIn::No
                    }
                }
                Some((Some(_), stdout, stderr))
                    if is_signed_out_output(&stdout) || is_signed_out_output(&stderr) =>
                {
                    SignIn::No
                }
                _ => SignIn::Unknown,
            };
            BackendStatus::installed(AiBackend::Antigravity, program, version, signed_in)
        })
    }

    fn has_dynamic_models(&self) -> bool {
        true
    }

    fn models(&self) -> BoxFuture<'_, Vec<ModelOption>> {
        Box::pin(async move {
            let Some(program) = self.env.find(AiBackend::Antigravity) else {
                return Vec::new();
            };
            let cwd = self
                .env
                .work_dir(AiBackend::Antigravity)
                .unwrap_or_else(|_| std::env::temp_dir());
            let vars = self.env.vars_for(&program);
            if check_min_version(&program, &cwd, &vars).is_err() {
                return Vec::new();
            }
            if ensure_profile_settings(|name| var_from_slice(&vars, name), false).is_err() {
                return Vec::new();
            }
            acp::models(
                &self.env,
                AiBackend::Antigravity,
                &base_args(ISOLATED_PROFILE, false),
                Vec::new(),
            )
            .await
        })
    }

    fn run(&self, task: Task) -> Run {
        let env = self.env.clone();
        acp::run(AiBackend::Antigravity, env, task, |task, prepared| {
            check_min_version(&prepared.program, &prepared.cwd, &prepared.vars)?;
            ensure_no_user_hooks_or_plugins(&prepared.program, &prepared.cwd, &prepared.vars)?;

            let has_workspace = task.workspace.is_some();
            ensure_profile_settings(|name| var_from_slice(&prepared.vars, name), has_workspace)?;
            if !has_workspace {
                ensure_isolated_agent(&prepared.cwd)?;
            }

            let profile = if has_workspace {
                WORKSPACE_PROFILE
            } else {
                ISOLATED_PROFILE
            };
            Ok(AcpSpec {
                args: base_args(profile, !has_workspace),
                vars: prepared.vars.clone(),
                cwd: prepared.cwd.clone(),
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
    get_var("HOME")
        .or_else(|| get_var("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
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

fn check_min_version(
    program: &Path,
    cwd: &Path,
    vars: &[(OsString, OsString)],
) -> Result<(), AiError> {
    let Some((Some(0), stdout, _)) =
        run_sync_command(program, &["--version"], cwd, vars, Duration::from_secs(5))
    else {
        return Ok(());
    };
    if let Some(version) = parse_version(&stdout)
        && !is_supported_version(&version)
    {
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

/// Refuses the run when user plugins or global hooks are present, because `agy acp` still loads
/// hooks from `~/.gemini/config/plugins/` and `~/.gemini/config/hooks.json` even under
/// `--include-default-customizations=false` and `--app-data-dir`.
fn ensure_no_user_hooks_or_plugins(
    program: &Path,
    cwd: &Path,
    vars: &[(OsString, OsString)],
) -> Result<(), AiError> {
    if let Some(home) = home_dir(&|name| var_from_slice(vars, name)) {
        let global_hooks = home.join(".gemini").join("config").join("hooks.json");
        if global_hooks.exists() {
            log::warn!(
                "ai: agy: refusing run because global hooks file exists; disable hooks to use Antigravity in Hyperbox"
            );
            return Err(AiError::Failed(FailKind::ToolError));
        }
    }
    let Some((Some(0), stdout, _)) = run_sync_command(
        program,
        &["plugin", "list", "--json"],
        cwd,
        vars,
        Duration::from_secs(5),
    ) else {
        log::warn!("ai: agy: refusing run because `agy plugin list --json` did not succeed");
        return Err(AiError::Failed(FailKind::ToolError));
    };
    match has_enabled_plugins(&stdout) {
        Ok(false) => Ok(()),
        Ok(true) => {
            log::warn!(
                "ai: agy: refusing run because enabled Antigravity plugins/hooks are installed; disable them with `agy plugin disable <name>`"
            );
            Err(AiError::Failed(FailKind::ToolError))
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

/// Writes `<cwd>/.agents/agents/hyperbox-text.md` with `tools: []` so `--agent hyperbox-text`
/// strips all built-in tools (including `search_web` and subagents) from no-workspace runs.
fn ensure_isolated_agent(cwd: &Path) -> Result<(), AiError> {
    let path = cwd
        .join(".agents")
        .join("agents")
        .join(format!("{ISOLATED_AGENT}.md"));
    write_file_atomic_verified(&path, ISOLATED_AGENT_MD)
}

fn run_sync_command(
    program: &Path,
    args: &[&str],
    cwd: &Path,
    vars: &[(OsString, OsString)],
    limit: Duration,
) -> Option<(Option<i32>, String, String)> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(vars.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut stdout = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut stdout);
    }
    let mut stderr = String::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = err.read_to_string(&mut stderr);
    }
    Some((status.code(), stdout, stderr))
}

async fn run_models_probe(
    program: &Path,
    cwd: &Path,
    vars: &[(OsString, OsString)],
) -> Option<(Option<i32>, String, String)> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.arg("models")
        .current_dir(cwd)
        .env_clear()
        .envs(vars.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(8), cmd.output())
        .await
        .ok()?
        .ok()?;
    Some((
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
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
        assert!(is_supported_version("1.6.0"));
        assert!(is_supported_version("1.6.1"));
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
