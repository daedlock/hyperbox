//! The store and the queue file behind one mutex, used only from tokio's blocking threads.
//! `Store` is `Send` but not `Sync`: the mutex is the one way in, so no two threads use it at
//! once, and the async threads never wait on SQLite.

use std::sync::{Arc, Mutex, PoisonError};

use hyperbox_core::contract::store::Store;
use hyperbox_core::contract::{Error, Result};
use tokio::sync::RwLock;

use crate::queue::Queue;

pub struct State {
    pub store: Box<dyn Store>,
    pub queue: Queue,
}

#[derive(Clone)]
pub struct Db {
    state: Arc<Mutex<State>>,
    pub(crate) events: tokio::sync::broadcast::Sender<crate::Event>,
    /// Each call holds a read guard until its blocking work ends, also when the task that
    /// started it was stopped. A writer therefore waits for every call in flight. `false`
    /// after [`Db::close`].
    open: Arc<RwLock<bool>>,
}

impl Db {
    pub fn new(store: Box<dyn Store>, queue: Queue) -> Self {
        Self {
            events: tokio::sync::broadcast::channel(crate::EVENT_BUFFER).0,
            state: Arc::new(Mutex::new(State { store, queue })),
            open: Arc::new(RwLock::new(true)),
        }
    }

    /// Runs `f` on a blocking thread with the store and the queue.
    pub async fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut State) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        let open = Arc::clone(&self.open).read_owned().await;
        if !*open {
            return Err(Error::Invalid("The sync engine is shut down.".into()));
        }
        let state = Arc::clone(&self.state);
        let events = self.events.clone();
        tokio::task::spawn_blocking(move || {
            let _open = open;
            // A panic in an earlier call rolled its SQLite transaction back: the data is whole.
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            let State { store, queue } = &mut *state;
            if let Some(account) = queue.recover_edit(store.as_mut())? {
                let _ = events.send(crate::Event::ThreadsChanged { account });
            }
            f(&mut state)
        })
        .await
        .map_err(|e| Error::Storage(format!("a store task stopped: {e}")))?
    }

    /// Waits until every call in flight has ended.
    pub async fn settle(&self) {
        drop(self.open.write().await);
    }

    /// Waits until every call in flight has ended, then refuses new calls.
    pub async fn close(&self) {
        *self.open.write().await = false;
    }
}
