//! `Migrate` (QML singleton): finds the accounts of other mail apps on this computer, so the
//! person can add them to Hyperbox (docs/adr/0027). It reads only the account settings of the
//! other apps (`hyperbox-migrate`), never a password or a message. The person signs in again in
//! Hyperbox, and the mail comes from the server.
//!
//! JSON to QML, the answer of `scan()` in `scanned(json)`:
//! `[{app, name, profile_name, accounts: [{address, name, label, kind, sign_in, needs_check,
//! added, found}]}]`, one entry per app profile that has an account.
//! - `app` is `thunderbird`, `betterbird`, `seamonkey`, `geary`, `kmail`, `evolution` or
//!   `claws`; `name` is the app's own name ("Claws Mail"); `profile_name` is the profile's name
//!   when the app has several ("default-release"), else empty.
//! - `address`, `name` (the person's name, or empty) and `label` (the other app's name for the
//!   account, "Work") are the other app's values.
//! - `kind` is `imap`, `google` (Hyperbox signs in with Google), `microsoft` (with Microsoft) or
//!   `pop` (Hyperbox does not read POP: the account cannot be added).
//! - `sign_in` is how the other app signs in: `password`, `oauth` or `other`.
//! - `needs_check`: a server has no encryption or a missing value; the person checks the server
//!   settings before the sign-in.
//! - `added`: the address is already an account of Hyperbox, or an address of one (any case).
//! - `found`: what `AccountSetup.found` gives for a typed address, so `AddAccount.fill()` takes
//!   it unchanged: the same profile, help pages and calendar, with the other app's servers as
//!   `settings` and `verified` true for them. `from` is `profile` when Hyperbox knows the
//!   address's domain, else `app`. `null` for a POP account.
//!
//! The scan runs on a thread of its own, never on the GUI thread. In the demo the answer is
//! `[]`.
//!
//! Debug builds only: `HYPERBOX_IMPORT_HOME` is a fake home folder that the scan reads in place
//! of the person's (the fixtures of `hyperbox-migrate`), for tests and captures.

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
        type Migrate = super::MigrateRust;

        /// Looks for the accounts of other mail apps (their config files only). Answers with
        /// `scanned`; a new scan drops the answer of an older one.
        #[qinvokable]
        fn scan(self: Pin<&mut Migrate>);

        #[qsignal]
        fn scanned(self: Pin<&mut Migrate>, json: QString);
    }

    impl cxx_qt::Threading for Migrate {}
}

mod accounts;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_migrate::Roots;

use crate::service::service;

#[derive(Default)]
pub struct MigrateRust {
    /// Counts the scans: the answer of an older one is dropped.
    scans: u64,
}

impl qobject::Migrate {
    fn scan(mut self: Pin<&mut Self>) {
        let scan = self.scans + 1;
        self.as_mut().rust_mut().scans = scan;
        let qt = self.qt_thread();
        // The first use of the service waits for the store: never on the GUI thread.
        std::thread::spawn(move || {
            let s = service();
            let json = if s.is_demo() {
                serde_json::Value::Array(Vec::new())
            } else {
                let found = roots().map_or_else(Vec::new, |roots| hyperbox_migrate::scan(&roots));
                for app in &found {
                    for problem in &app.problems {
                        log::info!("{}: {problem:?}", app.app.name());
                    }
                }
                accounts::apps_json(&found, &s.accounts())
            };
            let _ = qt.queue(move |migrate| {
                if migrate.scans == scan {
                    migrate.scanned(QString::from(json.to_string().as_str()));
                }
            });
        });
    }
}

/// The roots a scan reads: this user's, or `HYPERBOX_IMPORT_HOME` in a debug build.
fn roots() -> Option<Roots> {
    let os = crate::platform::current().mail_apps_os()?;
    let fake = cfg!(debug_assertions)
        .then(|| std::env::var_os("HYPERBOX_IMPORT_HOME"))
        .flatten()
        .filter(|home| !home.is_empty());
    match fake {
        Some(home) => Some(Roots::under(Path::new(&home), os)),
        None => Roots::from_env(os),
    }
}
