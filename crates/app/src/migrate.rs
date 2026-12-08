//! `Migrate` (QML singleton): import from and export to other mail apps (docs/adr/0027). It finds
//! the other apps, counts their local mail, runs, pauses and continues imports into the account
//! on this computer, and exports. All file and store work runs on threads of its own, never on the
//! GUI thread; answers come back as properties and signals. The import itself is `run.rs`, the
//! exports `export.rs`, the JSON of a scan `apps.rs`.
//!
//! JSON to QML:
//! - `apps`: `[{id, app, name, install, running, profile, accounts, local, signatures,
//!   needsAccess, accessPath}]`. `app` is `thunderbird`, `betterbird`, `seamonkey`, `geary`,
//!   `kmail`, `evolution`, `claws` or `applemail`; `name` is the app's own name; `install` is
//!   `native`, `flatpak` or `snap`; `running`: the app runs now (Hyperbox only reads, so the
//!   person can go on); `profile`: the profile's name when the app has several. `accounts`:
//!   `[{key, address, label, kind, signIn, needsCheck, alreadyAdded, request}]` with `kind`
//!   `imap`, `google`, `microsoft` or `pop`, `signIn` `password`, `oauth` or `other`,
//!   `alreadyAdded` when an account has the address (any case; it follows the accounts as they
//!   change), and `request` the JSON that `AccountSetup.check`, `AccountSetup.save` and
//!   `AddAccount.fill()` take (`{address, name, settings, profile}`; `null` for POP, which
//!   Hyperbox does not add). `local`: `[{key, label, format, folders, messages, bytes}]`, `format`
//!   `mbox`, `maildir`, `mh`, `emlx` or `eml`, `messages` -1 until `count` counted it.
//!   `signatures`: `[{key, address, isHtml}]`. A `key` comes from the store's folder or the
//!   signature's text, so a new scan never changes what it names. `needsAccess`: macOS keeps the
//!   app's folder (`accessPath`) from Hyperbox until the person gives it Full Disk Access
//!   (`openAccessSettings`).
//! - `run`: `{state, reason, message, stopping, appId, label, done, total, added, existing,
//!   copies, problems, bytesNeeded, startedAt, finishedAt, resumedAt, resumedDone, id,
//!   signatures: {added, existing, skipped}, sources}`. `state` is `idle`, `running`, `paused`,
//!   `done` or `cancelled`; `reason` (why it paused, ended by itself or did not start) is `""`,
//!   `disk`, `error` or `access`, with `message` for people (a paused run keeps both after a
//!   restart); `stopping` is `pause` or `cancel` while the run finishes its batch for that click;
//!   `appId` is the `apps` id the run imports from, or `files`; `label` is the source it reads;
//!   `done` of `total` messages read (`total` 0 while a source is not counted); `existing` were
//!   in Hyperbox already, `copies` came twice in one source, `problems` did not import (their
//!   bytes are in `problemsFolder()`); `bytesNeeded` is the space a `disk` reason asks for;
//!   times are Unix milliseconds; `resumedAt` and `resumedDone` are when the run last went on and
//!   its `done` then, for the time left. `sources`: `[{label, kind, state, done, total, added,
//!   existing, copies, skipped, problems, folder, folders}]` in order, `kind` `mail` or
//!   `signatures`, `state` `done`, `current` or `waiting`, `total` -1 when not counted, `folder`
//!   the folder it reads (from 1) of `folders`. It changes at most 10 times a second.
//! - `lastRun`: `{finishedAt, state, app, appId, added, existing, copies, problems, problemsPath,
//!   sources}` of the last run that ended, or `null`; `app` is the app's name; `problemsPath` is
//!   a `file:` URL, or empty with no problem kept; `sources` as in `run`.
//! - `local`: `{messages, bytes, folders, stores, calendars, people}`: the account on this
//!   computer (zeros without one), `stores` the names of its top folders (one per imported
//!   store), and the calendars and the people that an export writes.
//! - `exporting`: `{state, what, path, message}`; `state` `idle`, `running`, `done` or `failed`;
//!   `what` `mail`, `calendars`, `people`, `accounts` or `everything`; `path` the `file:` URL of
//!   the new folder or file; `message` why it failed.
//! - `inspected(json)`, the answer of `inspect(url)`: `{url, ok: true, label, format, folders,
//!   bytes}` or `{url, ok: false, unsupported, hint}`, `unsupported` `pst`, `olm`, `mab`,
//!   `unknown`, or `""` when the file did not open; `hint` says what to do.
//! - `finished(json)`: a run ended (`done` or `cancelled`), with the `run` JSON.
//! - `spaceChecked(json)`, the answer of `space(selection)`: `{needed, free, enough}`.
//! - `exported(json)`: `{ok, what, path, count, missing: [{folder, subject}], skipped,
//!   message}`: `count` messages, events, people or accounts written; `missing` the messages whose
//!   file was gone (the export went on); `skipped` events that did not write.
//!
//! A selection (`space`, `start`) is `{app: id, local: [keys], signatures: [keys]}` for an app of
//! the last scan, or `{paths: [file URLs]}` for files and folders the person picked (`inspect`
//! each first, so `space` knows its size).
//!
//! `Migrate` uses the mail service from its first use: touch it only behind `window.mailOpen`.
//! Its setup runs on a thread, so the GUI thread never waits for the store.
//!
//! Test environment: `HYPERBOX_IMPORT_HOME` is a fake home folder that the scan reads in place of
//! the person's (the fixtures of `hyperbox-migrate`), with the paths of this system.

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
        // The apps the last scan found (module doc).
        #[qproperty(QString, apps, READ, NOTIFY)]
        #[qproperty(bool, scanning, READ, NOTIFY)]
        #[qproperty(bool, counting, READ, NOTIFY)]
        #[qproperty(QString, run, READ, NOTIFY)]
        #[qproperty(QString, last_run, cxx_name = "lastRun", READ, NOTIFY)]
        #[qproperty(QString, local, READ, NOTIFY)]
        #[qproperty(QString, exporting, READ, NOTIFY)]
        type Migrate = super::MigrateRust;

        /// Looks for other mail apps (their config files and folder lists, no message): `apps`.
        #[qinvokable]
        fn scan(self: Pin<&mut Migrate>);
        /// Counts the messages of each local store of the app `app_id`: `messages` in `apps`. A
        /// new `count` or `scan` stops it.
        #[qinvokable]
        fn count(self: Pin<&mut Migrate>, app_id: &QString);
        /// `{needed, free, enough}` in bytes for a selection (`spaceChecked`): `enough` leaves
        /// 10% of `needed` and 200 MB free.
        #[qinvokable]
        fn space(self: Pin<&mut Migrate>, selection: &QString);
        /// Starts an import of a selection. A run that does not start says why in `run`.
        #[qinvokable]
        fn start(self: Pin<&mut Migrate>, selection: &QString);
        /// The run stops after its batch and waits.
        #[qinvokable]
        fn pause(self: Pin<&mut Migrate>);
        /// The paused run goes on.
        #[qinvokable]
        fn resume(self: Pin<&mut Migrate>);
        /// The run ends after its batch; what it imported stays.
        #[qinvokable]
        fn cancel(self: Pin<&mut Migrate>);
        /// Says what a picked file or folder is: `inspected`.
        #[qinvokable]
        fn inspect(self: Pin<&mut Migrate>, url: &QString);
        /// Exports the mail on this computer as `format` (`mbox`, `maildir` or `eml`) into a new
        /// folder "Hyperbox mail YYYY-MM-DD" in the folder `folder_url`.
        #[qinvokable]
        #[cxx_name = "exportMail"]
        fn export_mail(self: Pin<&mut Migrate>, folder_url: &QString, format: &QString);
        /// Every calendar, one `.ics` file each, into a new folder "Hyperbox calendars
        /// YYYY-MM-DD".
        #[qinvokable]
        #[cxx_name = "exportCalendars"]
        fn export_calendars(self: Pin<&mut Migrate>, folder_url: &QString);
        /// "People you mail.vcf".
        #[qinvokable]
        #[cxx_name = "exportPeople"]
        fn export_people(self: Pin<&mut Migrate>, folder_url: &QString);
        /// "Accounts.txt": the account list, with no password.
        #[qinvokable]
        #[cxx_name = "exportAccounts"]
        fn export_accounts(self: Pin<&mut Migrate>, folder_url: &QString);
        /// All of these and a README in a new folder "Hyperbox export YYYY-MM-DD".
        #[qinvokable]
        #[cxx_name = "exportEverything"]
        fn export_everything(self: Pin<&mut Migrate>, folder_url: &QString);
        /// The `file:` URL of the folder that holds the bytes of the messages a run could not
        /// import: the run on show, else the folder of all runs.
        #[qinvokable]
        #[cxx_name = "problemsFolder"]
        fn problems_folder(self: &Migrate) -> QString;
        /// Opens the system's setting that gives Hyperbox access to other apps' mail (macOS:
        /// Full Disk Access). Nothing elsewhere.
        #[qinvokable]
        #[cxx_name = "openAccessSettings"]
        fn open_access_settings(self: &Migrate);

        #[qsignal]
        fn inspected(self: Pin<&mut Migrate>, json: QString);
        #[qsignal]
        fn finished(self: Pin<&mut Migrate>, json: QString);
        #[qsignal]
        fn exported(self: Pin<&mut Migrate>, json: QString);
        #[qsignal]
        #[cxx_name = "spaceChecked"]
        fn space_checked(self: Pin<&mut Migrate>, json: QString);
    }

    impl cxx_qt::Initialize for Migrate {}
    impl cxx_qt::Threading for Migrate {}
}

mod apps;
pub(crate) mod export;
pub(crate) mod run;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_core::contract::model::Account;
use hyperbox_migrate::{FoundApp, FromPathError, LocalStore, Roots, UnsupportedFormat};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::service::{Service, service};
use apps::Counted;
use export::{Exporter, Format, What};
use run::{Importer, Limits, Plan, RunView, SignatureSpec};

pub struct MigrateRust {
    apps: QString,
    scanning: bool,
    counting: bool,
    run: QString,
    last_run: QString,
    local: QString,
    exporting: QString,
    /// What the last scan found, to resolve a selection.
    found: Vec<FoundApp>,
    /// The accounts as they are now, for `alreadyAdded`.
    accounts: Vec<Account>,
    counted: Counted,
    /// The stores of the files and folders `inspect` read, by their URL.
    picked: std::collections::HashMap<String, LocalStore>,
    /// Counts the scans: the answer of an older one is dropped.
    scans: u64,
    /// Stops the running count.
    count_stop: Arc<AtomicBool>,
    /// The state of the run last on show, to see it end.
    shown: (&'static str, i64),
    /// The service's data folder, once the setup thread read it.
    data: Option<PathBuf>,
}

impl Default for MigrateRust {
    fn default() -> Self {
        Self {
            apps: QString::from("[]"),
            scanning: false,
            counting: false,
            run: QString::from(view_json(&RunView::idle()).as_str()),
            last_run: QString::from("null"),
            local: QString::from(&*local_json(&LocalCounts::default()).to_string()),
            exporting: QString::from(r#"{"state":"idle","what":"","path":"","message":""}"#),
            found: Vec::new(),
            accounts: Vec::new(),
            counted: Counted::new(),
            picked: std::collections::HashMap::new(),
            scans: 0,
            count_stop: Arc::new(AtomicBool::new(false)),
            shown: ("idle", 0),
            data: None,
        }
    }
}

/// The import runs of the service's data folder; `None` in the demo, which keeps no mail on
/// this computer. Its first use waits for the store: call it off the GUI thread.
pub(crate) fn importer() -> Option<&'static Importer> {
    static IMPORTER: OnceLock<Option<Importer>> = OnceLock::new();
    IMPORTER
        .get_or_init(|| {
            let s = service();
            s.data_dir().map(|data| {
                Importer::new(
                    s,
                    data,
                    Arc::new(hyperbox_migrate::free_space),
                    Limits::default(),
                )
            })
        })
        .as_ref()
}

/// At the start of real mail: a run that was running goes on, on a thread of its own.
pub(crate) fn resume_at_start(service: &'static Service) {
    if service.data_dir().is_none() {
        return;
    }
    let started = std::thread::Builder::new()
        .name("hyperbox-import-start".into())
        .spawn(|| {
            if let Some(importer) = importer() {
                importer.at_start();
            }
        });
    if let Err(e) = started {
        log::warn!("the import state was not read at start: {e}");
    }
}

/// Runs `work` with the importer on a thread of its own; `None` in the demo.
fn with_importer(work: impl FnOnce(Option<&'static Importer>) + Send + 'static) {
    if let Err(e) = std::thread::Builder::new()
        .name("hyperbox-import-ask".into())
        .spawn(move || work(importer()))
    {
        log::warn!("an import request did not start: {e}");
    }
}

fn view_json(view: &RunView) -> String {
    serde_json::to_string(view).unwrap_or_else(|_| "{}".into())
}

/// The sum of the file sizes under `dir`.
pub(crate) fn folder_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_bytes(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// A local path from a `file:` URL or an absolute path; `None` for anything else.
pub(crate) fn local_path(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    if let Ok(url) = url::Url::parse(text)
        && url.scheme() == "file"
    {
        return url.to_file_path().ok();
    }
    let path = PathBuf::from(text);
    path.is_absolute().then_some(path)
}

/// What a picked file or folder is.
pub(crate) fn inspect_json(url: &str) -> (Value, Option<LocalStore>) {
    let Some(path) = local_path(url) else {
        return (
            json!({
                "url": url, "ok": false, "unsupported": "",
                "hint": "Hyperbox can import only files on this computer.",
            }),
            None,
        );
    };
    match LocalStore::from_path(&path) {
        Ok(store) => (
            json!({
                "url": url, "ok": true, "label": store.label,
                "format": apps::format_key(store.format),
                "folders": store.folders.len(), "bytes": apps::store_bytes(&store),
            }),
            Some(store),
        ),
        Err(FromPathError::Unsupported { format, hint }) => (
            json!({
                "url": url, "ok": false, "hint": hint,
                "unsupported": match format {
                    UnsupportedFormat::Pst => "pst",
                    UnsupportedFormat::Olm => "olm",
                    UnsupportedFormat::Mab => "mab",
                    UnsupportedFormat::Unknown => "unknown",
                },
            }),
            None,
        ),
        Err(FromPathError::Io(_)) => (
            json!({
                "url": url, "ok": false, "unsupported": "",
                "hint": "Hyperbox cannot open this file. Check that it is there and that you can read it.",
            }),
            None,
        ),
    }
}

/// The roots a scan reads: `HYPERBOX_IMPORT_HOME` (tests), else this user's.
fn roots() -> Option<Roots> {
    let os = crate::platform::current().mail_apps_os()?;
    match std::env::var_os("HYPERBOX_IMPORT_HOME").filter(|h| !h.is_empty()) {
        Some(home) => Some(Roots::under(Path::new(&home), os)),
        None => Roots::from_env(os),
    }
}

/// A selection of `space` and `start` (module doc).
#[derive(Deserialize, Default)]
struct Selection {
    #[serde(default)]
    app: Option<String>,
    #[serde(default)]
    local: Vec<String>,
    #[serde(default)]
    signatures: Vec<String>,
    #[serde(default)]
    paths: Vec<String>,
}

/// The app id of a run of picked files and folders, and the app name of their sources.
const FILES_ID: &str = "files";
const FILES: &str = "Files";

impl MigrateRust {
    /// The plan of a selection, and the picked paths `inspect` did not read yet.
    fn plan(&self, selection: &Selection) -> Result<(Plan, Vec<String>), String> {
        let app = selection
            .app
            .as_deref()
            .and_then(|id| self.found.iter().find(|a| apps::app_id(a) == id));
        let mut plan = Plan::new(&app.map_or_else(|| FILES_ID.to_owned(), apps::app_id));
        if let Some(app) = app {
            let id = apps::app_id(app);
            let name = app.app.name();
            for store in &app.local {
                let key = apps::local_key(store);
                if selection.local.contains(&key) {
                    let total = self.counted.get(&(id.clone(), key)).copied();
                    plan.mail(name, store.clone(), total)?;
                }
            }
            let signatures: Vec<SignatureSpec> = app
                .signatures
                .iter()
                .filter(|s| selection.signatures.contains(&apps::signature_key(s)))
                .map(Into::into)
                .collect();
            plan.signatures(name, signatures)?;
        }
        let mut unread = Vec::new();
        for url in &selection.paths {
            match self.picked.get(url) {
                Some(store) => plan.mail(FILES, store.clone(), None)?,
                None => unread.push(url.clone()),
            }
        }
        Ok((plan, unread))
    }
}

/// What `local` shows.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct LocalCounts {
    pub messages: usize,
    pub bytes: u64,
    pub folders: usize,
    pub stores: Vec<String>,
    pub calendars: usize,
    pub people: usize,
}

fn local_json(counts: &LocalCounts) -> Value {
    json!({
        "messages": counts.messages,
        "bytes": counts.bytes,
        "folders": counts.folders,
        "stores": counts.stores,
        "calendars": counts.calendars,
        "people": counts.people,
    })
}

/// The mail on this computer, the calendars and the people, as `local` shows them. Blocks on the
/// store: call it off the GUI thread.
pub(crate) fn local_counts(s: &Service) -> LocalCounts {
    let calendars = s
        .block_on(s.calendar_read(|store| Ok(store.calendars()?.len())))
        .unwrap_or_else(|e| {
            log::warn!("the calendars were not counted: {e}");
            0
        });
    let people = export::people(s).map_or(0, |people| people.len());
    let Some(account) = s.block_on(s.local_account(false)).ok().flatten() else {
        return LocalCounts {
            calendars,
            people,
            ..LocalCounts::default()
        };
    };
    let messages = s.block_on(s.local_message_count(account));
    let folders = s
        .block_on(s.read(move |store| store.folders(account)))
        .unwrap_or_default();
    let own = hyperbox_backends::local::first_folders();
    let stores = folders
        .iter()
        .filter_map(|f| hyperbox_backends::local::folder_path(&f.remote_id))
        .filter(|path| path.len() == 1)
        .filter(|path| {
            !own.iter().any(|f| f.name == path[0]) && path[0] != hyperbox_backends::local::RECOVERED
        })
        .map(|mut path| path.remove(0))
        .collect();
    let bytes = s
        .data_dir()
        .map_or(0, |data| folder_bytes(&data.join("local-mail")));
    LocalCounts {
        messages,
        bytes,
        folders: folders.len(),
        stores,
        calendars,
        people,
    }
}

impl cxx_qt::Initialize for qobject::Migrate {
    /// On a thread of its own (the store may still open): shows the run and the last run as they
    /// change (at most 10 times a second), the mail on this computer, and `alreadyAdded` as the
    /// accounts change.
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let started = std::thread::Builder::new()
            .name("hyperbox-migrate".into())
            .spawn(move || {
                let s = service();
                let data = s.data_dir().map(Path::to_path_buf);
                let _ = qt.queue(move |mut migrate| {
                    migrate.as_mut().rust_mut().data = data;
                    migrate.as_mut().refresh_local();
                });
                let mut accounts = s.watch_accounts();
                let accounts_qt = qt.clone();
                s.spawn(async move {
                    loop {
                        let now: Vec<Account> = accounts.borrow_and_update().values().cloned().collect();
                        let queued = accounts_qt.queue(move |mut migrate| {
                            migrate.as_mut().rust_mut().accounts = now;
                            migrate.as_mut().show_apps();
                        });
                        if queued.is_err() || accounts.changed().await.is_err() {
                            return;
                        }
                    }
                });
                let Some(importer) = importer() else {
                    return;
                };
                let mut view = importer.view();
                let run_qt = qt.clone();
                s.spawn(async move {
                    loop {
                        let shown = view.borrow_and_update().clone();
                        let queued = run_qt.queue(move |mut migrate| migrate.as_mut().show_run(shown));
                        if queued.is_err() || view.changed().await.is_err() {
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                });
                let mut last = importer.last();
                s.spawn(async move {
                    loop {
                        let text = last.borrow_and_update().to_string();
                        let queued = qt.queue(move |mut migrate| {
                            migrate.as_mut().set_last_run(QString::from(text.as_str()));
                        });
                        if queued.is_err() || last.changed().await.is_err() {
                            return;
                        }
                    }
                });
            });
        if let Err(e) = started {
            log::warn!("the import setup did not start: {e}");
        }
    }
}

/// A property setter that notifies only on a change.
macro_rules! setter {
    ($set:ident, $field:ident, $changed:ident, $ty:ty) => {
        fn $set(mut self: Pin<&mut Self>, value: $ty) {
            if self.$field != value {
                self.as_mut().rust_mut().$field = value;
                self.$changed();
            }
        }
    };
}

impl qobject::Migrate {
    setter!(set_apps, apps, apps_changed, QString);
    setter!(set_scanning, scanning, scanning_changed, bool);
    setter!(set_counting, counting, counting_changed, bool);
    setter!(set_run, run, run_changed, QString);
    setter!(set_last_run, last_run, last_run_changed, QString);
    setter!(set_local, local, local_changed, QString);
    setter!(set_exporting, exporting, exporting_changed, QString);

    /// `apps` from the last scan, the counts and the accounts now.
    fn show_apps(self: Pin<&mut Self>) {
        let json = apps::apps_json(&self.found, &self.accounts, &self.counted).to_string();
        self.set_apps(QString::from(json.as_str()));
    }

    fn show_run(mut self: Pin<&mut Self>, view: RunView) {
        let json = view_json(&view);
        let was = self.rust().shown;
        self.as_mut().rust_mut().shown = (view.state, view.id);
        self.as_mut().set_run(QString::from(json.as_str()));
        let ended = matches!(view.state, "done" | "cancelled");
        if ended && was != (view.state, view.id) {
            self.as_mut().refresh_local();
            self.finished(QString::from(json.as_str()));
        }
    }

    /// Reads `local` again, on a thread of its own.
    fn refresh_local(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let text = local_json(&local_counts(service())).to_string();
            let _ = qt.queue(move |mut migrate| {
                migrate.as_mut().set_local(QString::from(text.as_str()));
            });
        });
    }

    fn scan(mut self: Pin<&mut Self>) {
        let scan = self.rust().scans + 1;
        self.as_mut().rust_mut().scans = scan;
        self.rust().count_stop.store(true, Ordering::Release);
        self.as_mut().set_counting(false);
        self.as_mut().set_scanning(true);
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let found = roots().map_or_else(Vec::new, |roots| hyperbox_migrate::scan(&roots));
            let _ = qt.queue(move |mut migrate| {
                if migrate.rust().scans != scan {
                    return;
                }
                let mut this = migrate.as_mut().rust_mut();
                // A store's count stays while the store does: its key names the same folder.
                let ids: std::collections::HashSet<(String, String)> = found
                    .iter()
                    .flat_map(|app| {
                        let id = apps::app_id(app);
                        app.local.iter().map(move |s| (id.clone(), apps::local_key(s)))
                    })
                    .collect();
                this.counted.retain(|key, _| ids.contains(key));
                this.found = found;
                migrate.as_mut().show_apps();
                migrate.as_mut().set_scanning(false);
            });
        });
    }

    fn count(mut self: Pin<&mut Self>, app_id: &QString) {
        let id = app_id.to_string();
        let Some(app) = self.found.iter().find(|a| apps::app_id(a) == id).cloned() else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let old = std::mem::replace(&mut self.as_mut().rust_mut().count_stop, Arc::clone(&stop));
        old.store(true, Ordering::Release);
        self.as_mut().set_counting(true);
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            for store in &app.local {
                let Ok(counts) = hyperbox_migrate::count(store, &stop) else {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    continue;
                };
                let messages: u64 = counts.iter().map(|c| c.messages).sum();
                let key = (id.clone(), apps::local_key(store));
                let stop = Arc::clone(&stop);
                let _ = qt.queue(move |mut migrate| {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    migrate.as_mut().rust_mut().counted.insert(key, messages);
                    migrate.as_mut().show_apps();
                });
            }
            let _ = qt.queue(move |mut migrate| {
                if !stop.load(Ordering::Acquire) {
                    migrate.as_mut().set_counting(false);
                }
            });
        });
    }

    fn space(self: Pin<&mut Self>, selection: &QString) {
        let selection: Selection = serde_json::from_str(&selection.to_string()).unwrap_or_default();
        let needed = self.plan(&selection).map_or(0, |(plan, _)| plan.bytes);
        let qt = self.qt_thread();
        with_importer(move |importer| {
            let free = importer.map_or(0, Importer::free);
            let json = json!({
                "needed": needed,
                "free": free,
                "enough": run::enough(needed, free),
            })
            .to_string();
            let _ = qt.queue(move |migrate| migrate.space_checked(QString::from(json.as_str())));
        });
    }

    fn start(self: Pin<&mut Self>, selection: &QString) {
        let selection: Selection = serde_json::from_str(&selection.to_string()).unwrap_or_default();
        let planned = self.plan(&selection);
        let qt = self.qt_thread();
        with_importer(move |importer| {
            let refuse = |message: String| {
                let _ = qt.queue(move |mut m| m.as_mut().show_refused(message));
            };
            let Some(importer) = importer else {
                return refuse("The demo cannot keep mail on this computer.".into());
            };
            let (mut plan, unread) = match planned {
                Ok(planned) => planned,
                Err(message) => return refuse(message),
            };
            for url in unread {
                let added = match inspect_json(&url) {
                    (_, Some(store)) => plan.mail(FILES, store, None),
                    (answer, None) => Err(answer["hint"].as_str().unwrap_or_default().to_owned()),
                };
                if let Err(message) = added {
                    return refuse(message);
                }
            }
            if let Err(message) = importer.start(plan) {
                // A full disk shows in the run itself, with the space it needs.
                if importer.view().borrow().reason != "disk" {
                    refuse(message);
                }
            }
        });
    }

    /// A run that did not start: `run` says why.
    fn show_refused(self: Pin<&mut Self>, message: String) {
        // A run that runs or waits stays on show: the UI offers no new run then.
        let shown: Value = serde_json::from_str(&self.run.to_string()).unwrap_or_default();
        if matches!(shown["state"].as_str(), Some("running" | "paused")) {
            log::warn!("an import did not start: {message}");
            return;
        }
        let view = RunView {
            state: "idle",
            reason: "error",
            message,
            ..RunView::default()
        };
        self.set_run(QString::from(view_json(&view).as_str()));
    }

    fn pause(self: Pin<&mut Self>) {
        with_importer(|importer| {
            if let Some(importer) = importer {
                importer.pause();
            }
        });
    }

    fn resume(self: Pin<&mut Self>) {
        with_importer(|importer| {
            if let Some(importer) = importer {
                importer.resume();
            }
        });
    }

    fn cancel(self: Pin<&mut Self>) {
        with_importer(|importer| {
            if let Some(importer) = importer {
                importer.cancel();
            }
        });
    }

    fn inspect(self: Pin<&mut Self>, url: &QString) {
        let url = url.to_string();
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let (answer, store) = inspect_json(&url);
            let text = answer.to_string();
            let _ = qt.queue(move |mut migrate| {
                if let Some(store) = store {
                    migrate.as_mut().rust_mut().picked.insert(url, store);
                }
                migrate.inspected(QString::from(text.as_str()));
            });
        });
    }

    fn export_mail(mut self: Pin<&mut Self>, folder_url: &QString, format: &QString) {
        match Format::parse(&format.to_string()) {
            Some(format) => self.export(What::Mail(format), folder_url),
            None => {
                log::warn!("an export asked for an unknown mail format: {format}");
                let (state, answer) = exported_json(
                    "mail",
                    &Err("Hyperbox cannot write mail in this format.".into()),
                );
                self.as_mut()
                    .set_exporting(QString::from(state.to_string().as_str()));
                self.exported(QString::from(answer.to_string().as_str()));
            }
        }
    }

    fn export_calendars(self: Pin<&mut Self>, folder_url: &QString) {
        self.export(What::Calendars, folder_url);
    }

    fn export_people(self: Pin<&mut Self>, folder_url: &QString) {
        self.export(What::People, folder_url);
    }

    fn export_accounts(self: Pin<&mut Self>, folder_url: &QString) {
        self.export(What::Accounts, folder_url);
    }

    fn export_everything(self: Pin<&mut Self>, folder_url: &QString) {
        self.export(What::Everything, folder_url);
    }

    /// Runs one export on a thread of its own; one at a time.
    fn export(mut self: Pin<&mut Self>, what: What, folder_url: &QString) {
        let shown: Value = serde_json::from_str(&self.exporting.to_string()).unwrap_or_default();
        if shown["state"] == "running" {
            return;
        }
        let key = what.key();
        let running = json!({ "state": "running", "what": key, "path": "", "message": "" });
        self.as_mut()
            .set_exporting(QString::from(running.to_string().as_str()));
        let url = folder_url.to_string();
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let result = match local_path(&url) {
                Some(dir) => Exporter {
                    service: service(),
                    free: Arc::new(hyperbox_migrate::free_space),
                    today: today(),
                }
                .export(what, &dir),
                None => Err("Pick a folder on this computer.".into()),
            };
            let (state, answer) = exported_json(key, &result);
            let _ = qt.queue(move |mut migrate| {
                migrate
                    .as_mut()
                    .set_exporting(QString::from(state.to_string().as_str()));
                migrate.as_mut().refresh_local();
                migrate.exported(QString::from(answer.to_string().as_str()));
            });
        });
    }

    fn problems_folder(&self) -> QString {
        let Some(data) = self.data.as_deref() else {
            return QString::default();
        };
        let shown: Value = serde_json::from_str(&self.run.to_string()).unwrap_or_default();
        let run = shown["id"].as_i64().filter(|id| *id > 0);
        let folder = run::problems_folder(data, run);
        let folder = if folder.is_dir() {
            folder
        } else {
            run::problems_folder(data, None)
        };
        QString::from(run::file_url(&folder).as_str())
    }

    fn open_access_settings(&self) {
        crate::platform::current().open_disk_access_settings();
    }
}

/// `exporting` and the `exported` answer of an export's result.
pub(crate) fn exported_json(
    what: &str,
    result: &Result<export::Exported, String>,
) -> (Value, Value) {
    match result {
        Ok(done) => {
            let path = run::file_url(&done.path);
            let missing: Vec<Value> = done
                .missing
                .iter()
                .map(|m| json!({ "folder": m.folder.join("/"), "subject": m.subject }))
                .collect();
            (
                json!({ "state": "done", "what": what, "path": path, "message": "" }),
                json!({
                    "ok": true, "what": what, "path": path, "count": done.count,
                    "missing": missing, "skipped": done.skipped, "message": "",
                }),
            )
        }
        Err(message) => (
            json!({ "state": "failed", "what": what, "path": "", "message": message }),
            json!({
                "ok": false, "what": what, "path": "", "count": 0, "missing": [],
                "skipped": 0, "message": message,
            }),
        ),
    }
}

/// Today in this computer's zone, `YYYY-MM-DD`.
fn today() -> String {
    jiff::Zoned::now().date().to_string()
}
