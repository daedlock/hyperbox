//! `Composer` (QML singleton): new messages, replies and forwards into the Outbox. It
//! reads the original Message from the store, builds the Draft (`compose`), hands it to the sync
//! engine (undo window), takes it back on Undo, and shows the Outbox as JSON with its events.

mod draft_files;
pub(crate) mod drafts;
mod original_files;
mod people;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("clipboard_file.h");
        fn hyperbox_app_clipboard_attachments() -> QString;
        fn hyperbox_app_file_mime(path: &QString) -> QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // The Outbox, by send time: `[{ id, account, subject, to, sendAt, state, reason,
        // scheduled, cancelOnReply }]` with state queued | sending | failed.
        #[qproperty(QString, outbox_json, READ, NOTIFY, cxx_name = "outboxJson")]
        #[qproperty(QString, drafts_json, READ, NOTIFY, cxx_name = "draftsJson")]
        #[qproperty(QString, owned_drafts_json, READ, NOTIFY, cxx_name = "ownedDraftsJson")]
        type Composer = super::ComposerRust;

        #[qsignal]
        #[cxx_name = "draftSaved"]
        fn draft_saved(self: Pin<&mut Composer>, id: QString, revision: i32);
        #[qinvokable]
        #[cxx_name = "clipboardAttachments"]
        fn clipboard_attachments(self: &Composer) -> QString;
        #[qinvokable]
        #[cxx_name = "prepareDraftFile"]
        fn prepare_draft_file(self: &Composer, draft: &QString, file: &QString, name: &QString);
        #[qsignal]
        #[cxx_name = "draftFilePrepared"]
        fn draft_file_prepared(
            self: Pin<&mut Composer>,
            draft: QString,
            file: QString,
            path: QString,
            error: QString,
        );
        #[qsignal]
        #[cxx_name = "draftFilesSaved"]
        fn draft_files_saved(
            self: Pin<&mut Composer>,
            draft: QString,
            revision: i32,
            files: QString,
            notice: QString,
        );
        #[qsignal]
        #[cxx_name = "draftFailed"]
        fn draft_failed(self: Pin<&mut Composer>, id: QString, revision: i32, text: QString);
        #[qsignal]
        #[cxx_name = "draftOpened"]
        fn draft_opened(self: Pin<&mut Composer>, json: QString);
        #[qsignal]
        #[cxx_name = "draftOpenFailed"]
        fn draft_open_failed(self: Pin<&mut Composer>, text: QString);
        #[qinvokable]
        #[cxx_name = "newDraftId"]
        fn new_draft_id(self: &Composer) -> QString;
        /// The largest message (MB, as sent: files in base64) the account's provider sends.
        #[qinvokable]
        #[cxx_name = "sendLimit"]
        fn send_limit(self: &Composer, account: i64) -> i32;
        #[qinvokable]
        #[cxx_name = "saveDraft"]
        fn save_draft(self: &Composer, id: &QString, json: &QString, revision: i32);
        #[qinvokable]
        #[cxx_name = "discardDraft"]
        fn discard_draft(self: &Composer, id: &QString, revision: i32);
        #[qinvokable]
        #[cxx_name = "openDraft"]
        fn open_draft(self: &Composer, id: &QString);
        #[qinvokable]
        #[cxx_name = "openServerDraft"]
        fn open_server_draft(self: &Composer, message: f64);
        /// Waits a short time for the draft writes queued before it: empty when every draft is
        /// saved, else why not, for people.
        #[qinvokable]
        #[cxx_name = "flushDrafts"]
        fn flush_drafts(self: &Composer) -> QString;

        /// What the composer opens with (`compose::Start` as JSON), after `start`.
        #[qsignal]
        fn started(self: Pin<&mut Composer>, json: QString);
        /// The files of `message` that a reply or forward carries, after `started`:
        /// JSON `[{ name, mimeType, size, sourceUrl, contentId? }]`; an entry with `contentId`
        /// is an image its HTML shows. `error` is for people when they could not be read.
        #[qsignal]
        #[cxx_name = "originalFiles"]
        fn original_files(self: Pin<&mut Composer>, message: f64, json: QString, error: QString);
        /// The answer to loadQuote: the quote of a reply or the forwarded message as the editor's
        /// HTML and as plain text, or both empty when the original could not be read.
        #[qsignal]
        #[cxx_name = "quoteLoaded"]
        fn quote_loaded(
            self: Pin<&mut Composer>,
            kind: QString,
            message: f64,
            html: QString,
            text: QString,
        );
        /// After attachMessage: `json` is `{ account, from, subject, file: { name, mimeType,
        /// size, sourceUrl } }`, or empty with `error` for people.
        #[qsignal]
        #[cxx_name = "messageAttached"]
        fn message_attached(self: Pin<&mut Composer>, message: f64, json: QString, error: QString);
        /// The send with `key` is in the Outbox as `outbox`; `offline`: its Account is offline,
        /// so it waits for the network.
        #[qsignal]
        fn sent(self: Pin<&mut Composer>, key: i32, outbox: f64, offline: bool);
        /// The send with `key` did not reach the Outbox; `text` is for people.
        #[qsignal]
        fn refused(self: Pin<&mut Composer>, key: i32, text: QString);
        /// `outbox` is out of the Outbox again; `json` is its draft (`DraftView`).
        #[qsignal]
        fn undone(self: Pin<&mut Composer>, outbox: f64, json: QString);
        #[qsignal]
        #[cxx_name = "undoFailed"]
        fn undo_failed(self: Pin<&mut Composer>, outbox: f64, text: QString);
        /// A scheduled reply went back to the Drafts: `name` replied first ("Cancel if
        /// someone replies").
        #[qsignal]
        #[cxx_name = "repliedFirst"]
        fn replied_first(self: Pin<&mut Composer>, outbox: f64, subject: QString, name: QString);
        /// `outbox` left Hyperbox.
        #[qsignal]
        fn delivered(self: Pin<&mut Composer>, outbox: f64);
        /// The answer to readOutbox: `json` is `{ from, to, text, files: [{ name, size }] }`, or
        /// empty when the Message is no longer in the Outbox.
        #[qsignal]
        #[cxx_name = "outboxRead"]
        fn outbox_read(self: Pin<&mut Composer>, outbox: f64, json: QString);
        /// The quit action updated the queued messages in place.
        #[qsignal]
        #[cxx_name = "sentNow"]
        fn sent_now(self: Pin<&mut Composer>);

        #[qsignal]
        #[cxx_name = "sendNowFailed"]
        fn send_now_failed(self: Pin<&mut Composer>);

        /// The people for `suggest` and `searchPeople` changed: they are read at start and again
        /// after the mail changes.
        #[qsignal]
        #[cxx_name = "peopleLoaded"]
        fn people_loaded(self: Pin<&mut Composer>);

        /// Freeze or resume this message's undo window alongside its visible countdown.
        #[qinvokable]
        #[cxx_name = "setUndoHeld"]
        fn set_undo_held(self: &Composer, outbox: f64, held: bool);

        /// Opens a composition: `kind` is new | reply | replyAll | forward, `message` the
        /// Message it answers or forwards (-1 for new). Answers with `started`, and reads a
        /// change to the people for `suggest` that waits.
        #[qinvokable]
        fn start(self: &Composer, kind: &QString, message: f64);
        /// The quote that a reply (`kind` reply or replyAll) or a forward of `message` puts in its
        /// text when the person unfolds it. Answers with `quoteLoaded`.
        #[qinvokable]
        #[cxx_name = "loadQuote"]
        fn load_quote(self: &Composer, kind: &QString, message: f64);
        /// The quote of a reply to `message` that holds only `selected`, the text the person
        /// selected in the reader. Answers with `quoteLoaded`, kind "selection" (both parts empty
        /// when the Message is gone or nothing but white space is selected).
        #[qinvokable]
        #[cxx_name = "loadSelectionQuote"]
        fn load_selection_quote(self: &Composer, message: f64, selected: &QString);
        /// A snippet's `text` with its variables filled from `values` (a JSON object of
        /// strings: compose::snippets::fill). `html`: the text is the editor's HTML.
        #[qinvokable]
        #[cxx_name = "fillSnippet"]
        fn fill_snippet(self: &Composer, text: &QString, values: &QString, html: bool) -> QString;
        /// Forward as attachment: downloads `message` and makes it a `.eml` file for a new
        /// message. Answers with `messageAttached`.
        #[qinvokable]
        #[cxx_name = "attachMessage"]
        fn attach_message(self: &Composer, message: f64);
        /// What may be wrong with a composition before it is sent (`compose::checks::Check` as
        /// JSON): a JSON list of sentences for people, empty when nothing is.
        #[qinvokable]
        #[cxx_name = "sendProblems"]
        fn send_problems(self: &Composer, json: &QString) -> QString;
        /// The domains of "Mark addresses outside my domains" as a JSON list: the ones `typed`
        /// names, else those of the accounts' own addresses without public mail services.
        #[qinvokable]
        #[cxx_name = "internalDomains"]
        fn internal_domains(self: &Composer, typed: &QString) -> QString;
        /// Whether `email` is outside `domains` (a JSON list from internalDomains): its chip
        /// shows the warning tone. False for an empty list.
        #[qinvokable]
        #[cxx_name = "isExternal"]
        fn is_external(self: &Composer, email: &QString, domains: &QString) -> bool;
        /// Puts a composition (`compose::Request` as JSON) in the Outbox. Answers with `sent` or
        /// `refused` and the same `key`.
        #[qinvokable]
        fn send(self: &Composer, key: i32, json: &QString);
        /// Takes `outbox` back (Undo send, or Edit for a failed one). Answers with `undone` or
        /// `undoFailed`.
        #[qinvokable]
        fn undo(self: &Composer, outbox: f64);
        /// People for the To field that match `text` (every word, without case and accents),
        /// without the addresses in `exclude` (a JSON list): `[{ label, hint, name, email }]` as
        /// JSON, best first.
        #[qinvokable]
        fn suggest(self: &Composer, text: &QString, exclude: &QString) -> QString;
        /// Reads a change to the people for `suggest` that waits, without a composition: the
        /// search field's From and To pickers.
        #[qinvokable]
        #[cxx_name = "loadPeople"]
        fn load_people(self: &Composer);
        /// People for the search field's From and To: those that match `text`, or the people
        /// you write to most when it is empty. JSON as `suggest`.
        #[qinvokable]
        #[cxx_name = "searchPeople"]
        fn search_people(self: &Composer, text: &QString) -> QString;
        /// HTML from the clipboard as the editor's own HTML, with only the formats a mail keeps.
        #[qinvokable]
        #[cxx_name = "cleanHtml"]
        fn clean_html(self: &Composer, html: &QString) -> QString;
        /// The editor's HTML as the text of plain text mode: lists, links and quotes as text.
        #[qinvokable]
        #[cxx_name = "plainText"]
        fn plain_text(self: &Composer, html: &QString) -> QString;
        /// What the editor's HTML loses as plain text: JSON `{ marks: ["bold", …], links: n }`
        /// (the marks: bold, italic, underline, strike, code).
        #[qinvokable]
        #[cxx_name = "plainLoss"]
        fn plain_loss(self: &Composer, html: &QString) -> QString;
        /// Typed or pasted addresses (`Lina <lina@example.com>, b@example.com`) as recipient
        /// chips, JSON `[{ name, email, field, invalid }]`.
        #[qinvokable]
        fn recipients(self: &Composer, text: &QString) -> QString;
        /// Reads an Outbox Message for the Outbox reader, and leaves it queued. Answers with
        /// outboxRead.
        #[qinvokable]
        #[cxx_name = "readOutbox"]
        fn read_outbox(self: &Composer, outbox: f64);
        /// Makes this Outbox row due now. An unsuccessful retry emits undoFailed.
        #[qinvokable]
        fn retry(self: &Composer, outbox: f64);
        /// Gives this queued Outbox row a new send time (Unix seconds). A refusal emits
        /// undoFailed.
        #[qinvokable]
        fn reschedule(self: &Composer, outbox: f64, at: f64);
        /// The undo send time from now on, in seconds; 0 sends at once.
        #[qinvokable]
        #[cxx_name = "setUndoWindow"]
        fn set_undo_window(self: &Composer, seconds: i32);
        /// Sends every queued Outbox Message at once, without the rest of its undo window: the
        /// quit warning's "Send now and quit". Answers with sentNow or sendNowFailed.
        #[qinvokable]
        #[cxx_name = "sendNow"]
        fn send_now(self: &Composer);
    }

    impl cxx_qt::Initialize for Composer {}
    impl cxx_qt::Threading for Composer {}
}

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QDateTime, QString, QTimeZone};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{AccountId, MessageId, SubmitBackend, Timestamp};
use hyperbox_sync::{AccountState, Event, OutboxId, OutboxState, RepliedFirst, Watch};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{Notify, broadcast::error::RecvError, mpsc};

use crate::compose::rich::Rich;
use crate::compose::{Contacts, Kind, Recipient, Request, Start, sender};
use crate::outbox::{OutboxBody, OutboxView};
use crate::service::{Service, service};

/// Suggestions shown under To.
const SUGGESTIONS: usize = 6;
/// People in the search field's From and To picker.
const SEARCH_PEOPLE: usize = 5;

pub struct ComposerRust {
    outbox_json: QString,
    drafts_json: QString,
    owned_drafts_json: QString,
    contacts: Arc<Contacts>,
    /// Asks the people task (`people::run`) to read a change that waits.
    people_wake: Arc<Notify>,
    outbox_actions: Option<mpsc::UnboundedSender<OutboxAction>>,
}

impl Default for ComposerRust {
    fn default() -> Self {
        Self {
            outbox_json: QString::from("[]"),
            drafts_json: QString::from("[]"),
            owned_drafts_json: QString::from("[]"),
            contacts: Arc::default(),
            people_wake: Arc::default(),
            outbox_actions: None,
        }
    }
}

/// Every Account's address and alias: never a recipient of a reply.
fn own_addresses(s: &Service) -> Vec<String> {
    sender::own_addresses(&s.accounts())
}

/// GUI events arrive in order, including Undo immediately followed by a hover release
/// as its toast closes. Run them in that same order on the engine.
enum OutboxAction {
    Hold(OutboxId, bool),
    Undo(OutboxId),
    Retry(OutboxId),
    Reschedule(OutboxId, Timestamp),
    /// Someone replied before a scheduled reply that cancels then: back to the Drafts.
    RepliedFirst(RepliedFirst),
    SendWaiting,
    Editor(drafts::Action),
    RefreshDrafts,
    Send(i32, String),
}

async fn run_outbox_actions(
    s: &Service,
    qt: CxxQtThread<qobject::Composer>,
    mut actions: mpsc::UnboundedReceiver<OutboxAction>,
) {
    let mut editors = drafts::Worker::default();
    drafts::refresh(s, &qt).await;
    drafts::refresh_owned(s, &qt).await;
    // Held while the app was closed, or before this run took them.
    match s.engine.replied_first().await {
        Ok(held) => {
            for replied in held {
                back_to_drafts(s, &qt, replied).await;
            }
        }
        Err(e) => log::warn!("the replied scheduled mail did not load: {e}"),
    }
    while let Some(action) = actions.recv().await {
        let result = match action {
            OutboxAction::RepliedFirst(replied) => {
                back_to_drafts(s, &qt, replied).await;
                continue;
            }
            OutboxAction::RefreshDrafts => {
                drafts::refresh(s, &qt).await;
                drafts::refresh_owned(s, &qt).await;
                continue;
            }
            OutboxAction::Editor(action) => {
                editors.run(action, s, &qt).await;
                continue;
            }
            OutboxAction::Send(key, json) => {
                let result = if serde_json::from_str::<serde_json::Value>(&json)
                    .ok()
                    .and_then(|v| v["draftId"].as_str().map(str::to_owned))
                    .is_some_and(|id| editors.failures.contains(&id))
                {
                    Err(Error::Storage(
                        "The draft was not saved. Try saving before sending.".into(),
                    ))
                } else {
                    send_composition(s, &json).await
                };
                drafts::refresh(s, &qt).await;
                qt.queue(move |composer| match result {
                    Ok((id, offline)) => composer.sent(key, id.0 as f64, offline),
                    Err(e) => composer.refused(key, QString::from(e.to_string().as_str())),
                })
            }
            OutboxAction::Hold(id, held) => {
                if let Err(e) = s.engine.set_undo_held(id, held).await {
                    log::warn!("could not change the undo window: {e}");
                }
                continue;
            }
            OutboxAction::Undo(id) => {
                let draft = s.engine.undo_editor(id, drafts::from_mime).await;
                drafts::refresh(s, &qt).await;
                qt.queue(move |composer| match draft {
                    Ok(json) => composer.undone(id.0 as f64, QString::from(json.as_str())),
                    Err(e) => {
                        composer.undo_failed(id.0 as f64, QString::from(too_late(e).as_str()))
                    }
                })
            }
            OutboxAction::Retry(id) => {
                let Err(e) = s.engine.send_now(id).await else {
                    continue;
                };
                qt.queue(move |composer| {
                    composer.undo_failed(id.0 as f64, QString::from(too_late(e).as_str()))
                })
            }
            OutboxAction::Reschedule(id, at) => {
                let Err(e) = s.engine.reschedule(id, at).await else {
                    continue;
                };
                qt.queue(move |composer| {
                    composer.undo_failed(id.0 as f64, QString::from(too_late(e).as_str()))
                })
            }
            OutboxAction::SendWaiting => {
                let result = s.engine.send_all_queued_now().await;
                qt.queue(move |composer| match result {
                    Ok(()) => composer.sent_now(),
                    Err(e) => {
                        log::error!("could not send the queued messages: {e}");
                        composer.send_now_failed()
                    }
                })
            }
        };
        if result.is_err() {
            break;
        }
    }
}

/// Takes a held scheduled reply back to the Drafts, and says who replied first. A Message
/// already gone (an earlier run took it) says nothing.
async fn back_to_drafts(s: &Service, qt: &CxxQtThread<qobject::Composer>, replied: RepliedFirst) {
    let id = replied.outbox;
    match s.engine.undo_editor(id, drafts::from_mime).await {
        Ok(_) => {
            drafts::refresh(s, qt).await;
            let name = crate::view::display_name(&replied.from);
            let _ = qt.queue(move |composer| {
                composer.replied_first(
                    id.0 as f64,
                    QString::from(replied.subject.as_str()),
                    QString::from(name.as_str()),
                )
            });
        }
        Err(Error::NotFound(_)) => {}
        Err(e) => log::warn!("a replied scheduled mail stays in the Outbox: {e}"),
    }
}

/// What a send watches for (`Watch`), from the composer's JSON: `remindAt` (Unix seconds) and
/// `cancelOnReply`.
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SendWatch {
    remind_at: Option<Timestamp>,
    cancel_on_reply: bool,
}

/// An undo or a retry that came too late, for people.
fn too_late(e: Error) -> String {
    match e {
        Error::NotFound(_) => "It has already left.".to_string(),
        Error::Invalid(_) => "It is sending now.".to_string(),
        e => e.to_string(),
    }
}

/// The local time zone's offset from UTC at `secs` (summer time included).
fn local_offset(secs: Timestamp) -> i32 {
    let utc = QDateTime::from_secs_since_epoch(secs, &QTimeZone::utc());
    QTimeZone::system_time_zone().offset_from_utc(&utc)
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

impl cxx_qt::Initialize for qobject::Composer {
    fn initialize(mut self: Pin<&mut Self>) {
        let (tx, rx) = mpsc::unbounded_channel();
        self.as_mut().rust_mut().outbox_actions = Some(tx.clone());
        service().spawn(run_outbox_actions(service(), self.qt_thread(), rx));
        let wake = Arc::clone(&self.people_wake);
        service().spawn(people::run(service(), self.qt_thread(), wake));
        let qt = self.qt_thread();
        let s = service();
        let mut events = s.engine.events();
        s.spawn(async move {
            // The Outbox from an earlier run, then again after every Outbox change.
            let mut event: Option<(OutboxId, OutboxState)> = None;
            loop {
                let snapshot = match s.engine.outbox().await {
                    Ok(items) => Some(to_json(
                        &items.iter().map(OutboxView::new).collect::<Vec<_>>(),
                    )),
                    Err(e) => {
                        log::warn!("the outbox did not load: {e}");
                        None
                    }
                };
                let sent = qt.queue(move |mut composer| {
                    if let Some(json) = snapshot {
                        composer.as_mut().set_outbox(json);
                    }
                    if let Some((id, OutboxState::Sent)) = event {
                        composer.delivered(id.0 as f64);
                    }
                });
                if sent.is_err() {
                    return;
                }
                event = loop {
                    match events.recv().await {
                        Ok(Event::Outbox { id, state, .. }) => break Some((id, state)),
                        Ok(Event::DraftsChanged { .. }) => {
                            let _ = tx.send(OutboxAction::RefreshDrafts);
                            continue;
                        }
                        Ok(Event::RepliedFirst(replied)) => {
                            let _ = tx.send(OutboxAction::RepliedFirst(replied));
                            continue;
                        }
                        Err(RecvError::Lagged(_)) => {
                            let _ = tx.send(OutboxAction::RefreshDrafts);
                            break None;
                        }
                        Ok(_) => continue,
                        Err(RecvError::Closed) => return,
                    }
                };
            }
        });
    }
}

impl qobject::Composer {
    fn send_limit(&self, account: i64) -> i32 {
        let limit = match service().account(AccountId(account)) {
            Some(a) => {
                let host = match &a.submit.backend {
                    SubmitBackend::Smtp(smtp) => Some(smtp.endpoint.host.as_str()),
                    _ => None,
                };
                hyperbox_providers::send_limit_mb(a.profile, host)
            }
            None => hyperbox_providers::DEFAULT_SEND_LIMIT_MB,
        };
        limit.try_into().unwrap_or(i32::MAX)
    }

    fn set_outbox(mut self: Pin<&mut Self>, json: String) {
        let json = QString::from(json.as_str());
        if self.outbox_json != json {
            self.as_mut().rust_mut().outbox_json = json;
            self.outbox_json_changed();
        }
    }

    fn start(&self, kind: &QString, message: f64) {
        self.people_wake.notify_waiters();
        let kind = Kind::parse(&kind.to_string());
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let own = own_addresses(s);
            let original = match (kind, message >= 0.0) {
                (Some(Kind::New), _) => Ok(None),
                (Some(_), true) => s
                    .engine
                    .read(move |store| store.message(MessageId(message as i64)))
                    .await
                    .map(Some),
                _ => Err(Error::Invalid("Nothing to reply to.".into())),
            };
            let start = original.as_ref().map(|original| match (kind, original) {
                (Some(kind), Some((_, meta, _))) => {
                    let own: Vec<&str> = own.iter().map(String::as_str).collect();
                    let from = s
                        .account(meta.account)
                        .map(|a| sender::reply_from(&a, meta))
                        .unwrap_or_default();
                    Start::of(kind, meta, &own, from)
                }
                _ => Start::new_message(),
            });
            let queued = match start {
                Ok(start) => {
                    let json = to_json(&start);
                    qt.queue(move |composer| composer.started(QString::from(json.as_str())))
                }
                Err(e) => {
                    log::warn!("the composer did not open: {e}");
                    Ok(())
                }
            };
            if queued.is_err() {
                return;
            }
            if let Ok(Some((_, meta, body))) = &original
                && !meta.attachments.is_empty()
            {
                let (json, error) = match original_files::read(s, meta, body).await {
                    Ok(files) => (to_json(&files), String::new()),
                    Err(e) => (
                        "[]".to_string(),
                        format!("The original’s files did not load: {e}"),
                    ),
                };
                // The composer may be gone; then nobody waits for these files.
                let _ = qt.queue(move |composer| {
                    composer.original_files(message, QString::from(&json), QString::from(&error))
                });
            }
        });
    }

    fn load_quote(&self, kind: &QString, message: f64) {
        let name = kind.to_string();
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let quote = match Kind::parse(&name) {
                Some(kind @ (Kind::Reply | Kind::ReplyAll | Kind::ReplyList | Kind::Forward))
                    if message >= 0.0 =>
                {
                    s.engine
                        .read(move |store| store.message(MessageId(message as i64)))
                        .await
                        .map_err(|e| log::warn!("the quote did not load: {e}"))
                        .ok()
                        .and_then(|(_, meta, body)| {
                            crate::compose::quote(kind, &meta, &body, local_offset(meta.date))
                        })
                }
                _ => None,
            };
            let (html, text) =
                quote.map_or_else(Default::default, |rich| (rich.editor_html(), rich.text()));
            let _ = qt.queue(move |composer| {
                composer.quote_loaded(
                    QString::from(&name),
                    message,
                    QString::from(&html),
                    QString::from(&text),
                )
            });
        });
    }

    fn load_selection_quote(&self, message: f64, selected: &QString) {
        let selected = selected.to_string();
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let quote = match message >= 0.0 {
                true => s
                    .engine
                    .read(move |store| store.message(MessageId(message as i64)))
                    .await
                    .map_err(|e| log::warn!("the selection quote did not load: {e}"))
                    .ok()
                    .and_then(|(_, meta, _)| {
                        crate::compose::selection_quote(&meta, &selected, local_offset(meta.date))
                    }),
                false => None,
            };
            let (html, text) =
                quote.map_or_else(Default::default, |rich| (rich.editor_html(), rich.text()));
            let _ = qt.queue(move |composer| {
                composer.quote_loaded(
                    QString::from("selection"),
                    message,
                    QString::from(&html),
                    QString::from(&text),
                )
            });
        });
    }

    fn fill_snippet(&self, text: &QString, values: &QString, html: bool) -> QString {
        let values: HashMap<String, String> =
            serde_json::from_str(&values.to_string()).unwrap_or_default();
        QString::from(crate::compose::snippets::fill(&text.to_string(), &values, html).as_str())
    }

    fn attach_message(&self, message: f64) {
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let result = async {
                let (_, meta, _) = s
                    .engine
                    .read(move |store| store.message(MessageId(message as i64)))
                    .await?;
                let file = original_files::message_file(s, &meta).await?;
                let from = s
                    .account(meta.account)
                    .map(|a| sender::reply_from(&a, &meta))
                    .unwrap_or_default();
                Ok::<_, Error>(json!({
                    "account": meta.account.0,
                    "from": from,
                    "subject": crate::compose::forward_subject(&meta.subject),
                    "file": file,
                }))
            }
            .await;
            let (json, error) = match result {
                Ok(value) => (value.to_string(), String::new()),
                Err(e) => {
                    log::warn!("forward as attachment: {e}");
                    let text = match e {
                        Error::Offline(_) => {
                            "Connect to the internet to forward this message as an attachment."
                        }
                        Error::NotFound(_) => "This message is no longer on the server.",
                        _ => "Hyperbox could not download the message. Try again.",
                    };
                    (String::new(), text.to_string())
                }
            };
            let _ = qt.queue(move |composer| {
                composer.message_attached(message, QString::from(&json), QString::from(&error))
            });
        });
    }

    fn send_problems(&self, json: &QString) -> QString {
        let problems = serde_json::from_str(&json.to_string())
            .map(|check| crate::compose::checks::problems(&check))
            .unwrap_or_else(|e| {
                log::warn!("the pre-send checks could not read the composition: {e}");
                Vec::new()
            });
        QString::from(to_json(&problems).as_str())
    }

    fn internal_domains(&self, typed: &QString) -> QString {
        let own = own_addresses(service());
        let domains = crate::compose::checks::internal_domains(&typed.to_string(), &own);
        QString::from(to_json(&domains).as_str())
    }

    fn is_external(&self, email: &QString, domains: &QString) -> bool {
        let domains: Vec<String> = serde_json::from_str(&domains.to_string()).unwrap_or_default();
        crate::compose::checks::is_external(&email.to_string(), &domains)
    }

    fn send(&self, key: i32, json: &QString) {
        self.queue_outbox(OutboxAction::Send(key, json.to_string()));
    }

    fn undo(&self, outbox: f64) {
        self.queue_outbox(OutboxAction::Undo(OutboxId(outbox as i64)));
    }

    fn queue_outbox(&self, action: OutboxAction) {
        if let Some(sender) = &self.outbox_actions {
            let _ = sender.send(action);
        }
    }

    fn set_undo_held(&self, outbox: f64, held: bool) {
        self.queue_outbox(OutboxAction::Hold(OutboxId(outbox as i64), held));
    }

    fn load_people(&self) {
        self.people_wake.notify_waiters();
    }

    fn set_contacts(mut self: Pin<&mut Self>, contacts: Arc<Contacts>) {
        self.as_mut().rust_mut().contacts = contacts;
        self.people_loaded();
    }

    fn search_people(&self, text: &QString) -> QString {
        let text = text.to_string();
        let people = if text.trim().is_empty() {
            self.contacts.top(SEARCH_PEOPLE)
        } else {
            self.contacts.suggest(&text, &[], SEARCH_PEOPLE)
        };
        QString::from(to_json(&people).as_str())
    }

    fn suggest(&self, text: &QString, exclude: &QString) -> QString {
        let exclude: Vec<String> = serde_json::from_str(&exclude.to_string()).unwrap_or_default();
        let people = self
            .contacts
            .suggest(&text.to_string(), &exclude, SUGGESTIONS);
        QString::from(to_json(&people).as_str())
    }

    fn clean_html(&self, html: &QString) -> QString {
        QString::from(Rich::parse(&html.to_string()).editor_html().as_str())
    }

    fn plain_text(&self, html: &QString) -> QString {
        QString::from(Rich::parse(&html.to_string()).text().as_str())
    }

    fn plain_loss(&self, html: &QString) -> QString {
        let (marks, links) = Rich::parse(&html.to_string()).formats();
        QString::from(
            serde_json::json!({ "marks": marks, "links": links })
                .to_string()
                .as_str(),
        )
    }

    fn recipients(&self, text: &QString) -> QString {
        QString::from(to_json(&Recipient::typed_list(&text.to_string())).as_str())
    }

    fn retry(&self, outbox: f64) {
        self.queue_outbox(OutboxAction::Retry(OutboxId(outbox as i64)));
    }

    fn reschedule(&self, outbox: f64, at: f64) {
        self.queue_outbox(OutboxAction::Reschedule(
            OutboxId(outbox as i64),
            at as Timestamp,
        ));
    }

    fn set_undo_window(&self, seconds: i32) {
        let seconds = u64::try_from(seconds).unwrap_or(0);
        service()
            .engine
            .set_undo_window(std::time::Duration::from_secs(seconds));
    }

    fn read_outbox(&self, outbox: f64) {
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let json = match s.engine.outbox_draft(OutboxId(outbox as i64)).await {
                Ok(draft) => to_json(&OutboxBody::new(&draft)),
                Err(e) => {
                    if !matches!(e, Error::NotFound(_)) {
                        log::warn!("the Outbox message could not be read: {e}");
                    }
                    String::new()
                }
            };
            qt.queue(move |composer| composer.outbox_read(outbox, QString::from(json.as_str())))
                .ok();
        });
    }

    fn send_now(&self) {
        self.queue_outbox(OutboxAction::SendWaiting);
    }
}

async fn send_composition(
    s: &Service,
    json: &str,
) -> hyperbox_core::contract::Result<(OutboxId, bool)> {
    let state: serde_json::Value = serde_json::from_str(json)
        .map_err(|_| Error::Invalid("Could not read the draft.".into()))?;
    let key = state
        .get("draftId")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    if let Some(key) = &key {
        let editor = s.engine.editor(key.clone(), None).await?;
        if let Some(json) = editor {
            let saved: serde_json::Value = serde_json::from_str(&json)
                .map_err(|_| Error::Invalid("Could not read the draft.".into()))?;
            if saved["attachments"]
                .as_array()
                .is_some_and(|files| files.iter().any(|f| f["state"] == "unreadable"))
            {
                return Err(Error::Invalid(
                    "Remove or replace the unreadable file before sending.".into(),
                ));
            }
        }
    }
    let watch: SendWatch = serde_json::from_value(state.clone()).unwrap_or_default();
    let request: Request = serde_json::from_value(state)
        .map_err(|_| Error::Invalid("Could not read the draft.".into()))?;
    let account = AccountId(request.account);
    let Some(record) = s.account(account) else {
        return Err(Error::Invalid("Choose an account to send from.".into()));
    };
    let message = (request.message >= 0).then_some(MessageId(request.message));
    let original = match message {
        Some(id) => Some(s.engine.read(move |store| store.message(id)).await?),
        None => None,
    };
    let offset = original
        .as_ref()
        .map_or(0, |(_, meta, _)| local_offset(meta.date));
    let mut draft = request
        .draft(original.as_ref().map(|(_, m, b)| (m, b)), offset)
        .map_err(Error::Invalid)?;
    draft.from = Some(sender::from(&record, request.from.as_deref()));
    // A reply keeps its provider thread and marks the original answered; a reply
    // from another Account is a new Message to the same people.
    let reply = original
        .filter(|(_, meta, _)| request.kind.is_reply() && meta.account == account)
        .map(|(_, meta, _)| meta.id);
    let watch = Watch {
        remind_at: watch.remind_at,
        cancel_on_reply: watch.cancel_on_reply,
    };
    let id = if let Some(key) = key {
        s.engine
            .send_editor(key, account, draft, reply, request.at, watch)
            .await?
    } else {
        s.engine
            .send_watched(account, draft, reply, request.at, watch)
            .await?
    };
    let offline = matches!(
        s.engine.account_state(account),
        Some(AccountState::Offline(_))
    );
    Ok((id, offline))
}
