//! `ThreadReader`: one open Thread as JSON for the reader, read off the GUI thread, with its
//! neighbors read ahead, and read again when the engine changes the store.

mod documents;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        // The open Thread as JSON (see `view::Reader`); empty when none is open.
        #[qproperty(QString, json, READ, NOTIFY)]
        // The id of the Thread that `json` shows; -1 for none. It differs from the Thread asked
        // for while that one loads.
        #[qproperty(f64, shown, READ, NOTIFY)]
        // The selected thread whose first local read failed; -1 while reading or ready.
        #[qproperty(f64, failed_thread, READ, NOTIFY, cxx_name = "failedThread")]
        // Why `failedThread` did not load (old-mail.md R8): database (the store failed) or busy
        // (no answer in 10 s while a write holds the database); empty with no failure.
        #[qproperty(QString, failed_reason, READ, NOTIFY, cxx_name = "failedReason")]
        // Observe this when binding to html(): a body can change with identical header JSON.
        #[qproperty(u32, html_revision, READ, NOTIFY, cxx_name = "htmlRevision")]
        type ThreadReader = super::ThreadReaderRust;

        /// A change of identity can change reply recipients in every account.
        #[qinvokable]
        #[cxx_name = "refreshAccounts"]
        fn refresh_accounts(self: Pin<&mut ThreadReader>);

        /// Opens the Thread with this id (-1 closes the reader). A Thread read ahead with
        /// `prefetch` shows at once.
        #[qinvokable]
        fn open(self: Pin<&mut ThreadReader>, thread: f64);

        /// Tries the selected thread's failed local read again.
        #[qinvokable]
        #[cxx_name = "retryRead"]
        fn retry_read(self: Pin<&mut ThreadReader>, thread: f64);

        /// Replaces the desired visible missing bodies. warm names one collapsed card, or -1.
        #[qinvokable]
        #[cxx_name = "requestBodies"]
        fn request_bodies(self: Pin<&mut ThreadReader>, thread: f64, ids: &QString, warm: f64);

        /// A speculative request ended, including when another reader used the spare slot.
        #[qsignal]
        #[cxx_name = "preloadFinished"]
        fn preload_finished(self: Pin<&mut ThreadReader>, thread: f64, message: f64);

        /// Some expanded messages still lack their body after a fetch stopped. `kind` says why
        /// (MessageCard `bodyState`): offline, busy (the server asked to wait until `retry_at`,
        /// Unix ms), deleted (gone from the server) or failed.
        #[qsignal]
        #[cxx_name = "bodiesUnavailable"]
        fn bodies_unavailable(
            self: Pin<&mut ThreadReader>,
            thread: f64,
            ids: QString,
            kind: QString,
            retry_at: f64,
        );

        /// Reads a Thread ahead, such as the neighbors of the open one, so it opens at once.
        #[qinvokable]
        fn prefetch(self: Pin<&mut ThreadReader>, thread: f64);

        /// The newest message with a body of a thread read ahead, as JSON `{ message, plain }`
        /// (`plain`: its page is the text part, view::MessageView plain), empty when the thread is
        /// not read yet: the page the reader shows first, prepared before a click.
        #[qinvokable]
        #[cxx_name = "newestPage"]
        fn newest_page(self: &ThreadReader, thread: f64) -> QString;

        /// A thread read ahead (`prefetch`) is in: its messages' pages can be made (`html`).
        #[qsignal]
        fn prefetched(self: Pin<&mut ThreadReader>, thread: f64);

        /// A readable local alternative if Chromium rejects the HTML document.
        #[qinvokable]
        #[cxx_name = "bodyAsText"]
        fn body_as_text(self: Pin<&mut ThreadReader>, message: f64) -> QString;

        /// The document a web view loads for an open Message whose `html` is true (see
        /// `html::document`); `images`: remote images may load; `look`: the theme as CSS custom
        /// properties. Empty for another Message.
        #[qinvokable]
        fn html(
            self: Pin<&mut ThreadReader>,
            message: f64,
            images: bool,
            look: &QString,
            themed: bool,
        ) -> QString;

        /// Whether the message's page, once made (`html`), has a design to show as sent: it
        /// paints a ground of its own (`html::Document::designed`). A page not made yet, a
        /// plain-text one and a mail with no ground read in the theme whatever the choice.
        #[qinvokable]
        #[cxx_name = "hasDesign"]
        fn has_design(self: &ThreadReader, message: f64) -> bool;

        /// Fetches a remote image a page shows (the user allowed remote images for its sender):
        /// `imageReady` brings the bytes. One request per URL and page; nothing but `http:` and
        /// `https:`, at most 5 redirects, at most 8 MiB.
        #[qinvokable]
        #[cxx_name = "fetchImage"]
        fn fetch_image(self: Pin<&mut ThreadReader>, url: &QUrl);

        /// The bytes of an image `fetchImage` asked for (empty when it could not be fetched).
        #[qsignal]
        #[cxx_name = "imageReady"]
        fn image_ready(self: Pin<&mut ThreadReader>, url: QUrl, bytes: QByteArray);

        /// A cold page returns through this signal. A cache hit returns directly from html().
        #[qsignal]
        #[cxx_name = "htmlReady"]
        fn html_ready(
            self: Pin<&mut ThreadReader>,
            message: f64,
            images: bool,
            look: QString,
            themed: bool,
            document: QString,
        );

        #[qsignal]
        #[cxx_name = "textReady"]
        fn text_ready(self: Pin<&mut ThreadReader>, message: f64, document: QString);
    }

    impl cxx_qt::Initialize for ThreadReader {}
    impl cxx_qt::Threading for ThreadReader {}
}

use std::collections::{HashMap, HashSet, VecDeque};
use std::pin::Pin;
use std::sync::{Arc, Weak};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QString, QUrl};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{AccountId, MessageBody, MessageId, ThreadId};
use hyperbox_core::debug_fetch;
use hyperbox_sync::Event;
use serde_json::json;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

/// The runtime that fetches images: its own, so a page needs no mail store to show one (a reader
/// in a test or a capture has none), one thread.
pub(crate) fn image_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("images")
            .enable_all()
            .build()
            .expect("the image runtime starts")
    })
}

/// The bytes of a remote image, or none: a plain GET with the app's own client (rustls, at
/// most 5 redirects, 15 s), capped at 8 MiB. The URL never reaches the log.
pub(crate) async fn remote_image(url: &str) -> Option<Vec<u8>> {
    use std::sync::OnceLock;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            // Image hosts redirect (an `http:` link to its `https:` home, a gallery to its CDN);
            // a few hops are followed, to `http:` and `https:` only.
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let scheme = attempt.url().scheme();
                if attempt.previous().len() >= 5 || !(scheme == "https" || scheme == "http") {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .expect("the image client builds with its defaults")
    });
    const MOST: u64 = 8 * 1024 * 1024;
    let response = client
        .get(url)
        .send()
        .await
        .inspect_err(|e| log::debug!("an image did not load: {e}"))
        .ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > MOST) {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    (bytes.len() as u64 <= MOST).then(|| bytes.to_vec())
}

use crate::mail_service::account_state::body_failure;
use crate::mail_service::now_ms;
use crate::service::{Service, service};
use crate::{html, view};

/// Threads read ahead and kept, at most this many.
const READ_AHEAD: usize = 8;
/// How long the open thread's read may take before the reader says Hyperbox is busy (R8).
const READ_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
const SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

pub struct ThreadReaderRust {
    json: QString,
    shown: f64,
    failed_thread: f64,
    failed_reason: QString,
    thread: Option<ThreadId>,
    /// Dropping an entry cancels that transfer when a card leaves the viewport or thread.
    fetching: HashMap<MessageId, BodyRequest>,
    /// Store changes seen while a particular thread was being read.
    reading: HashMap<ThreadId, ChangedAccounts>,
    /// Least recently used first. A dirty snapshot can still be displayed while SQLite refreshes it.
    cache: VecDeque<Read>,
    shown_account: Option<AccountId>,
    html: Arc<HashMap<i64, Arc<MessageBody>>>,
    html_revision: u32,
    documents: documents::Documents,
}

struct BodyRequest {
    _cancel: tokio::sync::oneshot::Sender<()>,
    expanded: bool,
}

#[derive(Default)]
struct ChangedAccounts {
    accounts: HashSet<AccountId>,
    all: bool,
}

impl ChangedAccounts {
    fn includes(&self, account: AccountId) -> bool {
        self.all || self.accounts.contains(&account)
    }
}

/// The JSON and raw HTML are shared on a cache hit. The HTML policy and theme are applied
/// separately by html() for the current view.
#[derive(Clone)]
struct Read {
    id: ThreadId,
    account: AccountId,
    dirty: bool,
    bytes: usize,
    json: QString,
    html: Arc<HashMap<i64, Arc<MessageBody>>>,
    /// The newest message with a body, and whether its page is the text part.
    newest: Option<(i64, bool)>,
}

impl Default for ThreadReaderRust {
    fn default() -> Self {
        Self {
            json: QString::default(),
            shown: -1.0,
            failed_thread: -1.0,
            failed_reason: QString::default(),
            thread: None,
            fetching: HashMap::new(),
            reading: HashMap::new(),
            cache: VecDeque::new(),
            shown_account: None,
            html: Arc::default(),
            html_revision: 0,
            documents: documents::Documents::default(),
        }
    }
}

impl cxx_qt::Initialize for qobject::ThreadReader {
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let s = service();
        let mut events = s.engine.events();
        s.spawn(async move {
            loop {
                let mut changes = ChangedAccounts::default();
                match events.recv().await {
                    Ok(Event::ThreadsChanged { account }) => {
                        changes.accounts.insert(account);
                    }
                    Err(RecvError::Lagged(_)) => changes.all = true,
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return,
                }
                tokio::time::sleep(Service::SETTLE).await;
                loop {
                    match events.try_recv() {
                        Ok(Event::ThreadsChanged { account }) => {
                            changes.accounts.insert(account);
                        }
                        Ok(_) => {}
                        Err(TryRecvError::Lagged(_)) => changes.all = true,
                        Err(TryRecvError::Empty | TryRecvError::Closed) => break,
                    }
                }
                if qt.queue(move |reader| reader.changed(changes)).is_err() {
                    return;
                }
            }
        });
    }
}

impl qobject::ThreadReader {
    /// `fetchImage`: see the bridge.
    pub fn fetch_image(self: Pin<&mut Self>, url: &QUrl) {
        let url = url.clone();
        let qt = self.qt_thread();
        let target = url.to_string();
        if !(target.starts_with("https://") || target.starts_with("http://")) {
            return;
        }
        image_runtime().spawn(async move {
            let bytes = remote_image(&target).await.unwrap_or_default();
            let _ =
                qt.queue(move |reader| reader.image_ready(url, QByteArray::from(bytes.as_slice())));
        });
    }

    fn open(mut self: Pin<&mut Self>, thread: f64) {
        let id = (thread >= 0.0).then_some(ThreadId(thread as i64));
        if self.thread == id {
            return;
        }
        self.as_mut().rust_mut().fetching.clear();
        self.as_mut().rust_mut().thread = id;
        self.as_mut().mark_read_failure(-1.0, "");
        let Some(id) = id else {
            self.show(None);
            // The reader closed: its pages and their layouts left holes in the heap.
            crate::memory::after_burst();
            return;
        };
        if let Some(index) = self.cache.iter().position(|r| r.id == id) {
            let read = self.as_mut().rust_mut().cache.remove(index).unwrap();
            if service().has_account(read.account) {
                let dirty = read.dirty;
                self.as_mut().rust_mut().cache.push_back(read.clone());
                self.as_mut().show(Some(&read));
                if !dirty {
                    return;
                }
            }
        }
        self.as_mut().read(id);
        self.watch_read(id);
    }

    /// `reason` says why (`failedReason`); -1 clears the failure.
    fn mark_read_failure(mut self: Pin<&mut Self>, id: f64, reason: &str) {
        let reason = QString::from(reason);
        if self.failed_reason != reason {
            self.as_mut().rust_mut().failed_reason = reason;
            self.as_mut().failed_reason_changed();
        }
        if self.failed_thread != id {
            self.as_mut().rust_mut().failed_thread = id;
            self.failed_thread_changed();
        }
    }

    /// The open thread's read that does not answer in [`READ_PATIENCE`] (a write holds the
    /// database) shows as "busy" (old-mail.md R8); the read goes on and shows the thread when it
    /// answers. The wait belongs to the open thread.
    fn watch_read(self: Pin<&mut Self>, id: ThreadId) {
        let qt = self.qt_thread();
        service().spawn(async move {
            tokio::time::sleep(READ_PATIENCE).await;
            let _ = qt.queue(move |mut reader| {
                if reader.thread == Some(id)
                    && reader.reading.contains_key(&id)
                    && reader.shown != id.0 as f64
                    && reader.failed_thread != id.0 as f64
                {
                    reader.as_mut().mark_read_failure(id.0 as f64, "busy");
                }
            });
        });
    }

    fn retry_read(mut self: Pin<&mut Self>, thread: f64) {
        let id = ThreadId(thread as i64);
        if self.thread == Some(id) && self.failed_thread == thread {
            self.as_mut().mark_read_failure(-1.0, "");
            self.as_mut().read(id);
            self.watch_read(id);
        }
    }

    fn request_bodies(mut self: Pin<&mut Self>, thread: f64, ids: &QString, warm: f64) {
        let thread = ThreadId(thread as i64);
        if self.thread != Some(thread) || self.shown != thread.0 as f64 {
            return;
        }
        let Ok(ids) = serde_json::from_str::<Vec<MessageId>>(&ids.to_string()) else {
            return;
        };
        let warm = (warm >= 0.0).then_some(MessageId(warm as i64));
        self.as_mut().rust_mut().fetching.retain(|id, request| {
            request.expanded = ids.contains(id);
            request.expanded || warm == Some(*id)
        });
        for id in ids.into_iter().chain(warm) {
            if !self.fetching.contains_key(&id) {
                self.as_mut().start_body(thread, id, warm != Some(id));
            }
        }
    }

    fn start_body(mut self: Pin<&mut Self>, thread: ThreadId, id: MessageId, expanded: bool) {
        let (cancel, mut cancelled) = tokio::sync::oneshot::channel();
        self.as_mut().rust_mut().fetching.insert(
            id,
            BodyRequest {
                _cancel: cancel,
                expanded,
            },
        );
        let qt = self.qt_thread();
        let s = service();
        let tag = debug_fetch::Tag::of(id.0);
        let asked = std::time::Instant::now();
        if debug_fetch::on() {
            let what = if expanded { "expanded" } else { "warm" };
            debug_fetch::stage(tag, &format!("app: request from the reader ({what})"), None);
        }
        s.spawn(async move {
            let result = tokio::select! {
                biased;
                _ = &mut cancelled => {
                    debug_fetch::stage(tag, "app: request left the screen", Some(asked.elapsed()));
                    return;
                }
                result = async {
                    if expanded {
                        s.engine.fetch_expanded_bodies(thread, &[id]).await.map(|()| true)
                    } else {
                        s.engine.preload_visible_body(thread, id).await
                    }
                } => result,
            };
            let _ = qt.queue(move |mut reader| {
                // A request can leave the screen and return before this queued callback runs.
                if !matches!(
                    cancelled.try_recv(),
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                ) {
                    return;
                }
                let Some(request) = reader.as_mut().rust_mut().fetching.remove(&id) else {
                    return;
                };
                if debug_fetch::on() {
                    let answer = match &result {
                        Ok(_) => "done",
                        Err(error) => body_failure(error, 0).0,
                    };
                    let what = format!("app: answer to the reader ({answer})");
                    debug_fetch::stage(tag, &what, Some(asked.elapsed()));
                }
                if !request.expanded {
                    reader
                        .as_mut()
                        .preload_finished(thread.0 as f64, id.0 as f64);
                    return;
                }
                match result {
                    Ok(false) => reader.as_mut().start_body(thread, id, true),
                    Err(error) => {
                        let (kind, retry_at) = body_failure(&error, now_ms());
                        reader.as_mut().bodies_unavailable(
                            thread.0 as f64,
                            QString::from(json!([id]).to_string().as_str()),
                            QString::from(kind),
                            retry_at,
                        );
                    }
                    Ok(true) => {}
                }
            });
        });
    }

    fn newest_page(&self, thread: f64) -> QString {
        let id = ThreadId(thread as i64);
        self.cache
            .iter()
            .find(|read| read.id == id)
            .and_then(|read| read.newest)
            .map(|(message, plain)| {
                QString::from(
                    json!({ "message": message, "plain": plain })
                        .to_string()
                        .as_str(),
                )
            })
            .unwrap_or_default()
    }

    fn prefetch(self: Pin<&mut Self>, thread: f64) {
        let id = ThreadId(thread as i64);
        if thread >= 0.0 && self.thread != Some(id) && !self.cache.iter().any(|r| r.id == id) {
            self.read(id);
        }
    }

    fn refresh_accounts(self: Pin<&mut Self>) {
        self.changed(ChangedAccounts {
            all: true,
            ..Default::default()
        });
    }

    fn changed(mut self: Pin<&mut Self>, changes: ChangedAccounts) {
        let s = service();
        {
            let mut rust = self.as_mut().rust_mut();
            rust.cache.retain_mut(|read| {
                if changes.includes(read.account) {
                    read.dirty = true;
                    return s.has_account(read.account);
                }
                true
            });
            for pending in rust.reading.values_mut() {
                pending.all |= changes.all;
                pending.accounts.extend(&changes.accounts);
            }
        }
        if let Some(id) = self.thread {
            let shown = self.shown == id.0 as f64;
            if shown
                && self
                    .shown_account
                    .is_some_and(|account| !s.has_account(account))
            {
                self.as_mut().show(None);
            }
            if self.failed_thread != id.0 as f64
                && (!shown
                    || self
                        .shown_account
                        .is_none_or(|account| changes.includes(account)))
            {
                self.read(id);
            }
        }
    }

    /// Share a read started by the neighboring-row prefetch, foreground open, or refresh.
    fn read(mut self: Pin<&mut Self>, id: ThreadId) {
        if self.reading.contains_key(&id) {
            return;
        }
        self.as_mut()
            .rust_mut()
            .reading
            .insert(id, ChangedAccounts::default());
        let previous = self
            .cache
            .iter()
            .find(|read| read.id == id)
            .map(|read| read.html.clone())
            .or_else(|| (self.shown == id.0 as f64).then(|| self.html.clone()));
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let no_reply = match s.engine.reminders().await {
                Ok(reminders) => reminders.iter().any(|r| r.thread == id),
                Err(e) => {
                    log::warn!("the reminders did not load: {e}");
                    false
                }
            };
            let result = s
                .read(move |store| {
                    let messages = store.thread(id)?;
                    let account = messages
                        .first()
                        .and_then(|(m, _)| s.account(m.account))
                        .ok_or_else(|| Error::NotFound("Thread account".into()))?;
                    let folders = store.folders(account.id)?;
                    let accounts = s.accounts();
                    let own = crate::compose::sender::own_addresses(&accounts);
                    let own: Vec<_> = own.iter().map(String::as_str).collect();
                    let mut reader = view::reader(&messages, &account, &folders, &own);
                    reader.no_reply = no_reply;
                    let json = serde_json::to_string(&reader)
                        .map_err(|e| Error::Invalid(e.to_string()))?;
                    let newest = messages
                        .iter()
                        .filter(|(_, body)| html::renders(body))
                        .max_by_key(|(m, _)| m.date)
                        .map(|(m, body)| (m.id.0, !html::shows_html(body)));
                    let parts: HashMap<_, _> = messages
                        .into_iter()
                        .filter(|(_, body)| html::renders(body))
                        .map(|(m, body)| {
                            let cached = previous.as_ref().and_then(|parts| parts.get(&m.id.0));
                            let value = cached
                                .filter(|old| old.as_ref() == &body)
                                .cloned()
                                .unwrap_or_else(|| Arc::new(body));
                            (m.id.0, value)
                        })
                        .collect();
                    let html = previous
                        .filter(|old| {
                            old.len() == parts.len()
                                && parts.iter().all(|(id, body)| {
                                    old.get(id).is_some_and(|cached| Arc::ptr_eq(cached, body))
                                })
                        })
                        .unwrap_or_else(|| Arc::new(parts));
                    Ok((account.id, json, html, newest))
                })
                .await;
            let _ = qt.queue(move |mut reader| {
                let pending = reader
                    .as_mut()
                    .rust_mut()
                    .reading
                    .remove(&id)
                    .unwrap_or_default();
                let selected = reader.thread == Some(id);
                let (account, json, html, newest) = match result {
                    Ok(snapshot) if s.has_account(snapshot.0) => snapshot,
                    failure => {
                        let gone = matches!(failure, Ok(_) | Err(Error::NotFound(_)));
                        if gone {
                            reader
                                .as_mut()
                                .rust_mut()
                                .cache
                                .retain(|read| read.id != id);
                        } else if let Err(error) = failure {
                            log::warn!("could not read thread {}: {error}", id.0);
                        }
                        if selected {
                            let warm = !gone
                                && reader.shown == id.0 as f64
                                && reader
                                    .shown_account
                                    .is_some_and(|account| s.has_account(account));
                            if !warm {
                                reader.as_mut().show(None);
                                reader.mark_read_failure(id.0 as f64, "database");
                            }
                        }
                        return;
                    }
                };
                let dirty = pending.includes(account);
                let json = QString::from(json.as_str());
                let bytes = json.len() as usize * 2
                    + html
                        .values()
                        .map(|body| {
                            body.html.as_ref().map_or(0, String::len)
                                + body.text.as_ref().map_or(0, String::len)
                        })
                        .sum::<usize>();
                let read = Read {
                    id,
                    account,
                    dirty,
                    bytes,
                    json,
                    html,
                    newest,
                };
                {
                    let mut rust = reader.as_mut().rust_mut();
                    rust.cache.retain(|r| r.id != id);
                    // An oversized thread can be displayed without retaining another copy on leave.
                    if bytes <= SNAPSHOT_BYTES {
                        let mut used = bytes + rust.cache.iter().map(|r| r.bytes).sum::<usize>();
                        while used > SNAPSHOT_BYTES || rust.cache.len() >= READ_AHEAD {
                            used -= rust.cache.pop_front().unwrap().bytes;
                        }
                        if selected {
                            rust.cache.push_back(read.clone());
                        } else {
                            rust.cache.push_front(read.clone());
                        }
                    }
                }
                if selected {
                    reader.as_mut().mark_read_failure(-1.0, "");
                    reader.as_mut().show(Some(&read));
                    if dirty {
                        reader.read(id);
                    }
                } else {
                    reader.as_mut().prefetched(id.0 as f64);
                }
            });
        });
    }

    fn show(mut self: Pin<&mut Self>, read: Option<&Read>) {
        let shown = read.map_or(-1.0, |r| r.id.0 as f64);
        let json = read.map(|r| r.json.clone()).unwrap_or_default();
        let html = read.map(|r| Arc::clone(&r.html)).unwrap_or_default();
        let changed_html =
            !(Arc::ptr_eq(&self.html, &html) || self.html.is_empty() && html.is_empty());
        let changed_json = self.json != json;
        let changed_thread = self.shown != shown;
        {
            let mut rust = self.as_mut().rust_mut();
            rust.shown = shown;
            rust.shown_account = read.map(|r| r.account);
            rust.json = json;
            let state = &mut *rust;
            state.documents.retain_pending(
                std::iter::once(html.as_ref()).chain(state.cache.iter().map(|r| r.html.as_ref())),
            );
            rust.html = html;
            if changed_html {
                rust.html_revision = rust.html_revision.wrapping_add(1);
            }
        }
        if changed_json {
            self.as_mut().json_changed();
        }
        if changed_thread {
            self.as_mut().shown_changed();
        }
        if changed_html {
            self.html_revision_changed();
        }
    }
}
