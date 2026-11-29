//! `ThreadListModel`: a mailbox (a View, HB-059) or a search from the store, as a Qt list model
//! for `ListPane`. Its counts come from the store's count call (contract v9), not from the rows.
//! Pages load off the GUI thread (`fetchMore`) on the app's own read connection (docs/adr/0008).
//! When the engine reports changed Threads, the loaded rows reload (at most a few times a second
//! during a sync) and change in place by Thread id (insert, remove, move, data changed), so the
//! scroll position and the current row stay. Archive and trash take a row out at once.
//! Roles have `ThreadRow`'s property names.
//!
//! Views read local rows first. Provider-backed folders refresh on open and page from their
//! own server cursors. IMAP virtual Starred and Archive are local searches over synced mail.

mod display;
mod selection;
mod server_search;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(
            QString,
            draft_headers_json,
            READ,
            NOTIFY,
            cxx_name = "draftHeadersJson"
        )]
        #[qproperty(i32, unread_count, READ, NOTIFY, cxx_name = "unreadCount")]
        #[qproperty(i32, thread_count, READ, NOTIFY, cxx_name = "threadCount")]
        // The Threads the list shows with its "Show only" filters (kept rows too); equal to
        // `threadCount` without a filter ("1 of 16 threads").
        #[qproperty(i32, shown_count, READ, NOTIFY, cxx_name = "shownCount")]
        // The groups in list order, [{ key, name, count }], for the section headers; [] when
        // the list is not grouped.
        #[qproperty(QString, groups_json, READ, NOTIFY, cxx_name = "groupsJson")]
        #[qproperty(bool, folder_loading, READ, NOTIFY, cxx_name = "folderLoading")]
        #[qproperty(
            QString,
            folder_requests_json,
            READ,
            NOTIFY,
            cxx_name = "folderRequestsJson"
        )]
        #[qproperty(QString, folder_error, READ, NOTIFY, cxx_name = "folderError")]
        // Why no more rows come at the list's end (ListEnd, old-mail.md O2–O10), as JSON:
        // `{ state, account, signIn, accountId, provider, retryAt }`; `state` is loading, end,
        // offline, error, busy or signin, or empty while older rows still load on scroll.
        #[qproperty(QString, list_end_json, READ, NOTIFY, cxx_name = "listEndJson")]
        // A search: the Messages in its accounts whose body is not here yet (old-mail.md S2).
        #[qproperty(i32, missing_bodies, READ, NOTIFY, cxx_name = "missingBodies")]
        // A search is active (the list shows its results, not the Unified Inbox).
        #[qproperty(bool, searching, READ, NOTIFY)]
        // Why the search text is not a valid query, for people; empty when it is.
        #[qproperty(QString, query_error, READ, NOTIFY, cxx_name = "queryError")]
        #[qproperty(
            QString,
            server_search_json,
            READ,
            NOTIFY,
            cxx_name = "serverSearchJson"
        )]
        // Multi-select: the checked Threads (see `selection_text`) and how many.
        #[qproperty(QString, selection_json, READ, NOTIFY, cxx_name = "selectionJson")]
        #[qproperty(i32, checked_count, READ, NOTIFY, cxx_name = "checkedCount")]
        type ThreadListModel = super::ThreadListModelRust;
    }

    impl cxx_qt::Initialize for ThreadListModel {}
    impl cxx_qt::Threading for ThreadListModel {}

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        fn begin_insert_rows(
            self: Pin<&mut ThreadListModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        fn end_insert_rows(self: Pin<&mut ThreadListModel>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        fn begin_remove_rows(
            self: Pin<&mut ThreadListModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        fn end_remove_rows(self: Pin<&mut ThreadListModel>);
        #[inherit]
        #[cxx_name = "beginMoveRows"]
        fn begin_move_rows(
            self: Pin<&mut ThreadListModel>,
            source_parent: &QModelIndex,
            source_first: i32,
            source_last: i32,
            destination_parent: &QModelIndex,
            destination_child: i32,
        ) -> bool;
        #[inherit]
        #[cxx_name = "endMoveRows"]
        fn end_move_rows(self: Pin<&mut ThreadListModel>);
        #[inherit]
        fn index(
            self: &ThreadListModel,
            row: i32,
            column: i32,
            parent: &QModelIndex,
        ) -> QModelIndex;

        #[cxx_name = "dataChanged"]
        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut ThreadListModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        #[cxx_override]
        fn data(self: &ThreadListModel, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ThreadListModel) -> QHash_i32_QByteArray;
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ThreadListModel, parent: &QModelIndex) -> i32;
        #[cxx_override]
        #[cxx_name = "canFetchMore"]
        fn can_fetch_more(self: &ThreadListModel, parent: &QModelIndex) -> bool;
        #[cxx_override]
        #[cxx_name = "fetchMore"]
        fn fetch_more(self: Pin<&mut ThreadListModel>, parent: &QModelIndex);

        /// The list is near its end (within 100 px, as in GNOME Geary): the next stored page, or
        /// older mail from the server when the store has no more. Does nothing while a load runs.
        #[qinvokable]
        #[cxx_name = "loadMore"]
        fn load_more(self: Pin<&mut ThreadListModel>);

        /// Read the next local page while locating a notification target.
        #[qinvokable]
        #[cxx_name = "loadMoreCached"]
        fn load_more_cached(self: Pin<&mut ThreadListModel>) -> bool;

        /// Retries a visible account or, for -1, failed reads in the current scope.
        #[qinvokable]
        #[cxx_name = "retryFolder"]
        fn retry_folder(self: Pin<&mut ThreadListModel>, account: f64);

        /// Shows the Threads that match what people typed (`from:lina flight`), in the view's
        /// scope; empty text shows the view again.
        #[qinvokable]
        #[cxx_name = "setQuery"]
        fn set_query(self: Pin<&mut ThreadListModel>, text: &QString);

        #[qinvokable]
        #[cxx_name = "searchServer"]
        fn search_server(self: Pin<&mut ThreadListModel>);

        #[qinvokable]
        #[cxx_name = "moreServerResults"]
        fn more_server_results(self: Pin<&mut ThreadListModel>);

        /// Shows a mailbox (HB-059): `account` is an Account id, or -1 for all Accounts;
        /// `mailbox` is `inbox`, `starred`, `sent`, `drafts`, `archive`, `spam` or `trash`;
        /// a `folder` name, when not empty, shows that Folder instead.
        #[qinvokable]
        #[cxx_name = "setView"]
        fn set_view(
            self: Pin<&mut ThreadListModel>,
            account: f64,
            mailbox: &QString,
            folder: &QString,
        );

        /// View options (HB-132) for the mailbox on screen: `group` is none, date, sender or
        /// account; `filters` the "Show only" names (unread, starred, files) joined by commas.
        /// A filter change reads the store again; a grouping change only orders the rows.
        #[qinvokable]
        #[cxx_name = "setDisplay"]
        fn set_display(self: Pin<&mut ThreadListModel>, group: &QString, filters: &QString);

        /// The local starts of today, yesterday, this week and last week (Unix seconds), for
        /// the date groups. QML sets them, and again after midnight.
        #[qinvokable]
        #[cxx_name = "setDayStarts"]
        fn set_day_starts(
            self: Pin<&mut ThreadListModel>,
            today: f64,
            yesterday: f64,
            week: f64,
            last_week: f64,
        );

        /// The Thread id of `row` (for actions), or -1.
        #[qinvokable]
        #[cxx_name = "threadId"]
        fn thread_id(self: &ThreadListModel, row: i32) -> f64;

        /// The row of the Thread with this id, or -1 when the list does not show it.
        #[qinvokable]
        #[cxx_name = "rowOf"]
        fn row_of(self: &ThreadListModel, thread: f64) -> i32;

        /// Archives the Thread: its row goes at once, the engine follows (local-first).
        #[qinvokable]
        fn archive(self: Pin<&mut ThreadListModel>, thread: f64);
        /// Moves the Thread to the trash: its row goes at once, the engine follows.
        #[qinvokable]
        fn trash(self: Pin<&mut ThreadListModel>, thread: f64);
        /// Moves the Thread to the Folder `destination` and out of `source` (-1: none): its row
        /// goes at once, the engine follows. A Thread the view still holds comes back with the
        /// next reload.
        #[qinvokable]
        #[cxx_name = "moveTo"]
        fn move_to(self: Pin<&mut ThreadListModel>, thread: f64, destination: f64, source: f64);

        /// Multi-select: checks or unchecks the Thread of `row` (X, a checkbox, Ctrl click).
        #[qinvokable]
        #[cxx_name = "toggleChecked"]
        fn toggle_checked(self: Pin<&mut ThreadListModel>, row: i32);
        /// Checks the rows from the anchor to `to` (Shift J, Shift K, Shift click); `from` is
        /// the anchor when there is none.
        #[qinvokable]
        #[cxx_name = "checkRange"]
        fn check_range(self: Pin<&mut ThreadListModel>, from: i32, to: i32);
        /// A drag over the checkboxes starts at `row`: it checks rows when that row is not
        /// checked, and unchecks them when it is.
        #[qinvokable]
        #[cxx_name = "beginCheckDrag"]
        fn begin_check_drag(self: Pin<&mut ThreadListModel>, row: i32);
        /// The drag reached `row`: the rows from its start to `row` take its state; rows it left
        /// have their state from before the drag.
        #[qinvokable]
        #[cxx_name = "checkDragTo"]
        fn check_drag_to(self: Pin<&mut ThreadListModel>, row: i32);
        /// Checks every row in the list (Ctrl A).
        #[qinvokable]
        #[cxx_name = "checkAll"]
        fn check_all(self: Pin<&mut ThreadListModel>);
        #[qinvokable]
        #[cxx_name = "clearChecked"]
        fn clear_checked(self: Pin<&mut ThreadListModel>);

        /// The rows of the view are on screen: after the first read of a new view, and after
        /// each reload.
        #[qsignal]
        fn loaded(self: Pin<&mut ThreadListModel>);

        /// A short message for a toast: an action the engine refused (its row came back).
        #[qsignal]
        fn notice(self: Pin<&mut ThreadListModel>, text: QString);
    }
}

use std::collections::{HashMap, HashSet};
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{AccountId, FolderId, ThreadId, ThreadRow};
use hyperbox_core::contract::query::{Query, Term};
use hyperbox_core::contract::source::SyncCursor;
use hyperbox_core::contract::store::{Count, Page, Store};
use hyperbox_sync::{AccountState, Event};
use tokio::sync::broadcast::error::RecvError;

use crate::mailbox::{self, Mailbox};
use crate::service::{Service, service};
use crate::view;

/// Rows per page.
const PAGE: u32 = 50;
/// The most missing bodies the search footer counts (its tooltip says "10000 messages left").
const MISSING_COUNT: u32 = 10_000;
/// Qt::UserRole: custom roles start here.
const USER_ROLE: i32 = 0x0100;

/// The roles, in order from Qt::UserRole. The names are ThreadRow's property names.
#[derive(Clone, Copy)]
enum Role {
    ThreadId,
    From,
    Subject,
    Snippet,
    Date,
    Account,
    Count,
    Unread,
    Starred,
    Automated,
    Attachment,
    SenderEmail,
    AccountId,
    SearchGroup,
    Checked,
    Group,
}

impl Role {
    const ALL: [Role; 16] = [
        Role::ThreadId,
        Role::From,
        Role::Subject,
        Role::Snippet,
        Role::Date,
        Role::Account,
        Role::Count,
        Role::Unread,
        Role::Starred,
        Role::Automated,
        Role::Attachment,
        Role::SenderEmail,
        Role::AccountId,
        Role::SearchGroup,
        Role::Checked,
        Role::Group,
    ];

    fn id(self) -> i32 {
        USER_ROLE + self as i32
    }

    fn from_id(id: i32) -> Option<Role> {
        usize::try_from(id - USER_ROLE)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    fn name(self) -> &'static str {
        match self {
            Role::SearchGroup => "searchGroup",
            Role::ThreadId => "threadId",
            Role::From => "from",
            Role::Subject => "subject",
            Role::Snippet => "snippet",
            Role::Date => "date",
            Role::Account => "account",
            Role::Count => "count",
            Role::Unread => "unread",
            Role::Starred => "starred",
            Role::Automated => "automated",
            Role::Attachment => "attachment",
            Role::SenderEmail => "senderEmail",
            Role::AccountId => "accountId",
            Role::Checked => "checked",
            Role::Group => "group",
        }
    }

    fn value(self, row: &Row) -> QVariant {
        let thread = &row.thread;
        match self {
            // Ids and Unix times are far below 2^53, so a JS number holds them exactly.
            Role::SearchGroup => {
                QVariant::from(&QString::from(if row.server { "server" } else { "local" }))
            }
            Role::ThreadId => QVariant::from(&(thread.id.0 as f64)),
            Role::From => QVariant::from(&QString::from(row.from.as_str())),
            Role::Subject => QVariant::from(&QString::from(thread.subject.as_str())),
            Role::Snippet => QVariant::from(&QString::from(thread.snippet.as_str())),
            Role::Date => QVariant::from(&(thread.date as f64)),
            Role::Account => QVariant::from(&i32::from(row.tone)),
            Role::Count => QVariant::from(&i32::try_from(thread.count).unwrap_or(i32::MAX)),
            Role::Unread => QVariant::from(&thread.unread),
            Role::Starred => QVariant::from(&thread.starred),
            Role::Automated => QVariant::from(&thread.automated),
            Role::SenderEmail => QVariant::from(&QString::from(row.sender_email.as_str())),
            Role::AccountId => QVariant::from(&(thread.account.0 as f64)),
            Role::Attachment => QVariant::from(&thread.has_attachments),
            // The model knows the selection; `data()` answers it.
            Role::Checked => QVariant::from(&false),
            Role::Group => QVariant::from(&QString::from(row.group.as_str())),
        }
    }
}

/// A row as the list shows it. The sender name and the Account color are worked out with the
/// read, off the GUI thread, so `data()` only reads.
#[derive(Clone, PartialEq)]
struct Row {
    server: bool,
    thread: ThreadRow,
    from: String,
    sender_email: String,
    tone: u8,
    /// The group key when the list is grouped (`display::arrange`), else empty.
    group: String,
}

/// The rows of `threads`: the name each shows is its newest sender who is not the Account
/// itself, else "You".
fn rows(s: &Service, threads: Vec<ThreadRow>) -> Vec<Row> {
    let accounts: HashMap<AccountId, (String, u8)> = s
        .accounts()
        .into_iter()
        .map(|a| (a.id, (a.address, a.tone)))
        .collect();
    threads
        .into_iter()
        .map(|thread| {
            let (own, tone) = accounts
                .get(&thread.account)
                .map_or((None, 1), |(address, tone)| (Some(address.as_str()), *tone));
            let sender = thread
                .senders
                .iter()
                .find(|a| own.is_none_or(|own| !a.email.eq_ignore_ascii_case(own)));
            let from = sender.map_or_else(|| "You".to_string(), view::display_name);
            let sender_email = sender
                .or_else(|| thread.senders.first())
                .map(|a| a.email.clone())
                .unwrap_or_default();
            Row {
                server: false,
                thread,
                from,
                sender_email,
                tone,
                group: String::new(),
            }
        })
        .collect()
}

/// The selection for QML: `ids` in check order; `accounts`, each checked Account once; `unread`,
/// some checked Thread is unread; `starred`, every one has a star; `deck`, the last three checked,
/// newest first (`id`, `from`, `subject`, `tone`); `senders`, each name once, in list order.
fn selection_text(rows: &[Row], selection: &selection::Selection) -> String {
    let by_id: HashMap<ThreadId, &Row> = rows.iter().map(|r| (r.thread.id, r)).collect();
    let checked: Vec<&Row> = selection
        .ids()
        .iter()
        .filter_map(|id| by_id.get(id).copied())
        .collect();
    let mut accounts = Vec::new();
    for r in &checked {
        if !accounts.contains(&r.thread.account.0) {
            accounts.push(r.thread.account.0);
        }
    }
    let mut senders: Vec<&str> = Vec::new();
    for r in rows.iter().filter(|r| selection.contains(r.thread.id)) {
        if !senders.contains(&r.from.as_str()) {
            senders.push(&r.from);
        }
    }
    let deck: Vec<_> = checked
        .iter()
        .rev()
        .take(3)
        .map(|r| {
            serde_json::json!({
                "id": r.thread.id.0,
                "from": r.from,
                "subject": r.thread.subject,
                "tone": r.tone,
            })
        })
        .collect();
    serde_json::json!({
        "ids": checked.iter().map(|r| r.thread.id.0).collect::<Vec<_>>(),
        "accounts": accounts,
        "unread": checked.iter().any(|r| r.thread.unread),
        "starred": !checked.is_empty() && checked.iter().all(|r| r.thread.starred),
        "deck": deck,
        "senders": senders,
    })
    .to_string()
}

/// One change of the row order, applied in turn (indexes are those before the change).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    /// Rows `first..=last` are gone.
    Remove { first: usize, last: usize },
    /// The row at `from` moves to `to` (`to` < `from`).
    Move { from: usize, to: usize },
    /// `count` new rows from `new[at..]` go in at `at`.
    Insert { at: usize, count: usize },
}

/// The edits that turn the order `old` into `new` with few model changes: removals bottom up
/// (a run of neighbors at once), then a walk of `new` that moves a row up into place or inserts
/// a run of new ones. The common changes (new mail on top, a thread gone, a thread moved to the
/// top) cost O(n).
fn edits(old: &[ThreadId], new: &[ThreadId]) -> Vec<Edit> {
    let mut out = Vec::new();
    let wanted: HashSet<ThreadId> = new.iter().copied().collect();
    let mut order: Vec<ThreadId> = old.to_vec();
    let mut i = order.len();
    while i > 0 {
        if wanted.contains(&order[i - 1]) {
            i -= 1;
            continue;
        }
        let last = i - 1;
        while i > 0 && !wanted.contains(&order[i - 1]) {
            i -= 1;
        }
        out.push(Edit::Remove { first: i, last });
        order.drain(i..=last);
    }
    let kept: HashSet<ThreadId> = order.iter().copied().collect();
    let mut i = 0;
    while i < new.len() {
        if !kept.contains(&new[i]) {
            let count = new[i..].iter().take_while(|id| !kept.contains(id)).count();
            out.push(Edit::Insert { at: i, count });
            order.splice(i..i, new[i..i + count].iter().copied());
            i += count;
            continue;
        }
        // Rows before `i` already match, so the row is at `i` or below it.
        if let Some(j) = order[i..]
            .iter()
            .position(|id| *id == new[i])
            .map(|k| k + i)
            && j != i
        {
            out.push(Edit::Move { from: j, to: i });
            let moved = order.remove(j);
            order.insert(i, moved);
        }
        i += 1;
    }
    out
}

/// A Thread an action (archive, trash) took out of the list before the store has it out.
#[derive(Debug, Clone, Copy)]
enum Hidden {
    /// The action runs: every answer may still have the Thread.
    Pending,
    /// The action ended before reload `n` started: older reloads may still have it.
    Until(u64),
}

#[derive(Default)]
pub struct ThreadListModelRust {
    rows: Vec<Row>,
    draft_headers_json: QString,
    draft_limit: u32,
    more_drafts: bool,
    view: View,
    /// Bumped on every query change, so a late answer for an old query is dropped.
    generation: u64,
    searching: bool,
    query_error: QString,
    mailbox_return_limit: u32,
    server: server_search::ServerSearch,
    server_search_json: QString,
    /// The store may have more rows after the loaded ones.
    more: bool,
    fetching: bool,
    // One monitor per account in the visible mailbox. A view generation owns its replies.
    folders: HashMap<AccountId, FolderWindow>,
    folder_loading: bool,
    folder_requests_json: QString,
    folder_error: QString,
    list_end_json: QString,
    missing_bodies: i32,
    /// Rows requested by a single near-end gesture. A server page can overlap the cache entirely.
    fill_to: usize,
    local_ready: bool,
    local_error: Option<String>,
    unread_count: i32,
    thread_count: i32,
    /// Reloads started so far: each reload's number orders its answer.
    started: u64,
    /// The number of the last reload applied; an older answer that comes later is dropped.
    applied: u64,
    hidden: HashMap<ThreadId, Hidden>,
    selection: selection::Selection,
    selection_json: QString,
    checked_count: i32,
    shown_count: i32,
    groups_json: QString,
    grouping_mode: String,
    day_starts: [i64; 4],
    /// Rows the list keeps although they stopped matching a filter (V6): they leave when the
    /// view, the mailbox or the search changes.
    kept: HashSet<ThreadId>,
    /// The Threads that match the filters in the store (the paging limit).
    matches: usize,
    /// The query generation of the rows on screen: rows of an older query are never kept.
    rows_generation: u64,
}

#[derive(Default)]
struct FolderWindow {
    opened_on: u64,
    // None means an IMAP virtual view backed by account sync.
    remote: Option<String>,
    next: Option<SyncCursor>,
    busy: bool,
    ended: bool,
    error: Option<Error>,
    /// A server that asked to wait: when the next page loads by itself (Unix ms).
    retry_at: Option<i64>,
}

impl FolderWindow {
    fn can_request(&self) -> bool {
        self.remote.is_some() && !self.busy && !self.ended && self.error.is_none()
    }

    fn resume(&mut self) -> bool {
        if self.error.as_ref().is_some_and(|error| {
            error.is_transient() || matches!(error, Error::Auth(_))
                || matches!(error, Error::Invalid(message) if message == "The account does not sync.")
        }) {
            self.error = None;
            return true;
        }
        false
    }

    fn finish(&mut self, result: Result<Option<SyncCursor>, Error>) {
        self.busy = false;
        match result {
            Ok(next) if next.is_some() && next == self.next => {
                self.error = Some(Error::Invalid(
                    "The server returned the same folder page twice.".into(),
                ));
            }
            Ok(next) => {
                self.ended = next.is_none();
                self.next = next;
                self.error = None;
                self.retry_at = None;
            }
            Err(error) => {
                self.retry_at = match error {
                    Error::Server {
                        retry_after: Some(seconds),
                        ..
                    } => Some(
                        now_ms().saturating_add(
                            i64::try_from(seconds)
                                .unwrap_or(i64::MAX)
                                .saturating_mul(1000),
                        ),
                    ),
                    _ => None,
                };
                self.error = Some(error);
            }
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// What the list's end shows (ListEnd README). `loading` while a near-end request runs; else,
/// with no more local rows, the first account (by id) whose older mail failed says why; with
/// every server folder at its end, `end`. `names` gives each account's name and whether it is
/// Gmail; the line names the account only when the list holds several.
fn list_end(
    loading: bool,
    more_local: bool,
    windows: &HashMap<AccountId, FolderWindow>,
    names: &HashMap<AccountId, (String, bool)>,
) -> serde_json::Value {
    let line = |state: &str, account: Option<AccountId>, retry_at: i64| {
        let (name, gmail) = account
            .and_then(|a| names.get(&a))
            .cloned()
            .unwrap_or_default();
        serde_json::json!({
            "state": state,
            "account": if windows.len() > 1 { name.clone() } else { String::new() },
            "signIn": name,
            "accountId": account.map_or(-1, |a| a.0),
            "provider": if gmail { "Gmail".to_string() } else { name },
            "retryAt": retry_at,
        })
    };
    if loading {
        return line("loading", None, 0);
    }
    if more_local {
        return line("", None, 0);
    }
    let failed = windows
        .iter()
        .filter_map(|(id, w)| Some((*id, w.error.as_ref()?, w.retry_at)))
        .min_by_key(|(id, _, _)| *id);
    if let Some((account, error, retry_at)) = failed {
        let state = match error {
            Error::Offline(_) => "offline",
            Error::Auth(_) => "signin",
            Error::Server {
                retry_after: Some(_),
                ..
            } => "busy",
            _ => "error",
        };
        return line(state, Some(account), retry_at.unwrap_or(0));
    }
    // A view without a server folder (IMAP Starred, Archive) holds only synced mail.
    if windows.values().all(|w| w.ended || w.remote.is_none()) {
        return line("end", None, 0);
    }
    line("", None, 0)
}

/// The next step of a near-end request. Progress is counted in conversations displayed,
/// so headers already in the cache, or replies to an existing thread, don't consume it.
#[derive(Debug, PartialEq)]
enum Fill {
    Done,
    Wait,
    Local,
    Remote(Vec<AccountId>),
}

fn next_fill(
    remaining: usize,
    more_local: bool,
    windows: &HashMap<AccountId, FolderWindow>,
) -> Fill {
    if remaining == 0 {
        return Fill::Done;
    }
    if more_local {
        return Fill::Local;
    }
    if windows.values().any(|window| window.busy) {
        return Fill::Wait;
    }
    let accounts: Vec<_> = windows
        .iter()
        .filter(|(_, w)| w.can_request())
        .map(|(&id, _)| id)
        .collect();
    if accounts.is_empty() {
        Fill::Done
    } else {
        Fill::Remote(accounts)
    }
}

impl Drop for ThreadListModelRust {
    fn drop(&mut self) {
        for (&account, window) in &self.folders {
            if window.remote.is_some() {
                service().engine.select_folder(account, None);
            }
        }
    }
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// What the list shows: a mailbox, in one Account or in all, or a search in that scope.
#[derive(Debug, Clone, Default, PartialEq)]
struct View {
    mailbox: Mailbox,
    /// One Account only; `None` is all Accounts.
    scope: Option<AccountId>,
    /// The search, when people typed one.
    search: Option<Query>,
    /// "Show only" (View options).
    only: display::Filters,
}

impl View {
    fn folders(
        &self,
        store: &dyn Store,
    ) -> hyperbox_core::contract::Result<Vec<(AccountId, Option<String>)>> {
        use hyperbox_core::contract::model::{FolderRole as Role, MailBackend};
        let mut result = Vec::new();
        if self.search.is_some() {
            return Ok(result);
        }
        for account in store.accounts()? {
            if self.scope.is_some_and(|scope| scope != account.id) {
                continue;
            }
            let folders = store.folders(account.id)?;
            let role = match &self.mailbox {
                Mailbox::Inbox => Some(Role::Inbox),
                Mailbox::Starred => Some(Role::Starred),
                Mailbox::Sent => Some(Role::Sent),
                Mailbox::Drafts => Some(Role::Drafts),
                Mailbox::Archive => Some(Role::Archive),
                Mailbox::Spam => Some(Role::Spam),
                Mailbox::Trash => Some(Role::Trash),
                Mailbox::Folder(_) => None,
            };
            let folder = folders
                .iter()
                .find(|f| match &self.mailbox {
                    Mailbox::Folder(name) => f.name == *name,
                    _ => f.role == role,
                })
                .map(|f| f.remote_id.clone());
            let remote = folder.or_else(|| {
                // Gmail API label ids; an IMAP mailbox has another name.
                (account.mail.backend == MailBackend::GmailRest)
                    .then_some(match &self.mailbox {
                        Mailbox::Inbox => Some("INBOX"),
                        Mailbox::Starred => Some("STARRED"),
                        Mailbox::Sent => Some("SENT"),
                        Mailbox::Drafts => Some("DRAFT"),
                        Mailbox::Archive => Some(hyperbox_gmail::ARCHIVE_VIEW),
                        Mailbox::Spam => Some("SPAM"),
                        Mailbox::Trash => Some("TRASH"),
                        Mailbox::Folder(_) => None,
                    })
                    .flatten()
                    .map(str::to_owned)
            });
            // INBOX exists before IMAP LIST discovery. Starred (flags) and an Archive
            // without its own mailbox use the same local predicates as the list.
            let remote =
                remote.or_else(|| (self.mailbox == Mailbox::Inbox).then(|| "INBOX".into()));
            if remote.is_some() || matches!(self.mailbox, Mailbox::Starred | Mailbox::Archive) {
                result.push((account.id, remote));
            }
        }
        Ok(result)
    }

    /// The store query with the "Show only" filters.
    fn query(&self, store: &dyn Store) -> hyperbox_core::contract::Result<Query> {
        Ok(self.only.apply(self.query_all(store)?))
    }

    /// The store query of the whole mailbox or search. A mailbox needs the Account's Folders
    /// (its Archive), so it is made with the read.
    fn query_all(&self, store: &dyn Store) -> hyperbox_core::contract::Result<Query> {
        match (&self.search, self.scope) {
            (Some(search), None) => Ok(search.clone()),
            (Some(search), Some(account)) => Ok(search.clone().and(Term::Account(account))),
            (None, scope) => {
                let folders = match scope {
                    Some(account) => store.folders(account)?,
                    None => Vec::new(),
                };
                Ok(mailbox::query(&self.mailbox, scope, &folders))
            }
        }
    }
}

/// A search as people mean it: Trash and Spam only when they ask for a Folder (`in:`).
fn search(text: &str) -> hyperbox_core::contract::Result<Query> {
    use hyperbox_core::contract::model::FolderRole;
    use hyperbox_core::contract::query::{Clause, FolderRef, Term};
    let mut query = hyperbox_core::contract::query::parse_search(text)?;
    if !query.clauses.iter().any(|c| matches!(c.term, Term::In(_))) {
        for role in [FolderRole::Trash, FolderRole::Spam] {
            query.clauses.push(Clause {
                negated: true,
                term: Term::In(FolderRef::Role(role)),
            });
        }
    }
    Ok(query)
}

impl cxx_qt::Initialize for qobject::ThreadListModel {
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let s = service();
        let mut events = s.engine.events();
        s.spawn(async move {
            // Load once, then again after every change; a burst of changes is one reload.
            if qt.queue(|model| model.reload()).is_err() {
                return;
            }
            loop {
                let mut changed = HashSet::new();
                match events.recv().await {
                    Ok(Event::ThreadsChanged { .. }) | Err(RecvError::Lagged(_)) => {}
                    Ok(Event::Account { account, .. }) => {
                        changed.insert(account);
                    }
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return,
                }
                tokio::time::sleep(Service::SETTLE).await;
                while let Ok(event) = events.try_recv() {
                    if let Event::Account { account, .. } = event {
                        changed.insert(account);
                    }
                }
                if !changed.is_empty()
                    && qt
                        .queue(move |mut model| {
                            for account in changed {
                                model.as_mut().account_changed(account);
                            }
                        })
                        .is_err()
                {
                    return;
                }
                if qt.queue(|model| model.reload()).is_err() {
                    return;
                }
                // A sync saves several pages a second: the changes during this pause become
                // the next reload.
                tokio::time::sleep(Service::BUSY).await;
            }
        });
    }
}

impl qobject::ThreadListModel {
    /// Reads the loaded rows again (at least one page) and applies them in place.
    fn reload(mut self: Pin<&mut Self>) {
        if self.searching && !self.query_error.is_empty() {
            return;
        }
        if self.server.local.is_some() {
            self.reload_search();
            return;
        }
        if !self.local_ready {
            self.as_mut().update_loading();
        }
        let limit = if !self.searching && !self.local_ready && self.mailbox_return_limit > PAGE {
            self.mailbox_return_limit
        } else if self.local_ready {
            u32::try_from(self.rows.len() - self.kept.len())
                .unwrap_or(u32::MAX)
                .max(PAGE)
        } else {
            PAGE
        };
        let draft_limit = self.draft_limit.max(PAGE);
        let view = self.view.clone();
        let generation = self.generation;
        // With a filter on, the rows on screen stay while they are in the mailbox (V6).
        let shown: Vec<ThreadId> =
            if view.only.any() && self.rows_generation == generation && self.local_ready {
                self.rows.iter().map(|r| r.thread.id).collect()
            } else {
                Vec::new()
            };
        let number = self.started + 1;
        self.as_mut().rust_mut().started = number;
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let page = Page {
                before: None,
                limit,
            };
            let read = s
                .list_read(move |store| {
                    let folders = view.folders(store)?;
                    if view.mailbox == Mailbox::Drafts && view.search.is_none() {
                        let mut headers =
                            store.draft_headers(view.scope, draft_limit.saturating_add(1))?;
                        let more = headers.len() > draft_limit as usize;
                        headers.truncate(draft_limit as usize);
                        let total = Count {
                            threads: headers.len() as u32,
                            unread: 0,
                        };
                        let drafts: Vec<_> = headers
                            .into_iter()
                            .map(|d| {
                                serde_json::json!({
                                    "id": d.id.0, "account": d.account.0, "messageId": d.message_id, "remote": d.remote_id,
                                    "to": d.to.iter().map(view::display_name).collect::<Vec<_>>(),
                                    "subject": d.subject, "snippet": d.snippet, "updated": d.date,
                                })
                            })
                            .collect();
                        return Ok((
                            Vec::new(),
                            total,
                            total,
                            Vec::new(),
                            folders,
                            Some((serde_json::json!({ "rows": drafts, "more": more }).to_string(), more)),
                        ));
                    }
                    let query = view.query(store)?;
                    let mut threads = store.threads(&query, page)?;
                    let matches = store.count(&query)?;
                    if !view.only.any() {
                        return Ok((threads, matches, matches, Vec::new(), folders, None));
                    }
                    let all = view.query_all(store)?;
                    let total = store.count(&all)?;
                    let got: HashSet<ThreadId> = threads.iter().map(|t| t.id).collect();
                    let missing: Vec<ThreadId> =
                        shown.into_iter().filter(|id| !got.contains(id)).collect();
                    let mut kept = Vec::new();
                    if !missing.is_empty() {
                        let still = store.matching_thread_ids(&all, &missing)?;
                        let matching: HashSet<ThreadId> =
                            store.matching_thread_ids(&query, &still)?.into_iter().collect();
                        kept = still.iter().copied().filter(|id| !matching.contains(id)).collect();
                        display::merge_kept(&mut threads, store.thread_rows(&still)?);
                    }
                    Ok((threads, total, matches, kept, folders, None))
                })
                .await;
            match read {
                Ok((threads, total, matches, kept, folders, drafts)) => {
                    let rows = rows(s, threads);
                    let _ = qt.queue(move |mut model| {
                        if model.generation == generation
                            && model.server.local.is_none()
                            && number > model.applied
                        {
                            if drafts.is_some() && draft_limit < model.draft_limit {
                                // A later near-end request already asked for a larger window.
                                return;
                            }
                            if model.local_ready
                                && (limit as usize) < model.rows.len() - model.kept.len()
                            {
                                // A local page appended while this read was in flight.
                                model.reload();
                                return;
                            }
                            model.as_mut().rust_mut().local_ready = true;
                            model.as_mut().rust_mut().local_error = None;
                            if let Some((json, more)) = drafts {
                                let mut rust = model.as_mut().rust_mut();
                                rust.more_drafts = more;
                                let json = QString::from(json.as_str());
                                if rust.draft_headers_json != json {
                                    rust.draft_headers_json = json;
                                    model.as_mut().draft_headers_json_changed();
                                }
                            }
                            if !model.searching {
                                model.as_mut().open_folders(folders, number);
                            }
                            let loaded = rows.len() - kept.len();
                            let more = loaded >= limit as usize
                                && (limit as usize) < matches.threads as usize;
                            let mut rust = model.as_mut().rust_mut();
                            rust.matches = matches.threads as usize;
                            rust.kept = kept.into_iter().collect();
                            model.apply(rows, total, more, number);
                        }
                    });
                }
                Err(e) => {
                    let _ = qt.queue(move |mut model| {
                        if model.generation == generation
                            && model.server.local.is_none()
                            && number > model.applied
                        {
                            let mut rust = model.as_mut().rust_mut();
                            rust.applied = number;
                            rust.local_ready = true;
                            rust.local_error = Some(e.to_string());
                            model.update_loading();
                        }
                    });
                }
            }
        });
    }

    fn open_folders(
        mut self: Pin<&mut Self>,
        folders: Vec<(AccountId, Option<String>)>,
        number: u64,
    ) {
        self.as_mut().rust_mut().folders.retain(|id, window| {
            let keep = folders
                .iter()
                .any(|(a, remote)| a == id && remote == &window.remote);
            if !keep && window.remote.is_some() {
                service().engine.select_folder(*id, None);
            }
            keep
        });
        for (id, remote) in folders {
            if self.folders.contains_key(&id) {
                continue;
            }
            let physical = remote.is_some();
            service().engine.select_folder(id, remote.clone());
            self.as_mut().rust_mut().folders.insert(
                id,
                FolderWindow {
                    opened_on: number,
                    remote,
                    ..Default::default()
                },
            );
            if physical {
                self.as_mut().request_folder(id);
            } else {
                // A virtual view uses the account's complete metadata sync. Refresh once per open.
                service().engine.wake(id);
            }
        }
    }

    fn account_changed(mut self: Pin<&mut Self>, account: AccountId) {
        let state = service().engine.account_state(account);
        if matches!(state, Some(AccountState::Idle | AccountState::Syncing))
            && self.server.reconnect(account)
        {
            self.as_mut().request_search(account);
        }
        if matches!(state, Some(AccountState::Idle | AccountState::Syncing))
            && let Some(window) = self.as_mut().rust_mut().folders.get_mut(&account)
            && window.resume()
        {
            self.as_mut().request_folder(account);
        }
    }

    fn retry_folder(mut self: Pin<&mut Self>, account: f64) {
        let requested = (account >= 0.0).then_some(AccountId(account as i64));
        let s = service();
        for a in s.accounts() {
            if requested.is_some_and(|id| a.id != id)
                || self.view.scope.is_some_and(|id| a.id != id)
            {
                continue;
            }
            if matches!(
                s.engine.account_state(a.id),
                Some(AccountState::Failed(_) | AccountState::Offline(_))
            ) {
                s.engine.wake(a.id);
            }
            if let Some(window) = self.as_mut().rust_mut().folders.get_mut(&a.id)
                && window.error.take().is_some()
            {
                self.as_mut().request_folder(a.id);
            }
        }
        self.reload();
    }

    fn request_folder(mut self: Pin<&mut Self>, account: AccountId) {
        let generation = self.generation;
        let mut rust = self.as_mut().rust_mut();
        let Some(folder) = rust.folders.get_mut(&account) else {
            return;
        };
        if !folder.can_request() {
            return;
        }
        let Some(remote) = folder.remote.clone() else {
            return;
        };
        folder.busy = true;
        let opened_on = folder.opened_on;
        let from = folder.next.clone();
        self.as_mut().update_loading();
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let result = s.engine.folder_page(account, remote, from).await;
            let _ = qt.queue(move |mut model| {
                if model.generation != generation {
                    return;
                }
                if let Some(folder) = model.as_mut().rust_mut().folders.get_mut(&account)
                    && folder.opened_on == opened_on
                {
                    folder.finish(result);
                    let wait = folder.retry_at;
                    if let Some(at) = wait {
                        model.as_mut().retry_when_allowed(account, opened_on, at);
                    }
                    // The local read publishes these newly saved rows before the skeleton ends.
                    model.reload();
                }
            });
        });
    }

    /// A server that asked to wait (O7): the page loads by itself at `at` (Unix ms), if the
    /// folder is still open and still waits.
    fn retry_when_allowed(self: Pin<&mut Self>, account: AccountId, opened_on: u64, at: i64) {
        let generation = self.generation;
        let qt = self.qt_thread();
        service().spawn(async move {
            let wait = u64::try_from(at.saturating_sub(now_ms())).unwrap_or(0);
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            let _ = qt.queue(move |mut model| {
                if model.generation != generation {
                    return;
                }
                if let Some(folder) = model.as_mut().rust_mut().folders.get_mut(&account)
                    && folder.opened_on == opened_on
                    && folder.retry_at == Some(at)
                {
                    folder.error = None;
                    folder.retry_at = None;
                    model.as_mut().request_folder(account);
                }
            });
        });
    }

    fn update_loading(mut self: Pin<&mut Self>) {
        // Per-account foreground requests, including reads of a later page of a warm folder.
        let requests: std::collections::BTreeMap<_, _> = self
            .folders
            .iter()
            .filter(|(_, window)| window.busy)
            .map(|(id, window)| (id.0, window.next.is_some()))
            .collect();
        let requests = QString::from(serde_json::json!(requests).to_string().as_str());
        if requests != self.folder_requests_json {
            self.as_mut().rust_mut().folder_requests_json = requests;
            self.as_mut().folder_requests_json_changed();
        }
        let busy = !self.local_ready
            || self.folders.iter().any(|(id, f)| {
                f.busy
                    || f.remote.is_none()
                        && matches!(
                            service().engine.account_state(*id),
                            None | Some(AccountState::Syncing)
                        )
            });
        let error = self
            .local_error
            .clone()
            .or_else(|| {
                // A later page that failed is the list end's line, not the banner's.
                self.folders
                    .iter()
                    .filter(|(_, f)| f.next.is_none())
                    .filter_map(|(account, f)| Some((account, f.error.as_ref()?)))
                    .min_by_key(|(account, _)| *account)
                    .map(|(_, e)| e.to_string())
            })
            .unwrap_or_default();
        let error = QString::from(error.as_str());
        if self.folder_error != error {
            self.as_mut().rust_mut().folder_error = error;
            self.as_mut().folder_error_changed();
        }
        if busy != self.folder_loading {
            self.as_mut().rust_mut().folder_loading = busy;
            self.as_mut().folder_loading_changed();
        }
        self.update_list_end();
    }

    fn update_list_end(mut self: Pin<&mut Self>) {
        let end = if self.searching || !self.local_ready || self.local_error.is_some() {
            QString::default()
        } else {
            let names = service()
                .accounts()
                .into_iter()
                .map(|a| {
                    (
                        a.id,
                        (a.name.clone(), crate::service::signs_in_with_google(&a)),
                    )
                })
                .collect();
            let loading = self.fetching || self.fill_to > 0;
            let end = list_end(loading, self.more, &self.folders, &names);
            QString::from(end.to_string().as_str())
        };
        if end != self.list_end_json {
            self.as_mut().rust_mut().list_end_json = end;
            self.list_end_json_changed();
        }
    }

    fn close_folders(mut self: Pin<&mut Self>) {
        for (id, folder) in &self.folders {
            if folder.remote.is_some() {
                service().engine.select_folder(*id, None);
            }
        }
        let mut rust = self.as_mut().rust_mut();
        rust.folders.clear();
        rust.draft_limit = 0;
        rust.more_drafts = false;
        rust.fill_to = 0;
        rust.fetching = false;
        rust.more = false;
        rust.local_ready = false;
        rust.local_error = None;
        if !rust.draft_headers_json.is_empty() {
            rust.draft_headers_json = QString::default();
            self.draft_headers_json_changed();
        }
    }

    /// Makes the rows equal to `new` (the answer of reload `number`) with few model changes.
    /// `total` counts every Thread of the view, also those after the loaded rows.
    fn apply(mut self: Pin<&mut Self>, new: Vec<Row>, total: Count, more: bool, number: u64) {
        if number <= self.applied {
            return;
        }
        let mut total = total;
        let new = {
            let mut rust = self.as_mut().rust_mut();
            rust.applied = number;
            rust.hidden.retain(|_, h| match h {
                Hidden::Pending => true,
                Hidden::Until(n) => number < *n,
            });
            let hidden = &rust.hidden;
            let (gone, shown): (Vec<Row>, Vec<Row>) = new
                .into_iter()
                .partition(|r| hidden.contains_key(&r.thread.id));
            // The store still counts a Thread an action took out: the count leaves it out too.
            for r in &gone {
                total.threads = total.threads.saturating_sub(1);
                total.unread = total.unread.saturating_sub(u32::from(r.thread.unread));
                rust.matches = rust.matches.saturating_sub(1);
            }
            rust.rows_generation = rust.generation;
            shown
        };
        self.as_mut().replace_rows(new);
        self.as_mut().rust_mut().more = more;
        self.as_mut().set_counts(total);
        self.as_mut().prune_checked();
        self.as_mut().update_loading();
        self.as_mut().loaded();
        self.fill();
    }

    /// Makes the rows equal to `new`, grouped and ordered by the view options, with few model
    /// changes (rows keep their place on screen), then publishes the groups.
    fn replace_rows(mut self: Pin<&mut Self>, new: Vec<Row>) {
        let grouping = self.grouping();
        let accounts: Vec<AccountId> = service().accounts().iter().map(|a| a.id).collect();
        let new = display::arrange(new, grouping, &accounts);
        let old: Vec<ThreadId> = self.rows.iter().map(|r| r.thread.id).collect();
        let ids: Vec<ThreadId> = new.iter().map(|r| r.thread.id).collect();
        let root = QModelIndex::default();
        for edit in edits(&old, &ids) {
            match edit {
                Edit::Remove { first, last } => {
                    self.as_mut()
                        .begin_remove_rows(&root, count(first), count(last));
                    self.as_mut().rust_mut().rows.drain(first..=last);
                    self.as_mut().end_remove_rows();
                }
                Edit::Move { from, to } => {
                    if self.as_mut().begin_move_rows(
                        &root,
                        count(from),
                        count(from),
                        &root,
                        count(to),
                    ) {
                        let mut rust = self.as_mut().rust_mut();
                        let moved = rust.rows.remove(from);
                        rust.rows.insert(to, moved);
                        self.as_mut().end_move_rows();
                    }
                }
                Edit::Insert { at, count: n } => {
                    self.as_mut()
                        .begin_insert_rows(&root, count(at), count(at + n - 1));
                    let fresh = new[at..at + n].to_vec();
                    self.as_mut().rust_mut().rows.splice(at..at, fresh);
                    self.as_mut().end_insert_rows();
                }
            }
        }
        for (i, wanted) in new.into_iter().enumerate() {
            if self.rows[i] != wanted {
                self.as_mut().rust_mut().rows[i] = wanted;
                let index = self.index(count(i), 0, &root);
                self.as_mut()
                    .data_changed(&index, &index, &QList::default());
            }
        }
        let names: HashMap<AccountId, String> = service()
            .accounts()
            .into_iter()
            .map(|a| (a.id, a.name))
            .collect();
        let groups = QString::from(display::groups_json(&self.rows, &names).as_str());
        if groups != self.groups_json {
            self.as_mut().rust_mut().groups_json = groups;
            self.as_mut().groups_json_changed();
        }
    }

    fn grouping(&self) -> display::Grouping {
        display::Grouping::parse(&self.grouping_mode, self.day_starts)
    }

    fn set_display(mut self: Pin<&mut Self>, group: &QString, filters: &QString) {
        let only = display::Filters::parse(&filters.to_string());
        let group = group.to_string();
        if group != self.grouping_mode {
            self.as_mut().rust_mut().grouping_mode = group;
            let rows = self.rows.clone();
            self.as_mut().replace_rows(rows);
        }
        if only == self.view.only {
            return;
        }
        // The same mailbox: its server folders stay open; kept rows leave with the old query.
        let mut rust = self.as_mut().rust_mut();
        rust.view.only = only;
        rust.generation += 1;
        rust.more = false;
        rust.kept.clear();
        self.as_mut().clear_checked();
        if self.searching {
            self.as_mut().clear_server_search();
        }
        self.reload();
    }

    fn set_day_starts(
        mut self: Pin<&mut Self>,
        today: f64,
        yesterday: f64,
        week: f64,
        last_week: f64,
    ) {
        let starts = [today, yesterday, week, last_week].map(|s| s as i64);
        if starts == self.day_starts {
            return;
        }
        self.as_mut().rust_mut().day_starts = starts;
        if matches!(self.grouping(), display::Grouping::Date(_)) {
            let rows = self.rows.clone();
            self.as_mut().replace_rows(rows);
        }
    }

    fn set_counts(mut self: Pin<&mut Self>, total: Count) {
        let clamp = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        let (unread, threads) = (clamp(total.unread), clamp(total.threads));
        if unread != self.unread_count {
            self.as_mut().rust_mut().unread_count = unread;
            self.as_mut().unread_count_changed();
        }
        if threads != self.thread_count {
            self.as_mut().rust_mut().thread_count = threads;
            self.as_mut().thread_count_changed();
        }
        let shown = if self.view.only.any() {
            count(self.matches + self.kept.len())
        } else {
            threads
        };
        if shown != self.shown_count {
            self.as_mut().rust_mut().shown_count = shown;
            self.shown_count_changed();
        }
    }

    fn archive(self: Pin<&mut Self>, thread: f64) {
        self.act(thread, |s, id| async move { s.engine.archive(id).await });
    }

    fn trash(self: Pin<&mut Self>, thread: f64) {
        self.act(thread, |s, id| async move { s.engine.trash(id).await });
    }

    fn move_to(self: Pin<&mut Self>, thread: f64, destination: f64, source: f64) {
        let target = FolderId(destination as i64);
        // Choosing the source again must never remove it.
        let remove = (source > 0.0 && source != destination).then_some(FolderId(source as i64));
        self.act(thread, move |s, id| async move {
            s.engine
                .move_to(id, vec![target], remove.into_iter().collect())
                .await
        });
    }

    fn toggle_checked(mut self: Pin<&mut Self>, row: i32) {
        let Some(id) = usize::try_from(row)
            .ok()
            .and_then(|r| self.rows.get(r))
            .map(|r| r.thread.id)
        else {
            return;
        };
        self.as_mut().rust_mut().selection.toggle(id);
        self.selection_changed();
    }

    fn check_range(mut self: Pin<&mut Self>, from: i32, to: i32) {
        let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else {
            return;
        };
        let order: Vec<ThreadId> = self.rows.iter().map(|r| r.thread.id).collect();
        self.as_mut().rust_mut().selection.range(&order, from, to);
        self.selection_changed();
    }

    fn begin_check_drag(mut self: Pin<&mut Self>, row: i32) {
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let order: Vec<ThreadId> = self.rows.iter().map(|r| r.thread.id).collect();
        self.as_mut().rust_mut().selection.begin_drag(&order, row);
    }

    fn check_drag_to(mut self: Pin<&mut Self>, row: i32) {
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let order: Vec<ThreadId> = self.rows.iter().map(|r| r.thread.id).collect();
        self.as_mut().rust_mut().selection.drag_to(&order, row);
        self.selection_changed();
    }

    fn check_all(mut self: Pin<&mut Self>) {
        let order: Vec<ThreadId> = self.rows.iter().map(|r| r.thread.id).collect();
        self.as_mut().rust_mut().selection.all(&order);
        self.selection_changed();
    }

    fn clear_checked(mut self: Pin<&mut Self>) {
        if self.selection.is_empty() {
            return;
        }
        self.as_mut().rust_mut().selection.clear();
        self.selection_changed();
    }

    /// Drops checked Threads that left the rows, then publishes the selection.
    fn prune_checked(mut self: Pin<&mut Self>) {
        let shown: HashSet<ThreadId> = self.rows.iter().map(|r| r.thread.id).collect();
        self.as_mut().rust_mut().selection.retain(&shown);
        self.selection_changed();
    }

    /// Publishes the selection: the `checked` role of every row, `selectionJson` and the count.
    fn selection_changed(mut self: Pin<&mut Self>) {
        let json = QString::from(selection_text(&self.rows, &self.selection).as_str());
        if json == self.selection_json {
            return;
        }
        if !self.rows.is_empty() {
            let root = QModelIndex::default();
            let first = self.index(0, 0, &root);
            let last = self.index(count(self.rows.len() - 1), 0, &root);
            let mut roles = QList::<i32>::default();
            roles.append(Role::Checked.id());
            self.as_mut().data_changed(&first, &last, &roles);
        }
        self.as_mut().rust_mut().selection_json = json;
        self.as_mut().selection_json_changed();
        let n = count(self.selection.ids().len());
        if n != self.checked_count {
            self.as_mut().rust_mut().checked_count = n;
            self.checked_count_changed();
        }
    }

    /// Takes the Thread out of the list at once, then runs `action` on the engine (local-first,
    /// docs/adr/0008). Reloads that started before the action ended keep it out. When the
    /// action fails, the list shows the store again and `notice` says why.
    fn act<F, Fut>(mut self: Pin<&mut Self>, thread: f64, action: F)
    where
        F: FnOnce(&'static Service, ThreadId) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = hyperbox_core::contract::Result<()>> + Send + 'static,
    {
        if thread < 0.0 {
            return;
        }
        let id = ThreadId(thread as i64);
        self.as_mut().rust_mut().hidden.insert(id, Hidden::Pending);
        if let Some(i) = self.rows.iter().position(|r| r.thread.id == id) {
            let root = QModelIndex::default();
            self.as_mut().begin_remove_rows(&root, count(i), count(i));
            let row = self.as_mut().rust_mut().rows.remove(i);
            self.as_mut().end_remove_rows();
            let mut rust = self.as_mut().rust_mut();
            if !rust.kept.remove(&id) {
                rust.matches = rust.matches.saturating_sub(1);
            }
            let clamp = |n: i32| u32::try_from(n).unwrap_or(0);
            let total = Count {
                threads: clamp(self.thread_count).saturating_sub(1),
                unread: clamp(self.unread_count).saturating_sub(u32::from(row.thread.unread)),
            };
            self.as_mut().set_counts(total);
            self.as_mut().prune_checked();
        }
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let error = action(s, id).await.err().map(|e| e.to_string());
            let _ = qt.queue(move |mut model| {
                match error {
                    None => {
                        let next = model.started + 1;
                        model
                            .as_mut()
                            .rust_mut()
                            .hidden
                            .insert(id, Hidden::Until(next));
                    }
                    Some(text) => {
                        model.as_mut().rust_mut().hidden.remove(&id);
                        model.as_mut().notice(QString::from(text.as_str()));
                    }
                }
                model.reload();
            });
        });
    }

    fn set_query(mut self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        let (query, error) = if text.trim().is_empty() {
            (None, String::new())
        } else {
            match search(&text) {
                Ok(mut query) => {
                    if let Mailbox::Folder(name) = &self.view.mailbox {
                        query = query.and(Term::In(
                            hyperbox_core::contract::query::FolderRef::Name(name.clone()),
                        ));
                    }
                    (Some(query), String::new())
                }
                // Keep the last good results while the text is not a query yet.
                Err(e) => (self.view.search.clone(), e.to_string()),
            }
        };
        let searching = !text.trim().is_empty();
        if searching && !self.searching {
            let limit = u32::try_from(self.rows.len()).unwrap_or(u32::MAX);
            self.as_mut().rust_mut().mailbox_return_limit = limit;
        }
        let view = View {
            search: query,
            ..self.view.clone()
        };
        let valid = error.is_empty();
        let error_changed = QString::from(error.as_str()) != self.query_error;
        let changed = self.as_mut().show(view);
        if changed || error_changed {
            self.as_mut().clear_server_search();
            if !changed {
                self.as_mut().rust_mut().generation += 1;
            }
        }
        let search_toggled = searching != self.searching;
        if search_toggled {
            if !changed {
                self.as_mut().close_folders();
                self.as_mut().rust_mut().generation += 1;
            }
            self.as_mut().rust_mut().searching = searching;
            self.as_mut().searching_changed();
        }
        let error = QString::from(error.as_str());
        if error != self.query_error {
            self.as_mut().rust_mut().query_error = error;
            self.as_mut().query_error_changed();
        }
        if changed || search_toggled || error_changed {
            if searching && valid && server_search::eligible(&text) {
                self.as_mut().rust_mut().server.eligible = true;
                self.as_mut().restore_search_cache();
                self.as_mut().publish_search();
            }
            if valid {
                if searching {
                    self.as_mut().count_missing_bodies();
                }
                self.reload();
            }
        }
    }

    /// How many Messages in the search's accounts have no body here yet (old-mail.md S2): local
    /// search cannot read their text.
    fn count_missing_bodies(self: Pin<&mut Self>) {
        let scope = self.view.scope;
        let generation = self.generation;
        let accounts: Vec<AccountId> = service()
            .accounts()
            .into_iter()
            .map(|a| a.id)
            .filter(|a| scope.is_none_or(|s| s == *a))
            .collect();
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let counted = s
                .read(move |store| {
                    accounts.iter().try_fold(0usize, |n, a| {
                        Ok(n + store.missing_bodies(*a, MISSING_COUNT)?.len())
                    })
                })
                .await;
            let Ok(n) = counted else {
                return;
            };
            let _ = qt.queue(move |mut model| {
                if model.generation == generation && model.missing_bodies != count(n) {
                    model.as_mut().rust_mut().missing_bodies = count(n);
                    model.as_mut().missing_bodies_changed();
                }
            });
        });
    }

    fn set_view(mut self: Pin<&mut Self>, account: f64, mailbox: &QString, folder: &QString) {
        let Some(mailbox) = Mailbox::parse(&mailbox.to_string(), &folder.to_string()) else {
            return;
        };
        let view = View {
            mailbox,
            scope: (account >= 0.0).then_some(AccountId(account as i64)),
            ..self.view.clone()
        };
        self.as_mut().rust_mut().mailbox_return_limit = 0;
        self.as_mut().clear_server_search();
        if !self.as_mut().show(view) {
            self.as_mut().close_folders();
            self.as_mut().rust_mut().generation += 1;
        }
        self.reload();
    }

    /// Makes `view` the one the list shows; true when it changed (the caller reloads). An
    /// answer for the old view that comes later is dropped.
    fn show(mut self: Pin<&mut Self>, view: View) -> bool {
        if view == self.view {
            return false;
        }
        self.as_mut().close_folders();
        let mut rust = self.as_mut().rust_mut();
        rust.view = view;
        rust.generation += 1;
        rust.more = false;
        rust.kept.clear();
        // A new mailbox or search starts with nothing checked.
        self.clear_checked();
        true
    }

    fn thread_id(&self, row: i32) -> f64 {
        usize::try_from(row)
            .ok()
            .and_then(|r| self.rows.get(r))
            .map_or(-1.0, |r| r.thread.id.0 as f64)
    }

    fn row_of(&self, thread: f64) -> i32 {
        let id = ThreadId(thread as i64);
        self.rows
            .iter()
            .position(|r| r.thread.id == id)
            .map_or(-1, count)
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row())
            .ok()
            .and_then(|r| self.rows.get(r));
        match (row, Role::from_id(role)) {
            (Some(row), Some(Role::Checked)) => {
                QVariant::from(&self.selection.contains(row.thread.id))
            }
            (Some(row), Some(role)) => role.value(row),
            _ => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for role in Role::ALL {
            names.insert(role.id(), QByteArray::from(role.name()));
        }
        names
    }

    fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() {
            0
        } else {
            count(self.rows.len())
        }
    }

    fn can_fetch_more(&self, parent: &QModelIndex) -> bool {
        !parent.is_valid() && !self.fetching && self.more && self.query_error.is_empty()
    }

    fn load_more_cached(self: Pin<&mut Self>) -> bool {
        if self.fetching {
            return true;
        }
        let parent = QModelIndex::default();
        if !self.can_fetch_more(&parent) {
            return false;
        }
        self.fetch_more(&parent);
        true
    }

    fn load_more(mut self: Pin<&mut Self>) {
        if !self.local_ready || self.local_error.is_some() {
            return;
        }
        if self.view.mailbox == Mailbox::Drafts && !self.searching {
            if self.more_drafts {
                let mut rust = self.as_mut().rust_mut();
                rust.draft_limit = rust.draft_limit.max(PAGE).saturating_add(PAGE);
                rust.more_drafts = false;
                rust.local_ready = false;
                self.reload();
            } else {
                let accounts: Vec<_> = self
                    .folders
                    .iter()
                    .filter(|(_, f)| f.can_request())
                    .map(|(id, _)| *id)
                    .collect();
                for account in accounts {
                    self.as_mut().request_folder(account);
                }
            }
            return;
        }
        if self.fill_to == 0 {
            self.as_mut().rust_mut().fill_to = self.rows.len().saturating_add(PAGE as usize);
        }
        self.fill();
    }

    /// A single near-end request can span several server pages when their messages are
    /// already cached or belong to the same conversations. Stop on reaching the requested
    /// count, exhaustion or error; a provider cursor must advance on every continuation.
    fn fill(mut self: Pin<&mut Self>) {
        if self.fill_to == 0 || self.fetching || self.local_error.is_some() {
            return;
        }
        let remaining = self.fill_to.saturating_sub(self.rows.len());
        match next_fill(remaining, self.more, &self.folders) {
            Fill::Done => self.as_mut().rust_mut().fill_to = 0,
            Fill::Wait => {}
            Fill::Local => self.as_mut().fetch_more(&QModelIndex::default()),
            Fill::Remote(accounts) => {
                for account in accounts {
                    self.as_mut().request_folder(account);
                }
            }
        }
        self.update_list_end();
    }

    fn fetch_more(mut self: Pin<&mut Self>, parent: &QModelIndex) {
        if !self.can_fetch_more(parent) {
            return;
        }
        if self.server.local.is_some() {
            self.as_mut().rust_mut().server.local_limit += PAGE as usize;
            self.as_mut().rust_mut().fetching = true;
            self.reload_search();
            return;
        }
        // Grouped rows are not in date order: the next page starts after the oldest row.
        let Some(last) = self
            .rows
            .iter()
            .max_by(|a, b| display::newest_first(&a.thread, &b.thread))
        else {
            return;
        };
        let before = Some((last.thread.date, last.thread.id));
        let view = self.view.clone();
        let generation = self.generation;
        self.as_mut().rust_mut().fetching = true;
        self.as_mut().update_list_end();
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            let page = Page {
                before,
                limit: PAGE,
            };
            let read = s
                .list_read(move |store| store.threads(&view.query(store)?, page))
                .await;
            let page = read.map(|threads| rows(s, threads));
            let _ = qt.queue(move |mut model| {
                if model.generation != generation || model.server.local.is_some() {
                    return;
                }
                model.as_mut().rust_mut().fetching = false;
                match page {
                    Ok(page) => model.append(page),
                    Err(e) => {
                        model.as_mut().rust_mut().local_error = Some(e.to_string());
                        model.as_mut().rust_mut().fill_to = 0;
                        model.update_loading();
                    }
                }
            });
        });
    }

    fn append(mut self: Pin<&mut Self>, page: Vec<Row>) {
        let full = page.len() >= PAGE as usize;
        let skip: HashSet<ThreadId> = self
            .rows
            .iter()
            .map(|r| r.thread.id)
            .chain(self.hidden.keys().copied())
            .collect();
        let fresh: Vec<Row> = page
            .into_iter()
            .filter(|r| !skip.contains(&r.thread.id))
            .collect();
        self.as_mut().rust_mut().more = full
            && !fresh.is_empty()
            && self.rows.len() - self.kept.len() + fresh.len() < self.matches;
        if !fresh.is_empty() {
            let mut rows = self.rows.clone();
            rows.extend(fresh);
            self.as_mut().replace_rows(rows);
        }
        self.as_mut().fill();
        self.update_list_end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_starred_view_uses_remote_and_local_sources_in_the_chosen_scope() {
        let mut store = hyperbox_store::SqliteStore::in_memory().unwrap();
        let mut accounts = hyperbox_demo::demo_accounts();
        let other = &accounts[1];
        accounts[1] =
            crate::service::google_account(other.address.clone(), other.name.clone(), other.tone);
        let gmail = store.add_account(&accounts[0]).unwrap();
        let imap = store.add_account(&accounts[1]).unwrap();
        let mut view = View {
            mailbox: Mailbox::Starred,
            ..Default::default()
        };
        let destinations = view.folders(&store).unwrap();
        assert!(destinations.contains(&(gmail, Some("STARRED".into()))));
        assert!(destinations.contains(&(imap, None)));
        view.scope = Some(imap);
        assert_eq!(view.folders(&store).unwrap(), [(imap, None)]);
        view.search = Some(Query::default());
        assert!(view.folders(&store).unwrap().is_empty());
    }

    #[test]
    fn the_list_end_says_why_no_more_rows_come() {
        let (work, home) = (AccountId(1), AccountId(2));
        let names = HashMap::from([
            (work, ("Work".to_string(), false)),
            (home, ("Home".to_string(), true)),
        ]);
        let window = |ended, error: Option<Error>| FolderWindow {
            remote: Some("INBOX".into()),
            next: Some(SyncCursor("p2".into())),
            ended,
            error,
            ..Default::default()
        };
        let state = |loading, more, windows: &HashMap<_, _>| {
            list_end(loading, more, windows, &names)["state"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let mut windows = HashMap::from([(work, window(false, None))]);
        assert_eq!(state(true, true, &windows), "loading");
        assert_eq!(state(false, true, &windows), "", "local rows still come");
        assert_eq!(state(false, false, &windows), "", "the server has more");
        windows.insert(work, window(true, None));
        assert_eq!(state(false, false, &windows), "end");
        for (error, expected) in [
            (Error::Offline("x".into()), "offline"),
            (Error::Auth("x".into()), "signin"),
            (
                Error::Server {
                    message: "x".into(),
                    retry_after: Some(60),
                },
                "busy",
            ),
            (
                Error::Server {
                    message: "x".into(),
                    retry_after: None,
                },
                "error",
            ),
        ] {
            windows.insert(home, window(false, Some(error)));
            assert_eq!(state(false, false, &windows), expected);
        }
        let line = list_end(false, false, &windows, &names);
        assert_eq!(
            line["account"], "Home",
            "the Unified Inbox names the account"
        );
        assert_eq!(line["provider"], "Gmail");
        windows.remove(&work);
        assert_eq!(list_end(false, false, &windows, &names)["account"], "");
        let virtual_view = HashMap::from([(work, FolderWindow::default())]);
        assert_eq!(state(false, false, &virtual_view), "end");
    }

    #[test]
    fn an_offline_page_resumes_its_cursor_and_an_exhausted_page_stays_done() {
        let mut window = FolderWindow {
            remote: Some("INBOX".into()),
            ..Default::default()
        };
        window.finish(Ok(Some(SyncCursor("page2".into()))));
        window.finish(Err(Error::Offline("lost connection".into())));
        assert!(!window.can_request());
        assert!(window.resume() && window.can_request());
        assert_eq!(window.next, Some(SyncCursor("page2".into())));
        window.finish(Ok(Some(SyncCursor("page2".into()))));
        assert!(
            !window.can_request() && !window.resume(),
            "a repeated cursor cannot spin"
        );
        window.finish(Ok(None));
        assert!(window.error.is_none() && !window.can_request());
    }

    #[test]
    fn a_near_end_request_keeps_paging_past_two_fully_cached_server_pages() {
        let account = AccountId(1);
        let mut folders = HashMap::from([(
            account,
            FolderWindow {
                remote: Some("INBOX".into()),
                ..Default::default()
            },
        )]);
        let loaded = 120;
        let target = loaded + PAGE as usize;
        assert_eq!(next_fill(target - loaded, true, &folders), Fill::Local);
        for token in ["second", "third"] {
            assert_eq!(
                next_fill(target - loaded, false, &folders),
                Fill::Remote(vec![account])
            );
            let folder = folders.get_mut(&account).unwrap();
            folder.busy = true;
            assert_eq!(next_fill(target - loaded, false, &folders), Fill::Wait);
            folders
                .get_mut(&account)
                .unwrap()
                .finish(Ok(Some(SyncCursor(token.into()))));
        }
        assert_eq!(
            next_fill(target - loaded, false, &folders),
            Fill::Remote(vec![account])
        );
        assert_eq!(next_fill(0, true, &folders), Fill::Done);
        folders.get_mut(&account).unwrap().finish(Ok(None));
        assert_eq!(next_fill(7, false, &folders), Fill::Done);
    }

    fn ids(v: &[i64]) -> Vec<ThreadId> {
        v.iter().map(|&i| ThreadId(i)).collect()
    }

    /// Applies `edits` to `old` as the model does.
    fn run(old: &[ThreadId], new: &[ThreadId], edits: &[Edit]) -> Vec<ThreadId> {
        let mut order = old.to_vec();
        for edit in edits {
            match *edit {
                Edit::Remove { first, last } => {
                    order.drain(first..=last);
                }
                Edit::Move { from, to } => {
                    let moved = order.remove(from);
                    order.insert(to, moved);
                }
                Edit::Insert { at, count } => {
                    order.splice(at..at, new[at..at + count].iter().copied());
                }
            }
        }
        order
    }

    #[test]
    fn common_changes_are_one_edit() {
        let old = ids(&[5, 4, 3, 2, 1]);
        // New mail on top: one insert of the run.
        let new = ids(&[7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(edits(&old, &new), [Edit::Insert { at: 0, count: 2 }]);
        // Two neighbors archived: one removal.
        let new = ids(&[5, 2, 1]);
        assert_eq!(edits(&old, &new), [Edit::Remove { first: 1, last: 2 }]);
        // A reply moves a thread to the top: one move.
        let new = ids(&[2, 5, 4, 3, 1]);
        assert_eq!(edits(&old, &new), [Edit::Move { from: 3, to: 0 }]);
        assert!(edits(&old, &old).is_empty());
    }

    #[test]
    fn any_change_ends_in_the_new_order() {
        // A small deterministic generator: every mix of removals, inserts and moves.
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..2000 {
            let old: Vec<i64> = (0..next(12) as i64).collect();
            let mut new: Vec<i64> = old.iter().copied().filter(|_| next(4) != 0).collect();
            for _ in 0..next(4) {
                let at = next(new.len() as u64 + 1) as usize;
                new.insert(at, 100 + next(1000) as i64);
            }
            new.dedup();
            let unique: HashSet<i64> = new.iter().copied().collect();
            if unique.len() != new.len() {
                continue;
            }
            for _ in 0..next(3) {
                if new.len() > 1 {
                    let a = next(new.len() as u64) as usize;
                    let b = next(new.len() as u64) as usize;
                    new.swap(a, b);
                }
            }
            let (old, new) = (ids(&old), ids(&new));
            assert_eq!(
                run(&old, &new, &edits(&old, &new)),
                new,
                "{old:?} -> {new:?}"
            );
        }
    }
}
