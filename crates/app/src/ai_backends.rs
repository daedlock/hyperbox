//! `AiBackends`, the QML singleton of Settings › AI › AI in Hyperbox (docs/adr/0024): the AI backends
//! on this computer (Claude Code, Codex), whether each one is installed and signed in, and the
//! models each one offers. A look starts the backends (`--version`, the sign-in check), so it runs on
//! a worker thread, and only when Settings asks: when the page opens and when the switch turns on,
//! never at app start. The choices (on, the backend, the model) are QtCore Settings in `Main.qml`.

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
        /// A look has ended at least once: the backends' `state` is known.
        #[qproperty(bool, looked, READ, NOTIFY)]
        /// `[{ id, name, state, version, models: [{ id, name }], install, signIn }]` in the order
        /// Settings shows: `state` is `""` before the first look, then `ready`, `signedOut`,
        /// `unknown` (installed; the sign-in check gave no clear answer) or `missing`; a model's
        /// `id` is `""` for the backend's own default; `install` is the backend's install page and
        /// `signIn` the command that signs in to it.
        #[qproperty(QString, backends_json, READ, NOTIFY, cxx_name = "backendsJson")]
        /// For tests and captures: the only folders searched, separated by `:`, so that only
        /// fake backends are found. Empty: `PATH` and the installers' folders.
        #[qproperty(QString, search_path, READ, WRITE, NOTIFY, cxx_name = "searchPath")]
        type AiBackends = super::AiBackendsRust;

        /// Looks for the backends again; the answer comes in `backendsJson`.
        #[qinvokable]
        fn refresh(self: Pin<&mut AiBackends>);
    }
    impl cxx_qt::Initialize for AiBackends {}
    impl cxx_qt::Threading for AiBackends {}
}

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_ai::{AiBackend, BackendStatus, Env, SignIn};
use serde_json::{Value, json};

#[derive(Default)]
pub struct AiBackendsRust {
    looking: bool,
    looked: bool,
    backends_json: QString,
    search_path: QString,
    /// The newest look: an older answer that comes late is dropped.
    generation: u64,
}

/// The backend's install page (each vendor's own documentation).
fn install_page(backend: AiBackend) -> &'static str {
    match backend {
        AiBackend::ClaudeCode => "https://code.claude.com/docs/en/setup",
        AiBackend::Codex => "https://developers.openai.com/codex/cli",
        _ => "",
    }
}

/// The command that signs in to the backend, in a terminal.
fn sign_in_command(backend: AiBackend) -> &'static str {
    match backend {
        AiBackend::ClaudeCode => "claude auth login",
        AiBackend::Codex => "codex login",
        _ => "",
    }
}

/// What Settings shows for a backend: `""` before a look.
fn state(status: Option<&BackendStatus>) -> &'static str {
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

/// Every backend, in the order Settings shows, with its status when a look found one.
fn tools_value(statuses: &[BackendStatus]) -> Value {
    Value::Array(
        AiBackend::ALL
            .into_iter()
            .map(|backend| {
                let status = statuses.iter().find(|s| s.backend == backend);
                let version = status
                    .and_then(|s| s.install.as_ref())
                    .and_then(|i| i.version.clone())
                    .unwrap_or_default();
                let models: Vec<Value> = backend
                    .models()
                    .iter()
                    .map(|m| json!({ "id": m.id.unwrap_or(""), "name": m.name }))
                    .collect();
                json!({
                    "id": backend.id(),
                    "name": backend.name(),
                    "state": state(status),
                    "version": version,
                    "models": models,
                    "install": install_page(backend),
                    "signIn": sign_in_command(backend),
                })
            })
            .collect(),
    )
}

/// How the backends are found: the usual folders, or only the folders a test gives.
fn env(search_path: &str) -> Env {
    let work_root = hyperbox_core::profile::home().join("ai");
    if search_path.is_empty() {
        Env::new(work_root)
    } else {
        let dirs: Vec<PathBuf> = std::env::split_paths(search_path).collect();
        Env::with_search_path(work_root, dirs)
    }
}

/// Every backend's status, the backends checked side by side.
fn look(env: Env) -> Vec<BackendStatus> {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            log::warn!("ai: no runtime for the backend check: {e}");
            return Vec::new();
        }
    };
    runtime.block_on(async move {
        let checks: Vec<_> = AiBackend::ALL
            .into_iter()
            .map(|backend| {
                let backend = hyperbox_ai::driver(backend, env.clone());
                tokio::spawn(async move { backend.status().await })
            })
            .collect();
        let mut statuses = Vec::new();
        for check in checks {
            match check.await {
                Ok(status) => statuses.push(status),
                Err(e) => log::warn!("ai: a backend check failed: {e}"),
            }
        }
        statuses
    })
}

impl cxx_qt::Initialize for qobject::AiBackends {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().backends_json =
            QString::from(tools_value(&[]).to_string().as_str());
    }
}

impl qobject::AiBackends {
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
                log::info!("ai: {} {}", s.backend.id(), state(Some(s)));
            }
            let json = tools_value(&statuses).to_string();
            let _ = qt.queue(move |backends| backends.answer(generation, json));
        });
    }

    fn answer(mut self: Pin<&mut Self>, generation: u64, json: String) {
        if generation != self.rust().generation {
            return;
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.backends_json = QString::from(json.as_str());
            rust.looked = true;
            rust.looking = false;
        }
        self.as_mut().backends_json_changed();
        self.as_mut().looked_changed();
        self.looking_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_ai::Install;

    fn status(backend: AiBackend, installed: bool, signed_in: SignIn) -> BackendStatus {
        BackendStatus {
            backend,
            install: installed.then(|| Install {
                path: PathBuf::from("/opt/fake/bin").join(backend.program()),
                version: Some("1.2.3".into()),
            }),
            signed_in,
        }
    }

    #[test]
    fn states_follow_install_and_sign_in() {
        assert_eq!(state(None), "");
        assert_eq!(
            state(Some(&status(AiBackend::Codex, false, SignIn::Unknown))),
            "missing"
        );
        assert_eq!(
            state(Some(&status(AiBackend::Codex, true, SignIn::Yes))),
            "ready"
        );
        assert_eq!(
            state(Some(&status(AiBackend::Codex, true, SignIn::No))),
            "signedOut"
        );
        assert_eq!(
            state(Some(&status(AiBackend::Codex, true, SignIn::Unknown))),
            "unknown"
        );
    }

    #[test]
    fn every_tool_is_listed_with_its_models() {
        let value = tools_value(&[status(AiBackend::Codex, true, SignIn::No)]);
        let backends = value.as_array().unwrap();
        assert_eq!(backends.len(), AiBackend::ALL.len());
        assert_eq!(backends[0]["id"], "claude");
        assert_eq!(backends[0]["state"], "");
        assert_eq!(backends[0]["version"], "");
        assert_eq!(backends[1]["state"], "signedOut");
        assert_eq!(backends[1]["version"], "1.2.3");
        assert_eq!(backends[1]["signIn"], "codex login");
        for backend in backends {
            assert_eq!(backend["models"][0]["id"], "", "the default comes first");
            assert!(backend["install"].as_str().unwrap().starts_with("https://"));
        }
        // No path of the person's reaches the page.
        assert!(!value.to_string().contains("/opt/fake"));
    }
}
