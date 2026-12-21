//! Antigravity backend over ACP (`agy acp`).

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::json;

use crate::acp::{self, AcpSpec};
use crate::backend::AiBackend;
use crate::env::Env;
use crate::error::{AiError, classify_text};
use crate::run::Run;
use crate::status::{BackendStatus, ModelOption, SignIn};
use crate::task::Task;
use crate::{BoxFuture, Driver};

const ISOLATED_PROFILE: &str = "hyperbox-isolated";
const WORKSPACE_PROFILE: &str = "hyperbox-workspace";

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
            ensure_profile_settings(|name| var_from_slice(&vars, name), false);
            let args = base_args(ISOLATED_PROFILE);
            let mut status =
                acp::status(&self.env, AiBackend::Antigravity, &args, Vec::new()).await;
            if status.install.is_none() || status.signed_in == SignIn::No {
                return status;
            }
            // `agy acp` `initialize` succeeds even when signed out (auth is only checked on
            // `session/new`). `agy models` checks sign-in without creating an ACP session and
            // reports sign-out errors on stderr.
            match run_models_probe(&program, &cwd, &vars).await {
                Some((Some(0), stdout, _)) => {
                    status.signed_in = if has_model_entries(&stdout) {
                        SignIn::Yes
                    } else {
                        SignIn::No
                    };
                }
                Some((Some(_), stdout, stderr))
                    if is_signed_out_output(&stdout) || is_signed_out_output(&stderr) =>
                {
                    status.signed_in = SignIn::No;
                }
                _ => {}
            }
            status
        })
    }

    fn has_dynamic_models(&self) -> bool {
        true
    }

    fn models(&self) -> BoxFuture<'_, Vec<ModelOption>> {
        Box::pin(async move {
            if let Some(program) = self.env.find(AiBackend::Antigravity) {
                let vars = self.env.vars_for(&program);
                ensure_profile_settings(|name| var_from_slice(&vars, name), false);
            }
            acp::models(
                &self.env,
                AiBackend::Antigravity,
                &base_args(ISOLATED_PROFILE),
                Vec::new(),
            )
            .await
        })
    }

    fn run(&self, task: Task) -> Run {
        let env = self.env.clone();
        acp::run(AiBackend::Antigravity, env, task, |task, prepared| {
            let has_workspace = task.workspace.is_some();
            ensure_profile_settings(|name| var_from_slice(&prepared.vars, name), has_workspace);
            let profile = if has_workspace {
                WORKSPACE_PROFILE
            } else {
                ISOLATED_PROFILE
            };
            Ok(AcpSpec {
                args: base_args(profile),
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
/// MCP servers from `~/.gemini/antigravity/mcp_config.json`.
fn base_args(profile: &str) -> Vec<OsString> {
    vec![
        "acp".into(),
        "--disable-telemetry".into(),
        "--include-default-customizations=false".into(),
        "--cli_dir_name".into(),
        profile.into(),
    ]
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
                    "read_file(*)",
                    "write_file(*)",
                    "edit_file(*)",
                    "search_web(*)",
                    "mcp(*)"
                ]
            }
        })
    };
    serde_json::to_string_pretty(&value).expect("static settings json")
}

/// Ensures Hyperbox's Antigravity CLI profile has the expected `settings.json` before spawning
/// `agy acp`.
fn ensure_profile_settings<'a>(get_var: impl Fn(&str) -> Option<&'a OsStr>, has_workspace: bool) {
    let Some(path) = profile_settings_path(get_var, has_workspace) else {
        return;
    };
    let desired = profile_settings_json(has_workspace);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(desired.as_str()) {
        return;
    }
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let _ = std::fs::write(&path, desired);
}

async fn run_models_probe(
    program: &std::path::Path,
    cwd: &std::path::Path,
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
            base_args(ISOLATED_PROFILE),
            vec![
                OsString::from("acp"),
                OsString::from("--disable-telemetry"),
                OsString::from("--include-default-customizations=false"),
                OsString::from("--cli_dir_name"),
                OsString::from("hyperbox-isolated"),
            ]
        );
    }

    #[test]
    fn profile_settings_block_all_tools_without_workspace_and_mcp_with_workspace() {
        let isolated: serde_json::Value =
            serde_json::from_str(&profile_settings_json(false)).unwrap();
        assert_eq!(isolated["allowNonWorkspaceAccess"], json!(false));
        let deny = isolated["permissions"]["deny"].as_array().unwrap();
        for rule in [
            "command(*)",
            "read_file(*)",
            "write_file(*)",
            "edit_file(*)",
            "search_web(*)",
            "mcp(*)",
        ] {
            assert!(deny.contains(&json!(rule)), "missing {rule} in {isolated}");
        }

        let workspace: serde_json::Value =
            serde_json::from_str(&profile_settings_json(true)).unwrap();
        assert!(workspace.get("allowNonWorkspaceAccess").is_none());
        assert_eq!(workspace["permissions"]["deny"], json!(["mcp(*)"]));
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
    fn ensure_profile_settings_writes_under_home_antigravity_cli_dir() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().as_os_str();
        ensure_profile_settings(|name| (name == "HOME").then_some(home), false);
        let path = dir
            .path()
            .join(".gemini/antigravity-cli/hyperbox-isolated/settings.json");
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["allowNonWorkspaceAccess"], json!(false));
    }
}
