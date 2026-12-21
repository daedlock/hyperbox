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

        /// Loads dynamic models for one backend once when the model picker needs them, and keeps
        /// the answer cached across refreshes.
        #[qinvokable]
        #[cxx_name = "loadModels"]
        fn load_models(self: Pin<&mut AiBackends>, backend_id: &QString);
    }
    impl cxx_qt::Initialize for AiBackends {}
    impl cxx_qt::Threading for AiBackends {}
}

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_ai::{AiBackend, BackendStatus, Env, ModelOption, SignIn};
use serde_json::{Value, json};

#[derive(Default)]
pub struct AiBackendsRust {
    looking: bool,
    looked: bool,
    backends_json: QString,
    search_path: QString,
    /// The newest look: an older answer that comes late is dropped.
    generation: u64,
    /// The latest backend statuses, kept so cached dynamic models can update `backends_json`.
    statuses: Vec<BackendStatus>,
    /// Non-empty dynamic models already fetched for a backend, kept across status refreshes.
    models_cache: HashMap<AiBackend, Vec<ModelOption>>,
    /// Backends whose dynamic model fetch is currently running.
    models_in_flight: HashSet<AiBackend>,
    /// The `search_path` that `models_cache` belongs to.
    models_search_path: String,
}

impl AiBackendsRust {
    fn reset_models_cache_if_needed(&mut self, search_path: &str) {
        if self.models_search_path != search_path {
            self.models_cache.clear();
            self.models_in_flight.clear();
            self.models_search_path = search_path.to_owned();
        }
    }

    fn can_start_model_load(&mut self, backend: AiBackend, search_path: &str) -> bool {
        self.reset_models_cache_if_needed(search_path);
        !self.models_cache.contains_key(&backend) && !self.models_in_flight.contains(&backend)
    }

    /// Finishes one dynamic model fetch. Empty answers (timeout, error, not signed in yet) and
    /// answers for a stale `search_path` are not cached so later retries can fill the picker.
    fn finish_model_load(
        &mut self,
        backend: AiBackend,
        search_path: &str,
        current_search_path: &str,
        models: Vec<ModelOption>,
    ) -> bool {
        if current_search_path != search_path {
            return false;
        }
        self.models_in_flight.remove(&backend);
        if models.is_empty() {
            return false;
        }
        self.models_cache.insert(backend, models);
        true
    }
}

/// The backend's install page (each vendor's own documentation).
fn install_page(backend: AiBackend) -> &'static str {
    match backend {
        AiBackend::ClaudeCode => "https://code.claude.com/docs/en/setup",
        AiBackend::Codex => "https://developers.openai.com/codex/cli",
        AiBackend::Antigravity => "https://antigravity.google/docs/cli",
        _ => "",
    }
}

/// The command that signs in to the backend, in a terminal.
fn sign_in_command(backend: AiBackend) -> &'static str {
    match backend {
        AiBackend::ClaudeCode => "claude auth login",
        AiBackend::Codex => "codex login",
        AiBackend::Antigravity => "agy login",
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
fn tools_value(
    statuses: &[BackendStatus],
    cached_models: &HashMap<AiBackend, Vec<ModelOption>>,
) -> Value {
    Value::Array(
        AiBackend::ALL
            .into_iter()
            .map(|backend| {
                let status = statuses.iter().find(|s| s.backend == backend);
                let version = status
                    .and_then(|s| s.install.as_ref())
                    .and_then(|i| i.version.clone())
                    .unwrap_or_default();
                let dynamic = cached_models
                    .get(&backend)
                    .filter(|m| !m.is_empty())
                    .or_else(|| status.map(|s| &s.models).filter(|m| !m.is_empty()));
                let models: Vec<Value> = if let Some(dynamic) = dynamic {
                    dynamic
                        .iter()
                        .map(|m| json!({ "id": m.id.as_deref().unwrap_or(""), "name": m.name }))
                        .collect()
                } else {
                    backend
                        .models()
                        .iter()
                        .map(|m| json!({ "id": m.id.unwrap_or(""), "name": m.name }))
                        .collect()
                };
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

/// Dynamic models for one backend, run off the GUI thread.
fn look_models(driver: Box<dyn hyperbox_ai::Driver>) -> Vec<ModelOption> {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            log::warn!("ai: no runtime for the model check: {e}");
            return Vec::new();
        }
    };
    runtime.block_on(async move { driver.models().await })
}

impl cxx_qt::Initialize for qobject::AiBackends {
    fn initialize(mut self: Pin<&mut Self>) {
        let empty = HashMap::new();
        self.as_mut().rust_mut().backends_json =
            QString::from(tools_value(&[], &empty).to_string().as_str());
    }
}

impl qobject::AiBackends {
    fn refresh(mut self: Pin<&mut Self>) {
        let generation = {
            let mut rust = self.as_mut().rust_mut();
            rust.generation += 1;
            rust.generation
        };
        let search_path = self.search_path().to_string();
        let env = env(&search_path);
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
            let _ = qt.queue(move |backends| backends.answer(generation, search_path, statuses));
        });
    }

    fn load_models(mut self: Pin<&mut Self>, backend_id: &QString) {
        let Some(backend) = AiBackend::from_id(&backend_id.to_string()) else {
            return;
        };
        let search_path = self.search_path().to_string();
        if !self
            .as_mut()
            .rust_mut()
            .can_start_model_load(backend, &search_path)
        {
            return;
        }
        let driver = hyperbox_ai::driver(backend, env(&search_path));
        if !driver.has_dynamic_models() {
            return;
        }
        self.as_mut().rust_mut().models_in_flight.insert(backend);
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let models = look_models(driver);
            let _ = qt.queue(move |backends| backends.models_ready(backend, search_path, models));
        });
    }

    fn answer(
        mut self: Pin<&mut Self>,
        generation: u64,
        search_path: String,
        statuses: Vec<BackendStatus>,
    ) {
        if generation != self.rust().generation {
            return;
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.reset_models_cache_if_needed(&search_path);
            rust.statuses = statuses;
            let json = tools_value(&rust.statuses, &rust.models_cache).to_string();
            rust.backends_json = QString::from(json.as_str());
            rust.looked = true;
            rust.looking = false;
        }
        self.as_mut().backends_json_changed();
        self.as_mut().looked_changed();
        self.looking_changed();
    }

    fn models_ready(
        mut self: Pin<&mut Self>,
        backend: AiBackend,
        search_path: String,
        models: Vec<ModelOption>,
    ) {
        let current_search_path = self.search_path().to_string();
        let changed = {
            let mut rust = self.as_mut().rust_mut();
            if rust.finish_model_load(backend, &search_path, &current_search_path, models) {
                let json = tools_value(&rust.statuses, &rust.models_cache).to_string();
                rust.backends_json = QString::from(json.as_str());
                true
            } else {
                false
            }
        };
        if changed {
            self.backends_json_changed();
        }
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
            models: Vec::new(),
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
        let value = tools_value(
            &[status(AiBackend::Codex, true, SignIn::No)],
            &HashMap::new(),
        );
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

    #[test]
    fn dynamic_status_models_override_static_defaults() {
        let mut s = status(AiBackend::Codex, true, SignIn::Yes);
        s.models = vec![
            ModelOption {
                id: None,
                name: "Default".into(),
            },
            ModelOption {
                id: Some("dyn-model".into()),
                name: "Dynamic Model".into(),
            },
        ];
        let value = tools_value(&[s], &HashMap::new());
        let backends = value.as_array().unwrap();
        let codex = &backends[1];
        assert_eq!(codex["models"][0]["id"], "");
        assert_eq!(codex["models"][1]["id"], "dyn-model");
        assert_eq!(codex["models"][1]["name"], "Dynamic Model");
    }

    #[test]
    fn cached_models_override_static_defaults_across_refreshes() {
        let s = status(AiBackend::Codex, true, SignIn::Yes);
        let mut cache = HashMap::new();
        cache.insert(
            AiBackend::Codex,
            vec![
                ModelOption {
                    id: None,
                    name: "Default".into(),
                },
                ModelOption {
                    id: Some("cached-model".into()),
                    name: "Cached Model".into(),
                },
            ],
        );
        let value = tools_value(&[s], &cache);
        let backends = value.as_array().unwrap();
        let codex = &backends[1];
        assert_eq!(codex["models"][0]["id"], "");
        assert_eq!(codex["models"][1]["id"], "cached-model");
        assert_eq!(codex["models"][1]["name"], "Cached Model");
    }

    #[test]
    fn empty_model_answer_is_not_cached_and_can_retry() {
        let mut state = AiBackendsRust::default();
        assert!(state.can_start_model_load(AiBackend::Codex, ""));
        state.models_in_flight.insert(AiBackend::Codex);
        assert!(!state.can_start_model_load(AiBackend::Codex, ""));

        // Timeout or unauthenticated fetch returns empty: must not cache.
        assert!(!state.finish_model_load(AiBackend::Codex, "", "", Vec::new()));
        assert!(state.can_start_model_load(AiBackend::Codex, ""));

        // Subsequent non-empty fetch is cached and blocks redundant reloads.
        state.models_in_flight.insert(AiBackend::Codex);
        let fetched = vec![
            ModelOption {
                id: None,
                name: "Default".into(),
            },
            ModelOption {
                id: Some("dyn-1".into()),
                name: "Dyn 1".into(),
            },
        ];
        assert!(state.finish_model_load(AiBackend::Codex, "", "", fetched));
        assert!(!state.can_start_model_load(AiBackend::Codex, ""));

        // Stale search_path completion does not overwrite or clear the newer in-flight load.
        assert!(state.can_start_model_load(AiBackend::Codex, "/other"));
        state.models_in_flight.insert(AiBackend::Codex);
        assert!(!state.finish_model_load(
            AiBackend::Codex,
            "",
            "/other",
            vec![ModelOption {
                id: Some("stale".into()),
                name: "Stale".into(),
            }],
        ));
        assert!(!state.can_start_model_load(AiBackend::Codex, "/other"));
        assert!(!state.models_cache.contains_key(&AiBackend::Codex));
    }
}
