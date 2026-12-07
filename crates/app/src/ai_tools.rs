//! `AiTools`, the QML singleton of Settings › AI › AI in Hyperbox (docs/adr/0024): the AI tools
//! on this computer (Claude Code, Codex), whether each one is installed and signed in, and the
//! models each one offers. A look starts the tools (`--version`, the sign-in check), so it runs on
//! a worker thread, and only when Settings asks: when the page opens and when the switch turns on,
//! never at app start. The choices (on, the tool, the model) are QtCore Settings in `Main.qml`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// A look runs.
        #[qproperty(bool, looking, READ, NOTIFY)]
        /// A look has ended at least once: the tools' `state` is known.
        #[qproperty(bool, looked, READ, NOTIFY)]
        /// `[{ id, name, state, version, models: [{ id, name }], install, signIn }]` in the order
        /// Settings shows: `state` is `""` before the first look, then `ready`, `signedOut`,
        /// `unknown` (installed; the sign-in check gave no clear answer) or `missing`; a model's
        /// `id` is `""` for the tool's own default; `install` is the tool's install page and
        /// `signIn` the command that signs in to it.
        #[qproperty(QString, tools_json, READ, NOTIFY, cxx_name = "toolsJson")]
        /// For tests and captures: the only folders searched, separated by `:`, so that only
        /// fake tools are found. Empty: `PATH` and the installers' folders.
        #[qproperty(QString, search_path, READ, WRITE, NOTIFY, cxx_name = "searchPath")]
        type AiTools = super::AiToolsRust;

        /// Looks for the tools again; the answer comes in `toolsJson`.
        #[qinvokable]
        fn refresh(self: Pin<&mut AiTools>);
    }
    impl cxx_qt::Initialize for AiTools {}
    impl cxx_qt::Threading for AiTools {}
}

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_ai::{Env, SignIn, Tool, ToolStatus};
use serde_json::{Value, json};

#[derive(Default)]
pub struct AiToolsRust {
    looking: bool,
    looked: bool,
    tools_json: QString,
    search_path: QString,
    /// The newest look: an older answer that comes late is dropped.
    generation: u64,
}

/// The tool's install page (each vendor's own documentation).
fn install_page(tool: Tool) -> &'static str {
    match tool {
        Tool::ClaudeCode => "https://code.claude.com/docs/en/setup",
        Tool::Codex => "https://developers.openai.com/codex/cli",
        _ => "",
    }
}

/// The command that signs in to the tool, in a terminal.
fn sign_in_command(tool: Tool) -> &'static str {
    match tool {
        Tool::ClaudeCode => "claude auth login",
        Tool::Codex => "codex login",
        _ => "",
    }
}

/// What Settings shows for a tool: `""` before a look.
fn state(status: Option<&ToolStatus>) -> &'static str {
    match status {
        None => "",
        Some(s) if s.install.is_none() => "missing",
        Some(s) => match s.signed_in {
            SignIn::Yes => "ready",
            SignIn::No => "signedOut",
            SignIn::Unknown => "unknown",
        },
    }
}

/// Every tool, in the order Settings shows, with its status when a look found one.
fn tools_value(statuses: &[ToolStatus]) -> Value {
    Value::Array(
        Tool::ALL
            .into_iter()
            .map(|tool| {
                let status = statuses.iter().find(|s| s.tool == tool);
                let version = status
                    .and_then(|s| s.install.as_ref())
                    .and_then(|i| i.version.clone())
                    .unwrap_or_default();
                let models: Vec<Value> = tool
                    .models()
                    .iter()
                    .map(|m| json!({ "id": m.id.unwrap_or(""), "name": m.name }))
                    .collect();
                json!({
                    "id": tool.id(),
                    "name": tool.name(),
                    "state": state(status),
                    "version": version,
                    "models": models,
                    "install": install_page(tool),
                    "signIn": sign_in_command(tool),
                })
            })
            .collect(),
    )
}

/// How the tools are found: the usual folders, or only the folders a test gives.
fn env(search_path: &str) -> Env {
    let work_root = hyperbox_core::profile::home().join("ai");
    if search_path.is_empty() {
        Env::new(work_root)
    } else {
        let dirs: Vec<PathBuf> = std::env::split_paths(search_path).collect();
        Env::with_search_path(work_root, dirs)
    }
}

/// Every tool's status, the tools checked side by side.
fn look(env: Env) -> Vec<ToolStatus> {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            log::warn!("ai: no runtime for the tool check: {e}");
            return Vec::new();
        }
    };
    runtime.block_on(async move {
        let checks: Vec<_> = Tool::ALL
            .into_iter()
            .map(|tool| {
                let backend = hyperbox_ai::backend(tool, env.clone());
                tokio::spawn(async move { backend.status().await })
            })
            .collect();
        let mut statuses = Vec::new();
        for check in checks {
            match check.await {
                Ok(status) => statuses.push(status),
                Err(e) => log::warn!("ai: a tool check failed: {e}"),
            }
        }
        statuses
    })
}

impl cxx_qt::Initialize for qobject::AiTools {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().tools_json = QString::from(tools_value(&[]).to_string().as_str());
    }
}

impl qobject::AiTools {
    fn refresh(mut self: Pin<&mut Self>) {
        let generation = {
            let mut rust = self.as_mut().rust_mut();
            rust.generation += 1;
            rust.generation
        };
        let env = env(&self.search_path().to_string());
        if !self.rust().looking {
            self.as_mut().rust_mut().looking = true;
            self.as_mut().looking_changed();
        }
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let statuses = look(env);
            for s in &statuses {
                log::info!("ai: {} {}", s.tool.id(), state(Some(s)));
            }
            let json = tools_value(&statuses).to_string();
            let _ = qt.queue(move |tools| tools.answer(generation, json));
        });
    }

    fn answer(mut self: Pin<&mut Self>, generation: u64, json: String) {
        if generation != self.rust().generation {
            return;
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.tools_json = QString::from(json.as_str());
            rust.looked = true;
            rust.looking = false;
        }
        self.as_mut().tools_json_changed();
        self.as_mut().looked_changed();
        self.looking_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_ai::Install;

    fn status(tool: Tool, installed: bool, signed_in: SignIn) -> ToolStatus {
        ToolStatus {
            tool,
            install: installed.then(|| Install {
                path: PathBuf::from("/opt/fake/bin").join(tool.program()),
                version: Some("1.2.3".into()),
            }),
            signed_in,
        }
    }

    #[test]
    fn states_follow_install_and_sign_in() {
        assert_eq!(state(None), "");
        assert_eq!(
            state(Some(&status(Tool::Codex, false, SignIn::Unknown))),
            "missing"
        );
        assert_eq!(
            state(Some(&status(Tool::Codex, true, SignIn::Yes))),
            "ready"
        );
        assert_eq!(
            state(Some(&status(Tool::Codex, true, SignIn::No))),
            "signedOut"
        );
        assert_eq!(
            state(Some(&status(Tool::Codex, true, SignIn::Unknown))),
            "unknown"
        );
    }

    #[test]
    fn every_tool_is_listed_with_its_models() {
        let value = tools_value(&[status(Tool::Codex, true, SignIn::No)]);
        let tools = value.as_array().unwrap();
        assert_eq!(tools.len(), Tool::ALL.len());
        assert_eq!(tools[0]["id"], "claude");
        assert_eq!(tools[0]["state"], "");
        assert_eq!(tools[0]["version"], "");
        assert_eq!(tools[1]["state"], "signedOut");
        assert_eq!(tools[1]["version"], "1.2.3");
        assert_eq!(tools[1]["signIn"], "codex login");
        for tool in tools {
            assert_eq!(tool["models"][0]["id"], "", "the default comes first");
            assert!(tool["install"].as_str().unwrap().starts_with("https://"));
        }
        // No path of the person's reaches the page.
        assert!(!value.to_string().contains("/opt/fake"));
    }
}
