//! `TextEditor` (QML singleton): a message's text in the person's own editor (Settings ›
//! Advanced › Text editor). The composer gives the text and gets each save back; the person
//! still sends the message from the composer. Every check and every editor runs off the GUI
//! thread: a check searches `PATH`, and a session waits for the editor to close.

mod command;
mod session;

pub use command::TerminalKind;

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
        type TextEditor = super::TextEditorRust;

        /// Checks `command` (empty: `$VISUAL`, then `$EDITOR`). Returns the request's number
        /// for `checked`.
        #[qinvokable]
        fn check(self: Pin<&mut TextEditor>, command: &QString) -> i32;
        /// The answer to check `request`: JSON `{ ok, name, terminal, fromEnv }`, or `{ ok:
        /// false, problem: empty | unreadable | notFound | noWait | noTerminal, program?, fix? }`.
        #[qsignal]
        fn checked(self: Pin<&mut TextEditor>, request: i32, json: QString);

        /// Opens `text` for `draft` in the editor of `command`. Each save comes back as `saved`,
        /// then one `ended`.
        #[qinvokable]
        fn open(self: Pin<&mut TextEditor>, draft: &QString, command: &QString, text: &QString);
        /// Stops following `draft`'s editor ("Edit here instead"): no more signals for it.
        #[qinvokable]
        fn stop(self: Pin<&mut TextEditor>, draft: &QString);
        #[qsignal]
        fn saved(self: Pin<&mut TextEditor>, draft: QString, text: QString);
        /// The editor gave the file to a window that was open already, so Hyperbox cannot see it
        /// close: saves still come until `stop`.
        #[qsignal]
        #[cxx_name = "handedOff"]
        fn handed_off(self: Pin<&mut TextEditor>, draft: QString);
        /// `outcome`: done (closed with status 0), failed (another status: `detail` is it),
        /// notStarted (`detail`: the check's JSON, or why it did not start), tooLarge.
        #[qsignal]
        fn ended(self: Pin<&mut TextEditor>, draft: QString, outcome: QString, detail: QString);
    }

    impl cxx_qt::Threading for TextEditor {}
}

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::mpsc;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use command::Env;
use session::{Event, Stop};

#[derive(Default)]
pub struct TextEditorRust {
    next_request: i32,
    /// The open editors, by draft.
    sessions: HashMap<String, Stop>,
    checks: Option<mpsc::Sender<(i32, String)>>,
}

fn env() -> Env {
    Env::current(crate::platform::current().editor_terminal())
}

impl qobject::TextEditor {
    fn check(mut self: Pin<&mut Self>, command: &QString) -> i32 {
        let request = {
            let mut rust = self.as_mut().rust_mut();
            rust.next_request = rust.next_request.wrapping_add(1);
            rust.next_request
        };
        if self.checks.is_none() {
            let (tx, rx) = mpsc::channel::<(i32, String)>();
            let qt = self.qt_thread();
            std::thread::Builder::new()
                .name("text-editor-check".into())
                .spawn(move || {
                    for (request, command) in rx {
                        let json = serde_json::to_string(&command::check(&command, &env()))
                            .unwrap_or_default();
                        let _ = qt.queue(move |editor| {
                            editor.checked(request, QString::from(json.as_str()))
                        });
                    }
                })
                .expect("the text editor check thread starts");
            self.as_mut().rust_mut().checks = Some(tx);
        }
        if let Some(checks) = &self.checks {
            let _ = checks.send((request, command.to_string()));
        }
        request
    }

    fn open(mut self: Pin<&mut Self>, draft: &QString, command: &QString, text: &QString) {
        let draft = draft.to_string();
        if let Some(old) = self.as_mut().rust_mut().sessions.remove(&draft) {
            old.stop();
        }
        let stop = Stop::default();
        self.as_mut()
            .rust_mut()
            .sessions
            .insert(draft.clone(), stop.clone());
        let qt = self.qt_thread();
        let command = command.to_string();
        let text = text.to_string();
        std::thread::Builder::new()
            .name("text-editor".into())
            .spawn(move || {
                // A stopped session says nothing more: its draft may have a new one by now.
                let tell = |outcome: &'static str, detail: String| {
                    if stop.is_stopped() {
                        return;
                    }
                    let draft = draft.clone();
                    let _ = qt.queue(move |mut editor| {
                        editor.as_mut().rust_mut().sessions.remove(&draft);
                        editor.ended(
                            QString::from(draft.as_str()),
                            QString::from(outcome),
                            QString::from(detail.as_str()),
                        )
                    });
                };
                let editor = match command::resolve(&command, &env()) {
                    Ok(editor) => editor,
                    Err(problem) => {
                        return tell(
                            "notStarted",
                            serde_json::to_string(&problem).unwrap_or_default(),
                        );
                    }
                };
                let dir = match session::folder(&hyperbox_core::profile::home()) {
                    Ok(dir) => dir,
                    Err(e) => return tell("notStarted", e.to_string()),
                };
                session::clean(&dir);
                session::run(&editor, &dir, &text, &stop, |event| {
                    if stop.is_stopped() {
                        return;
                    }
                    match event {
                        Event::Saved(text) => {
                            let draft = draft.clone();
                            let _ = qt.queue(move |editor| {
                                editor.saved(
                                    QString::from(draft.as_str()),
                                    QString::from(text.as_str()),
                                )
                            });
                        }
                        Event::HandedOff => {
                            let draft = draft.clone();
                            let _ = qt.queue(move |editor| {
                                editor.handed_off(QString::from(draft.as_str()))
                            });
                        }
                        Event::Done => tell("done", String::new()),
                        Event::Failed(code) => tell("failed", code.to_string()),
                        Event::NotStarted(why) => {
                            log::warn!("the text editor did not start: {why}");
                            tell("notStarted", why)
                        }
                        Event::TooLarge => tell("tooLarge", String::new()),
                    }
                });
            })
            .expect("the text editor thread starts");
    }

    fn stop(mut self: Pin<&mut Self>, draft: &QString) {
        if let Some(stop) = self.as_mut().rust_mut().sessions.remove(&draft.to_string()) {
            stop.stop();
        }
    }
}

impl Drop for TextEditorRust {
    fn drop(&mut self) {
        // The workers end and delete their files; the editors stay open on their own.
        for stop in self.sessions.values() {
            stop.stop();
        }
    }
}
