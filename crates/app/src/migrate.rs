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
//!   `alreadyAdded` when an account has the address (any case), and `request` the JSON that
//!   `AccountSetup.check`, `AccountSetup.save` and `AddAccount.fill()` take (`{address, name,
//!   settings, profile}`; `null` for POP, which Hyperbox does not add). `local`: `[{key, label,
//!   format, folders, messages, bytes}]`, `format` `mbox`, `maildir`, `mh`, `emlx` or `eml`,
//!   `messages` -1 until `count` counted it. `signatures`: `[{key, address, isHtml}]`.
//!   `needsAccess`: macOS keeps the app's folder (`accessPath`) from Hyperbox until the person
//!   gives it Full Disk Access (`openAccessSettings`).
//! - `run`: `{state, reason, message, label, done, total, added, existing, copies, problems,
//!   bytesNeeded, startedAt, finishedAt, id, signatures: {added, existing, skipped}}`. `state` is
//!   `idle`, `running`, `paused`, `done` or `cancelled`; `reason` (why it paused or did not
//!   start) is `""`, `disk`, `error` or `access`, with `message` for people; `label` is the
//!   source it reads; `done` of `total` messages read (`total` 0 while not counted); `existing`
//!   were in Hyperbox already, `copies` came twice in one source, `problems` did not import (their
//!   bytes are in `problemsFolder()`); `bytesNeeded` is the space a `disk` reason asks for;
//!   times are Unix milliseconds. It changes at most 10 times a second.
//! - `lastRun`: `{finishedAt, app, added, existing, problems, problemsPath}` of the last run that
//!   ended, or `null`; `problemsPath` is a `file:` URL, or empty with no problem kept.
//! - `local`: `{messages, bytes, folders}` of the account on this computer; zeros without one.
//! - `exporting`: `{state, what, path, message}`; `state` `idle`, `running`, `done` or `failed`;
//!   `what` `mail`, `calendars`, `people`, `accounts` or `everything`; `path` the `file:` URL of
//!   the new folder or file; `message` why it failed.
//! - `inspected(json)`, the answer of `inspect(url)`: `{url, ok: true, label, format, folders,
//!   bytes}` or `{url, ok: false, unsupported, hint}`, `unsupported` `pst`, `olm`, `mab`,
//!   `unknown`, or `""` when the file did not open; `hint` says what to do.
//! - `finished(json)`: a run ended (`done` or `cancelled`), with the `run` JSON.
//! - `exported(json)`: `{ok, what, path, count, missing: [{folder, subject}], skipped,
//!   message}`: `count` messages, events, people or accounts written; `missing` the messages whose
//!   file was gone (the export went on); `skipped` events that did not write.
//!
//! A selection (`space`, `start`) is `{app: id, local: [keys], signatures: [keys]}` for an app of
//! the last scan, or `{paths: [file URLs]}` for files and folders the person picked (`inspect`
//! each first, so `space` knows its size).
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
        /// `{needed, free, enough}` in bytes for a selection: `enough` leaves 10% of `needed`
        /// and 200 MB free.
        #[qinvokable]
        fn space(self: &Migrate, selection: &QString) -> QString;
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
    }

    impl cxx_qt::Initialize for Migrate {}
    impl cxx_qt::Threading for Migrate {}
}

mod apps;
pub(crate) mod export;
pub(crate) mod run;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_migrate::{FoundApp, FromPathError, LocalStore, Roots, UnsupportedFormat};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::service::{Service, service};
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
    /// The messages of each counted local store, by app id and index.
    counted: HashMap<(String, usize), u64>,
    /// The stores of the files and folders `inspect` read, by their URL.
    picked: HashMap<String, LocalStore>,
    /// Counts the scans: the answer of an older one is dropped.
    scans: u64,
    /// Stops the running count.
    count_stop: Arc<AtomicBool>,
    /// The state of the run last on show, to see it end.
    shown: (&'static str, i64),
}

impl Default for MigrateRust {
    fn default() -> Self {
        Self {
            apps: QString::from("[]"),
            scanning: false,
            counting: false,
            run: QString::from(view_json(&RunView::idle()).as_str()),
            last_run: QString::from("null"),
            local: QString::from(r#"{"messages":0,"bytes":0,"folders":0}"#),
            exporting: QString::from(r#"{"state":"idle","what":"","path":"","message":""}"#),
            found: Vec::new(),
            counted: HashMap::new(),
            picked: HashMap::new(),
            scans: 0,
            count_stop: Arc::new(AtomicBool::new(false)),
            shown: ("idle", 0),
        }
    }
}

/// The import runs of the service's data folder; `None` in the demo, which keeps no mail on
/// this computer.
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

impl MigrateRust {
    /// The plan of a selection, and the picked paths `inspect` did not read yet.
    fn plan(&self, selection: &Selection) -> (Plan, Vec<String>) {
        let mut plan = Plan::default();
        if let Some(app) = selection
            .app
            .as_deref()
            .and_then(|id| self.found.iter().find(|a| apps::app_id(a) == id))
        {
            let name = app.app.name();
            for (i, store) in app.local.iter().enumerate() {
                if selection.local.contains(&apps::local_key(i)) {
                    plan.mail(name, store.clone());
                }
            }
            let signatures: Vec<SignatureSpec> = app
                .signatures
                .iter()
                .enumerate()
                .filter(|(i, _)| selection.signatures.contains(&apps::signature_key(*i)))
                .map(|(_, s)| s.into())
                .collect();
            plan.signatures(name, signatures);
        }
        let mut unread = Vec::new();
        for url in &selection.paths {
            match self.picked.get(url) {
                Some(store) => plan.mail(FILES, store.clone()),
                None => unread.push(url.clone()),
            }
        }
        (plan, unread)
    }
}

/// The app name of files and folders the person picked.
const FILES: &str = "Files";

impl cxx_qt::Initialize for qobject::Migrate {
    /// Shows the run and the last run as they change (at most 10 times a second), and the mail on
    /// this computer.
    fn initialize(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        let run_qt = self.qt_thread();
        self.refresh_local();
        let Some(importer) = importer() else {
            return;
        };
        let s = service();
        let mut view = importer.view();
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
            let s = service();
            let counts = (|| {
                let Some(account) = s.block_on(s.local_account(false)).ok().flatten() else {
                    return json!({ "messages": 0, "bytes": 0, "folders": 0 });
                };
                let messages = s.block_on(s.local_message_count(account));
                let folders = s
                    .block_on(s.read(move |store| store.folders(account)))
                    .map_or(0, |f| f.len());
                let bytes = s
                    .data_dir()
                    .map_or(0, |data| folder_bytes(&data.join("local-mail")));
                json!({ "messages": messages, "bytes": bytes, "folders": folders })
            })();
            let text = counts.to_string();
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
            let json = apps::apps_json(&found, &service().accounts(), &HashMap::new()).to_string();
            let _ = qt.queue(move |mut migrate| {
                if migrate.rust().scans != scan {
                    return;
                }
                let mut this = migrate.as_mut().rust_mut();
                this.found = found;
                this.counted.clear();
                migrate.as_mut().set_apps(QString::from(json.as_str()));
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
            for (index, store) in app.local.iter().enumerate() {
                let Ok(counts) = hyperbox_migrate::count(store, &stop) else {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    continue;
                };
                let messages: u64 = counts.iter().map(|c| c.messages).sum();
                let (id, stop) = (id.clone(), Arc::clone(&stop));
                let _ = qt.queue(move |mut migrate| {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    migrate
                        .as_mut()
                        .rust_mut()
                        .counted
                        .insert((id, index), messages);
                    let json =
                        apps::apps_json(&migrate.found, &service().accounts(), &migrate.counted)
                            .to_string();
                    migrate.as_mut().set_apps(QString::from(json.as_str()));
                });
            }
            let _ = qt.queue(move |mut migrate| {
                if !stop.load(Ordering::Acquire) {
                    migrate.as_mut().set_counting(false);
                }
            });
        });
    }

    fn space(&self, selection: &QString) -> QString {
        let selection: Selection = serde_json::from_str(&selection.to_string()).unwrap_or_default();
        let (plan, _) = self.plan(&selection);
        let free = importer().map_or(0, Importer::free);
        let json = json!({
            "needed": plan.bytes,
            "free": free,
            "enough": run::enough(plan.bytes, free),
        });
        QString::from(json.to_string().as_str())
    }

    fn start(mut self: Pin<&mut Self>, selection: &QString) {
        let Some(importer) = importer() else {
            self.as_mut()
                .show_refused("The demo cannot keep mail on this computer.".into());
            return;
        };
        let selection: Selection = serde_json::from_str(&selection.to_string()).unwrap_or_default();
        let (mut plan, unread) = self.plan(&selection);
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            for url in unread {
                match inspect_json(&url) {
                    (_, Some(store)) => plan.mail(FILES, store),
                    (answer, None) => {
                        let hint = answer["hint"].as_str().unwrap_or_default().to_owned();
                        let _ = qt.queue(move |mut m| m.as_mut().show_refused(hint));
                        return;
                    }
                }
            }
            if let Err(message) = importer.start(plan) {
                // A full disk shows in the run itself, with the space it needs.
                if importer.view().borrow().reason != "disk" {
                    let _ = qt.queue(move |mut m| m.as_mut().show_refused(message));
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
        if let Some(importer) = importer() {
            importer.pause();
        }
    }

    fn resume(self: Pin<&mut Self>) {
        if let Some(importer) = importer() {
            std::thread::spawn(|| importer.resume());
        }
    }

    fn cancel(self: Pin<&mut Self>) {
        if let Some(importer) = importer() {
            std::thread::spawn(|| importer.cancel());
        }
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

    fn export_mail(self: Pin<&mut Self>, folder_url: &QString, format: &QString) {
        match Format::parse(&format.to_string()) {
            Some(format) => self.export(What::Mail(format), folder_url),
            None => log::warn!("an export asked for an unknown mail format"),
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
        let Some(importer) = importer() else {
            return QString::default();
        };
        let shown: Value = serde_json::from_str(&self.run.to_string()).unwrap_or_default();
        let run = shown["id"].as_i64().filter(|id| *id > 0);
        let folder = importer.problems_folder(run);
        let folder = if folder.is_dir() {
            folder
        } else {
            importer.problems_folder(None)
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
