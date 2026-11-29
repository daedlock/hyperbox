//! The editor writes, clears and restores in input order, without blocking the UI.
use super::{qobject::CalendarWeekModel, service};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;
use tokio::sync::mpsc;

pub(super) enum Command {
    Read,
    Save(String, String),
}

impl CalendarWeekModel {
    fn queue_draft(mut self: Pin<&mut Self>, command: Command) {
        if self.draft_queue.is_none() {
            let (send, mut receive) = mpsc::unbounded_channel();
            let qt = self.qt_thread();
            service().spawn(async move {
                while let Some(command) = receive.recv().await {
                    match command {
                        Command::Read => {
                            let json = service().calendar_read(|s| s.workspace_draft()).await;
                            let _ = qt.queue(move |q| {
                                let ok = json.is_ok();
                                q.workspace_draft_read(
                                    QString::from(json.ok().flatten().as_deref().unwrap_or("")),
                                    ok,
                                )
                            });
                        }
                        Command::Save(key, json) => {
                            let clearing = json.is_empty();
                            let id = key.strip_prefix("c:").and_then(|s| s.parse::<i64>().ok());
                            let ok = match id {
                                Some(id) => service()
                                    .calendar_write(move |s| s.save_workspace_draft(id, &json))
                                    .await
                                    .is_ok(),
                                None => false,
                            };
                            let _ = qt.queue(move |q| q.workspace_draft_saved(ok, clearing));
                        }
                    }
                }
            });
            self.as_mut().rust_mut().draft_queue = Some(send);
        }
        if let Some(queue) = &self.draft_queue {
            let _ = queue.send(command);
        }
    }

    pub(super) fn read_workspace_draft(self: Pin<&mut Self>) {
        self.queue_draft(Command::Read);
    }

    pub(super) fn save_workspace_draft(self: Pin<&mut Self>, calendar: QString, json: QString) {
        self.queue_draft(Command::Save(calendar.to_string(), json.to_string()));
    }
}
