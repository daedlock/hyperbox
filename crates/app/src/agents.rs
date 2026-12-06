//! Agents over MCP (docs/adr/0022): the app's side of `hyperbox-mcp`. The agent store lives
//! next to the mail store (`agents.sqlite`; the demo's is `agents-demo.sqlite`), the socket in the
//! profile's home folder, and the server runs on the mail runtime once the store is open.

mod host;
mod settings;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use hyperbox_core::contract::model::AccountId;
use hyperbox_mcp::{Agents, Hub, server};

pub use host::AppHost;

use crate::service::{Mode, Service, service};

static HUB: OnceLock<Arc<Hub<AppHost>>> = OnceLock::new();

/// Shows a thread, draft or event in the window: `(kind, account, target)`.
pub(crate) type Opener = Box<dyn Fn(&str, i64, String) + Send + Sync>;
static OPENER: Mutex<Option<Opener>> = Mutex::new(None);

/// Asks the window to read or write settings: `(request, op, args as JSON)`. QtCore `Settings`
/// keeps its values in memory, so the agents change them through the window, never the file.
pub(crate) type WindowCaller = Box<dyn Fn(u64, &str, String) + Send + Sync>;
static WINDOW: Mutex<Option<WindowCaller>> = Mutex::new(None);
type Answer = tokio::sync::oneshot::Sender<std::result::Result<serde_json::Value, String>>;
static ANSWERS: Mutex<Option<HashMap<u64, Answer>>> = Mutex::new(None);
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
/// The window answers at once; a longer wait means it is stuck or closing.
const WINDOW_WAIT: Duration = Duration::from_secs(10);

/// Where the agent store is: beside the mail store; the demo's own file in the profile's home
/// folder, so the demo's Agents never meet the real Accounts' ids.
fn store_file(s: &Service) -> PathBuf {
    if s.is_demo() {
        return hyperbox_core::profile::home().join("agents-demo.sqlite");
    }
    Mode::chosen_data()
        .unwrap_or_else(hyperbox_core::profile::home)
        .join("agents.sqlite")
}

/// The agents' hub: made on first use, after the mail service has started.
pub(crate) fn hub() -> &'static Arc<Hub<AppHost>> {
    HUB.get_or_init(|| {
        let s = service();
        let file = store_file(s);
        let agents = std::fs::create_dir_all(file.parent().unwrap_or(&file))
            .map_err(|e| hyperbox_core::contract::Error::Storage(e.to_string()))
            .and_then(|()| Agents::open(&file))
            .unwrap_or_else(|e| {
                log::error!(
                    "the agents' file did not open; no agent connects until a restart: {e}"
                );
                Agents::in_memory().expect("an in-memory SQLite opens")
            });
        let hub = Arc::new(Hub::new(Arc::new(agents), Arc::new(AppHost::default())));
        let follow = Arc::clone(&hub);
        s.spawn(async move { follow_accounts(follow).await });
        hub
    })
}

/// New Accounts get each Agent's Later boxes; removed ones leave the tables.
async fn follow_accounts(hub: Arc<Hub<AppHost>>) {
    hub.host.refresh_calendars().await;
    let mut accounts = service().watch_accounts();
    let mut known: Vec<AccountId> = accounts.borrow_and_update().keys().copied().collect();
    while accounts.changed().await.is_ok() {
        let now: Vec<AccountId> = accounts.borrow_and_update().keys().copied().collect();
        let added: Vec<AccountId> = now.iter().copied().filter(|a| !known.contains(a)).collect();
        if let Err(e) = hub.agents.accounts_changed(&added, &now) {
            log::warn!("agents: the access of a new or removed account was not saved: {e}");
        }
        hub.host.refresh_calendars().await;
        known = now;
    }
}

/// Serves agents once the mail store is open. Call once, from the app binary: tests and
/// captures make the hub without a socket.
pub fn start() {
    crate::service::when_started(|s| {
        let hub = Arc::clone(hub());
        s.spawn(async move {
            match server::bind(&hyperbox_core::profile::home()) {
                Ok(Some(listener)) => server::serve(hub, listener).await,
                Ok(None) => log::info!("another Hyperbox serves agents for this profile"),
                Err(e) => log::warn!("agents cannot connect: the socket did not open: {e}"),
            }
        });
    });
}

/// The path that the commands in Settings › AI start: this AppImage, else this binary (an app
/// bundle's binary on macOS). Neither is on PATH for sure. `$APPIMAGE` alone is not enough: a
/// Hyperbox started from another AppImage's terminal inherits that one's.
pub fn executable() -> String {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = crate::appimage::AppImage::from_env() {
        return appimage.path.display().to_string();
    }
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hyperbox".into())
}

/// `hyperbox mcp --key <key>`: relays an agent's MCP to the running Hyperbox, starting it in the
/// background when none runs. Returns the exit code.
pub fn relay(args: &[String]) -> i32 {
    let Some(key) = hyperbox_mcp::relay::key_argument(args) else {
        eprintln!("hyperbox mcp: give the key: hyperbox mcp --key <key> (Settings › AI makes it)");
        return 2;
    };
    let mut start = std::process::Command::new(executable());
    start.arg(hyperbox_desktop::notifications::BACKGROUND_FLAG);
    hyperbox_mcp::relay::run(&hyperbox_core::profile::home(), &key, start)
}

fn request_open(kind: &str, account: i64, target: String) {
    if let Some(open) = OPENER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        open(kind, account, target);
    }
}

pub(crate) fn set_opener(open: Opener) {
    *OPENER.lock().unwrap_or_else(PoisonError::into_inner) = Some(open);
}

pub(crate) fn set_window_caller(call: WindowCaller) {
    *WINDOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(call);
}

/// Runs `op` in the window (`AgentSettings.qml`) and waits for its answer.
pub(crate) async fn window(
    op: &str,
    args: serde_json::Value,
) -> hyperbox_core::contract::Result<serde_json::Value> {
    use hyperbox_core::contract::Error;
    let n = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    let (send, answer) = tokio::sync::oneshot::channel();
    ANSWERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(n, send);
    let asked = WINDOW
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|call| call(n, op, args.to_string()))
        .is_some();
    let forget = || {
        if let Some(map) = ANSWERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            map.remove(&n);
        }
    };
    if !asked {
        forget();
        return Err(Error::Storage(
            "The Hyperbox window is not ready yet. Try again in a moment.".into(),
        ));
    }
    match tokio::time::timeout(WINDOW_WAIT, answer).await {
        Ok(Ok(Ok(value))) => Ok(value),
        Ok(Ok(Err(text))) => Err(Error::Invalid(text)),
        _ => {
            forget();
            Err(Error::Storage(
                "The Hyperbox window did not answer. Try again in a moment.".into(),
            ))
        }
    }
}

/// The window's answer to request `n`: `{ "ok": … }` or `{ "error": "…" }`.
pub(crate) fn window_answered(n: u64, json: &str) {
    let Some(send) = ANSWERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
        .and_then(|map| map.remove(&n))
    else {
        return;
    };
    let answer: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let result = match answer.get("error").and_then(serde_json::Value::as_str) {
        Some(text) => Err(text.to_owned()),
        None => Ok(answer.get("ok").cloned().unwrap_or_default()),
    };
    let _ = send.send(result);
}
