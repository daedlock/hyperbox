//! `Startup`: a QML singleton that opens the mail store off the GUI thread (docs/adr/0008).
//! `Main.qml` makes the objects that use the mail service only when `ready` is true. When the
//! store does not open, `problem` says why, and the person can try again. The demo opens the
//! same way: its sync of the demo Accounts into memory took seconds on a loaded machine, and on
//! the GUI thread it held the first frame back and tripped the hang watch.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // The mail store is open: the mail service can be used.
        #[qproperty(bool, ready, READ, NOTIFY)]
        // Empty while the store opens. Why it did not open: "corrupt", "tooNew",
        // "migrationFailed", "locked" or "other".
        #[qproperty(QString, problem, READ, NOTIFY)]
        // The database with the problem, or the data folder when no one file has it.
        #[qproperty(QString, file, READ, NOTIFY)]
        // The data folder, for "Open the data folder".
        #[qproperty(QUrl, folder, READ, NOTIFY)]
        // The error, for "Copy details".
        #[qproperty(QString, detail, READ, NOTIFY)]
        type Startup = super::StartupRust;

        /// Opens the store again after a failure.
        #[qinvokable]
        fn retry(self: Pin<&mut Startup>);
    }

    impl cxx_qt::Initialize for Startup {}
    impl cxx_qt::Threading for Startup {}
}

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};

use crate::service::{self, OpenFailure};

#[derive(Default)]
pub struct StartupRust {
    ready: bool,
    problem: QString,
    file: QString,
    folder: QUrl,
    detail: QString,
}

impl cxx_qt::Initialize for qobject::Startup {
    fn initialize(mut self: Pin<&mut Self>) {
        if service::started().is_some() {
            self.as_mut().rust_mut().ready = true;
        } else {
            self.open();
        }
    }
}

impl qobject::Startup {
    fn open(self: Pin<&mut Self>) {
        let qt_thread = self.qt_thread();
        service::start_in_background(move |result| {
            let _ = qt_thread.queue(move |startup| startup.finish(result));
        });
    }

    fn retry(mut self: Pin<&mut Self>) {
        // Only after a failure; a start that runs finishes by itself.
        if self.ready || self.problem.is_empty() {
            return;
        }
        self.as_mut().rust_mut().problem = QString::default();
        self.as_mut().problem_changed();
        self.open();
    }

    fn finish(mut self: Pin<&mut Self>, result: Result<(), OpenFailure>) {
        let failure = match result {
            Ok(()) => {
                self.as_mut().rust_mut().ready = true;
                return self.ready_changed();
            }
            Err(failure) => failure,
        };
        let path = |p: &std::path::Path| QString::from(p.to_string_lossy().as_ref());
        {
            let mut rust = self.as_mut().rust_mut();
            rust.file = path(&failure.file);
            rust.folder = QUrl::from_local_file(&path(&failure.folder));
            rust.detail = QString::from(failure.detail.as_str());
            rust.problem = QString::from(failure.problem.key());
        }
        self.as_mut().file_changed();
        self.as_mut().folder_changed();
        self.as_mut().detail_changed();
        // Last: QML reads the rest when it changes.
        self.problem_changed();
    }
}
