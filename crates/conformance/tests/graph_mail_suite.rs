//! The shared mail cases (`mail_suite!`) on `GraphMail` and the fake Graph mail service, with
//! `GraphMail` (Graph's `sendMail`) as the submission too, as `SubmitBackend::Graph` runs it.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{FakeGraphMail, INBOX, TOKEN};
use hyperbox_conformance::suite::{self, MailFixture};
use hyperbox_core::contract::model::{
    Account, CredentialRef, GrantId, MailBackend, MailSemantics, ProfileId, ServiceConfig,
    SubmitBackend,
};
use hyperbox_core::contract::source::{MailSource, MailSubmission, TokenSource};
use hyperbox_core::contract::{BoxFuture, Result};
use hyperbox_graph::{GraphMail, MailboxLimit};
use tokio::sync::Notify;

/// The submission's token: the first request waits here for ever (a send cut before Graph
/// has it).
#[derive(Default)]
struct Gate {
    entered: Notify,
    used: AtomicBool,
}

impl TokenSource for Gate {
    fn access_token(&self) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move {
            if !self.used.swap(true, Ordering::SeqCst) {
                self.entered.notify_one();
                std::future::pending::<()>().await;
            }
            Ok(TOKEN.into())
        })
    }
    fn invalidate(&self, _: &str) {}
}

struct Fixture {
    fake: FakeGraphMail,
    gate: Arc<Gate>,
    source: Arc<GraphMail>,
    submission: Arc<GraphMail>,
}

async fn build() -> Fixture {
    let fake = FakeGraphMail::start().await;
    // Only an Inbox, as the IMAP fixture: the folders take turns, one page each, and the
    // suite counts pages of one folder.
    fake.state().folders.retain(|f| f.id == INBOX);
    let gate = Arc::new(Gate::default());
    let source = Arc::new(source(&fake, TOKEN));
    let submission =
        Arc::new(GraphMail::routed(gate.clone(), &fake.uri(), &MailboxLimit::new()).unwrap());
    Fixture {
        fake,
        gate,
        source,
        submission,
    }
}

fn source(fake: &FakeGraphMail, token: &str) -> GraphMail {
    GraphMail::routed(FakeToken::new(token), &fake.uri(), &MailboxLimit::new()).unwrap()
}

impl MailFixture for Fixture {
    fn cut_next_fetch(&self) -> Box<dyn Fn() + Send + Sync> {
        let state = self.fake.state_handle();
        Box::new(move || {
            state
                .lock()
                .unwrap()
                .faults
                .push_back(service_unavailable())
        })
    }
    async fn seed(&self) {
        for i in 1..=4 {
            let id = format!("m{i}");
            let received = format!("2026-11-20T0{i}:00:00Z");
            self.fake.deliver(INBOX, &id, &id, &received);
        }
    }
    async fn expire_and_remove_two(&self) {
        self.fake.expire_links();
        self.fake.delete("m1");
        self.fake.delete("m2");
    }
    fn ids(&self) -> Vec<String> {
        (1..=4).map(|i| format!("m{i}")).collect()
    }
    /// `m1` has a job not done yet: the sweep keeps it.
    fn ids_after_sweep(&self) -> Vec<String> {
        ["m1", "m3", "m4"].map(String::from).to_vec()
    }
    fn refused_source(&self) -> Arc<dyn MailSource> {
        Arc::new(source(&self.fake, "refused"))
    }
    fn account(&self) -> Account {
        let oauth = CredentialRef::OAuth {
            grant: GrantId::Mail,
        };
        Account {
            profile: ProfileId::Microsoft,
            mail: ServiceConfig::new(MailBackend::Graph, oauth.clone()),
            submit: ServiceConfig::new(SubmitBackend::Graph, oauth),
            semantics: MailSemantics::folders(),
            ..hyperbox_conformance::engine::imap_account()
        }
    }
    fn source(&self) -> Arc<dyn MailSource> {
        self.source.clone()
    }
    fn submission(&self) -> Arc<dyn MailSubmission> {
        self.submission.clone()
    }
    async fn at_gate(&self) {
        self.gate.entered.notified().await;
    }
    async fn read_started(&self) -> bool {
        self.fake
            .state()
            .seen
            .iter()
            .any(|s| s.path.starts_with("/v1.0/me/mailFolders"))
    }
    async fn attempts(&self) -> usize {
        self.fake
            .state()
            .seen
            .iter()
            .filter(|s| s.path == "/v1.0/me/sendMail")
            .count()
    }
}

fn service_unavailable() -> hyperbox_conformance::graph_mail::Fault {
    hyperbox_conformance::graph_mail::Fault {
        status: 503,
        retry_after: None,
        code: Some("ServiceUnavailable"),
    }
}

suite::mail!(build);
