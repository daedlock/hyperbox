//! The undo of the person's deletes, by Thread. The Undo toast shows before the store has the
//! delete, so an Undo that comes first waits for it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::ThreadId;
use hyperbox_sync::Engine;
use tokio::sync::oneshot;

use crate::commands::{self, Undo};

#[derive(Default)]
pub struct Trashed(Mutex<HashMap<ThreadId, oneshot::Receiver<Vec<Undo>>>>);

impl Trashed {
    /// Call it as the person deletes, before the work starts: from here [`Trashed::undo`] finds
    /// the delete. The steps go in the sender; a delete that fails drops it.
    pub fn start(&self, thread: ThreadId) -> oneshot::Sender<Vec<Undo>> {
        let (done, steps) = oneshot::channel();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(thread, steps);
        done
    }

    /// Puts the Thread's last delete back, once. Nothing when there is none or it failed (its
    /// own notice said so).
    pub async fn undo(&self, engine: &Engine, thread: ThreadId) -> Result<()> {
        let steps = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&thread);
        let Some(steps) = steps else { return Ok(()) };
        match steps.await {
            Ok(steps) => commands::undo(engine, steps).await,
            Err(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use hyperbox_auth::MemorySecrets;
    use hyperbox_core::contract::Error;

    use super::super::tests::real_service;
    use super::*;

    #[test]
    fn an_undo_before_the_delete_is_stored_waits_for_it_and_runs_once() {
        let dir = tempfile::tempdir().unwrap();
        let service = real_service(dir.path(), Arc::new(MemorySecrets::new()));
        service.runtime.block_on(async {
            let (trashed, thread) = (&service.trashed, ThreadId(1));
            let done = trashed.start(thread);
            let mut undo = std::pin::pin!(trashed.undo(&service.engine, thread));
            let early = tokio::time::timeout(Duration::from_millis(20), &mut undo).await;
            assert!(early.is_err(), "it waits for the delete");
            // The store has no such Message, so the error shows that the steps ran.
            let gone = vec![Undo::Restore {
                messages: vec![(1, vec![1])],
            }];
            done.send(gone).unwrap();
            assert!(matches!(undo.await, Err(Error::NotFound(_))));
            assert_eq!(trashed.undo(&service.engine, thread).await, Ok(()));

            drop(trashed.start(thread));
            assert_eq!(
                trashed.undo(&service.engine, thread).await,
                Ok(()),
                "a delete that failed has nothing to undo"
            );
            service.engine.shutdown().await;
        });
    }
}
