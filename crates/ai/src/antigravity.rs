//! Antigravity backend over ACP (`agy acp`).

use std::ffi::OsString;

use crate::acp::{self, AcpSpec};
use crate::backend::AiBackend;
use crate::env::Env;
use crate::run::Run;
use crate::status::{BackendStatus, ModelOption};
use crate::task::Task;
use crate::{BoxFuture, Driver};

pub(crate) struct Antigravity {
    pub env: Env,
}

impl Driver for Antigravity {
    fn backend(&self) -> AiBackend {
        AiBackend::Antigravity
    }

    fn status(&self) -> BoxFuture<'_, BackendStatus> {
        Box::pin(async move {
            acp::status(&self.env, AiBackend::Antigravity, &base_args(), Vec::new()).await
        })
    }

    fn has_dynamic_models(&self) -> bool {
        true
    }

    fn models(&self) -> BoxFuture<'_, Vec<ModelOption>> {
        Box::pin(async move {
            acp::models(&self.env, AiBackend::Antigravity, &base_args(), Vec::new()).await
        })
    }

    fn run(&self, task: Task) -> Run {
        let env = self.env.clone();
        acp::run(AiBackend::Antigravity, env, task, |_task, prepared| {
            Ok(AcpSpec {
                args: base_args(),
                vars: prepared.vars.clone(),
                cwd: prepared.cwd.clone(),
            })
        })
    }
}

/// Base arguments for `agy acp`: disable telemetry, skip default customizations, and keep
/// Hyperbox's CLI settings/logs in its own `hyperbox` subdirectory under `app_data_dir`.
///
/// `agy acp` has no flag to suppress user-level MCP servers configured globally in
/// `~/.gemini/antigravity/mcp_config.json`; Hyperbox still passes an empty `mcpServers` list in
/// `session/new` and rejects every ACP permission request when a task has no workspace.
fn base_args() -> Vec<OsString> {
    vec![
        "acp".into(),
        "--disable-telemetry".into(),
        "--include-default-customizations=false".into(),
        "--cli_dir_name".into(),
        "hyperbox".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_args_match_expected_acp_flags() {
        assert_eq!(
            base_args(),
            vec![
                OsString::from("acp"),
                OsString::from("--disable-telemetry"),
                OsString::from("--include-default-customizations=false"),
                OsString::from("--cli_dir_name"),
                OsString::from("hyperbox"),
            ]
        );
    }
}
