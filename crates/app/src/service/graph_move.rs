//! The one move of each existing Microsoft Account on IMAP to Microsoft Graph (HB-263,
//! docs/adr/0016): the engine lists the Graph mail while IMAP syncs
//! (`Engine::list_for_move`), then switches in one step (`Engine::switch_to_graph`), and the
//! Account's loop starts again on Graph.
//!
//! - Offline or a server fault: the list tries again after a back-off, from its last page.
//! - IMAP work that must go first (queued actions, a send, draft copies): the switch tries
//!   again later; IMAP sends that work in the meantime.
//! - Refused for good (no consent for Graph mail on a grant from before HB-258, a mailbox off
//!   Exchange Online): the Account stays on IMAP and syncs as before; the reason goes to the
//!   log, and the move tries again after the next "Sign in again" (which asks for
//!   `Mail.ReadWrite`) or the next start. No screen shows it yet (no artboard).

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use hyperbox_core::contract::model::{Account, AccountId};
use hyperbox_core::contract::source::{MailSource, RemoteFolder};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_graph::GraphMail;
use hyperbox_sync::{DEFAULT_POLL, KeyListing, KeyPage, MessageKey, Switched};

use super::Service;

/// The first wait after a failed page or a switch that must wait; it doubles up to `LONGEST`.
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(60 * 60);

/// The Graph side of the move: `GraphMail`'s folders and its narrow message list.
pub(super) struct GraphKeys(pub(super) GraphMail);

impl KeyListing for GraphKeys {
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        self.0.folders()
    }

    fn keys<'a>(&'a self, from: Option<&'a str>) -> BoxFuture<'a, Result<KeyPage>> {
        Box::pin(async move {
            let page = self.0.message_keys(from).await?;
            Ok(KeyPage {
                keys: page
                    .keys
                    .into_iter()
                    .map(|k| MessageKey {
                        remote_id: k.remote_id,
                        message_id: k.message_id,
                        folder: k.folder,
                    })
                    .collect(),
                next: page.next,
            })
        })
    }
}

/// The Accounts whose move runs: one move per Account.
static MOVING: Mutex<BTreeSet<AccountId>> = Mutex::new(BTreeSet::new());

/// A new sign-in of a Microsoft Account still on IMAP asks for `Mail.ReadWrite` (HB-258): the
/// consent its move waited for. The move starts again, unless one runs.
pub(super) fn after_sign_in(account: &Account) {
    if hyperbox_backends::moves_to_graph(account) && super::moves_run() {
        super::service().start_move(account.id);
    }
}

impl Service {
    /// Starts the move of every saved Microsoft Account still on IMAP.
    pub(super) fn start_moves(&'static self) {
        for account in self.accounts() {
            if hyperbox_backends::moves_to_graph(&account) {
                self.start_move(account.id);
            }
        }
    }

    fn start_move(&'static self, id: AccountId) {
        let moving = || MOVING.lock().unwrap_or_else(PoisonError::into_inner);
        if !moving().insert(id) {
            return;
        }
        self.spawn(async move {
            match self.move_to_graph(id).await {
                Ok(()) => eprintln!("hyperbox: account {} is on Microsoft Graph", id.0),
                Err(e) => eprintln!("hyperbox: account {} stays on IMAP for now: {e}", id.0),
            }
            moving().remove(&id);
        });
    }

    async fn move_to_graph(&self, id: AccountId) -> Result<()> {
        let mut wait = FIRST_WAIT;
        loop {
            let Some(account) = self.account(id) else {
                return Ok(());
            };
            let listing = GraphKeys(self.backends.graph_move(&account)?);
            match self.engine.list_for_move(id, &listing).await {
                Ok(()) => break,
                Err(e) if e.is_transient() => {
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(LONGEST);
                }
                Err(e) => return Err(e),
            }
        }
        let mut wait = FIRST_WAIT;
        loop {
            let _changing = self.account_changes.lock().await;
            if !self.has_account(id) {
                return Ok(());
            }
            match self.engine.switch_to_graph(id).await? {
                Switched::Done => break,
                Switched::Waits(what) => {
                    drop(_changing);
                    eprintln!(
                        "hyperbox: account {}: the move to Graph waits for {what}",
                        id.0
                    );
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(LONGEST);
                }
            }
        }
        let _changing = self.account_changes.lock().await;
        let account = self
            .engine
            .read(move |s| s.accounts())
            .await?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| Error::NotFound(format!("account {}", id.0)))?;
        self.accounts.send_modify(|map| {
            map.insert(id, account.clone());
        });
        let session = self.backends.build(&account)?;
        self.engine.start(id, session, DEFAULT_POLL)
    }
}

#[cfg(test)]
mod tests {
    use hyperbox_conformance::gmail::FakeToken;
    use hyperbox_conformance::graph_mail::{FakeGraphMail, INBOX, TOKEN};
    use hyperbox_graph::MailboxLimit;

    use super::*;

    /// The adapter gives the engine Graph's folders and its keys, Message-ID without brackets.
    #[tokio::test]
    async fn graph_keys_list_folders_and_messages() {
        let fake = FakeGraphMail::start().await;
        fake.deliver(INBOX, "g1", "Gate", "2026-11-09T09:00:00Z");
        let mail =
            GraphMail::routed(FakeToken::new(TOKEN), &fake.uri(), &MailboxLimit::new()).unwrap();
        let keys = GraphKeys(mail);
        assert!(
            keys.folders()
                .await
                .unwrap()
                .iter()
                .any(|f| f.remote_id == INBOX)
        );
        let page = keys.keys(None).await.unwrap();
        assert!(page.keys.contains(&MessageKey {
            remote_id: "g1".into(),
            message_id: Some("g1@example.com".into()),
            folder: INBOX.into(),
        }));
    }
}
