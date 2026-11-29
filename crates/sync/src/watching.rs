//! Keep the Inbox and the visible folder current while the account worker syncs other mail
//! (contract v14c `MailSource::watch`). A change in the open folder refreshes its page; a
//! change in another watched folder (the Inbox) starts a sync round.
use crate::account::Worker;
use crate::clock::Backoff;
use crate::{AccountState, Event};
use hyperbox_core::contract::model::FolderRole;
use hyperbox_core::contract::source::PushKind;
use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

/// A watch that ran this long before it failed was healthy: its retry starts a new back-off.
const HEALTHY: Duration = Duration::from_secs(60);

/// What to watch: the Folders, and the open one among them.
#[derive(Default, PartialEq)]
struct Watched {
    folders: Vec<String>,
    open: Option<String>,
}

impl Worker {
    /// Watches the Folders that [`Worker::watched`] names, and starts again when they change:
    /// another open folder, the account online or offline, the server's push, the Inbox found.
    pub(crate) async fn watch_folders(&self) {
        let mut opened = self.signals.ready_folder.subscribe();
        let mut pushes = self.capabilities.subscribe();
        let mut events = self.events.subscribe();
        let mut inbox = None;
        loop {
            if inbox.is_none() {
                inbox = self.inbox().await;
            }
            let current = self.watched(inbox.as_deref());
            let watching = async {
                if !current.folders.is_empty() {
                    self.watch_updates(&current).await;
                }
                // A provider without push keeps polling until what to watch changes.
                std::future::pending::<()>().await;
            };
            tokio::pin!(watching);
            loop {
                tokio::select! {
                    () = &mut watching => return,
                    changed = opened.changed() => match changed {
                        Ok(()) => drop(opened.borrow_and_update()),
                        Err(_) => return,
                    },
                    changed = pushes.changed() => match changed {
                        Ok(()) => drop(pushes.borrow_and_update()),
                        Err(_) => return,
                    },
                    event = events.recv() => match event {
                        Ok(Event::Account { account, .. } | Event::ThreadsChanged { account })
                            if account == self.account => {}
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return,
                        _ => continue,
                    },
                }
                if inbox.is_none() {
                    inbox = self.inbox().await;
                }
                if self.watched(inbox.as_deref()) != current {
                    break;
                }
            }
        }
    }

    /// The Inbox always, plus the open folder when the server can watch several at once.
    /// Nothing while the account is offline or before the first `connect`.
    fn watched(&self, inbox: Option<&str>) -> Watched {
        let online = matches!(
            self.state(),
            Some(AccountState::Syncing | AccountState::Idle)
        );
        let push = self.capabilities.borrow().as_ref().map(|c| c.push);
        let open = self
            .signals
            .ready_folder
            .borrow()
            .as_ref()
            .map(|(folder, _)| folder.clone());
        let Some(PushKind::Idle { many }) = push.filter(|_| online) else {
            return Watched::default();
        };
        // Until the Inbox is in the store, the open folder alone.
        let mut folders: Vec<String> = inbox.map(str::to_owned).into_iter().collect();
        if let Some(open) = &open
            && (many || folders.is_empty())
            && !folders.contains(open)
        {
            folders.push(open.clone());
        }
        let open = open.filter(|open| folders.contains(open));
        Watched { folders, open }
    }

    /// The remote id of the Inbox, once the Folders are in the store.
    async fn inbox(&self) -> Option<String> {
        let account = self.account;
        self.db
            .call(move |s| {
                Ok(s.store
                    .folders(account)?
                    .into_iter()
                    .find(|f| f.role == Some(FolderRole::Inbox))
                    .map(|f| f.remote_id))
            })
            .await
            .ok()
            .flatten()
    }

    async fn watch_updates(&self, watched: &Watched) {
        let updated = Notify::new();
        let pending = Mutex::new(HashSet::new());
        let changed = |folder: &str| {
            pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(folder.to_owned());
            updated.notify_one();
        };
        let mut backoff = Backoff::default();
        loop {
            let started = Instant::now();
            let watch = self.source.watch(&watched.folders, &changed);
            tokio::pin!(watch);
            loop {
                tokio::select! {
                    result = &mut watch => match result {
                        Ok(()) => return, // This provider uses normal account polling.
                        Err(e) if e.is_transient() => break,
                        Err(_) => return,
                    },
                    () = updated.notified() => {
                        // EXISTS, EXPUNGE and FETCH can describe a single server operation.
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        let folders =
                            std::mem::take(&mut *pending.lock().unwrap_or_else(PoisonError::into_inner));
                        let open = watched.open.as_deref();
                        if let Some(open) = open.filter(|open| folders.contains(*open)) {
                            let _ = self.foreground_page(open, None).await;
                        }
                        if folders.iter().any(|folder| Some(folder.as_str()) != open) {
                            // Not a person's refresh: the source keeps its status pre-check.
                            self.signals.wake.notify_one();
                        }
                    }
                }
            }
            if started.elapsed() >= HEALTHY {
                backoff.reset();
            }
            tokio::time::sleep(backoff.next(None)).await;
        }
    }
}
