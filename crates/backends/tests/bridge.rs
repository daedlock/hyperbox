//! A Proton Bridge Account through the engine (contract v14d note): Bridge's IMAP
//! and SMTP on 127.0.0.1, each fake with its own self-signed certificate. The Account is built
//! by `Backends` from its record, as the app does: Mozilla's roots, and the pins from
//! `discovered`.

use std::sync::Arc;
use std::time::Duration;

use hyperbox_auth::{MemorySecrets, SecretKind, Secrets};
use hyperbox_backends::{Backends, CERTIFICATE, Pinned, record_certificate};
use hyperbox_conformance::imap::{FakeImap, PASSWORD, USER};
use hyperbox_conformance::servers::{Mode, message};
use hyperbox_conformance::smtp::FakeSmtp;
use hyperbox_conformance::tls::{Tls, localhost};
use hyperbox_core::contract::Blocked;
use hyperbox_core::contract::model::{
    Account, AccountId, Address, CredentialRef, Draft, Endpoint, MailBackend, MailSemantics,
    ProfileId, Security, ServiceConfig, Smtp, SubmitBackend,
};
use hyperbox_imap::Fingerprint;
use hyperbox_store::SqliteStore;
use hyperbox_sync::{AccountState, DEFAULT_POLL, Engine, OutboxState, Service};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(20);

struct Bridge {
    imap: FakeImap,
    smtp: FakeSmtp,
}

impl Bridge {
    /// Bridge's servers with `tls`'s certificate and one message in INBOX.
    async fn start(tls: &Tls) -> Self {
        Self::serve(tls, tls).await
    }

    /// IMAP shows `imap`'s certificate and SMTP shows `smtp`'s.
    async fn serve(imap_tls: &Tls, smtp_tls: &Tls) -> Self {
        let imap = FakeImap::start(Mode::StartTls, imap_tls, &[]).await;
        {
            let mut s = imap.lock();
            s.add_mailbox("INBOX", &[], 101);
            s.add_mailbox("Sent", &["\\Sent"], 102);
            let raw = message("1@example.com", "Hello from Proton");
            // Today: the first sync fetches only recent mail.
            let today = jiff::Timestamp::now().strftime("%d-%b-%Y %H:%M:%S +0000");
            s.append("INBOX", &raw, &today.to_string(), &[]);
        }
        let smtp = FakeSmtp::start(Mode::StartTls, smtp_tls).await;
        Self { imap, smtp }
    }

    fn imap_log(&self, word: &str) -> usize {
        self.imap
            .lock()
            .log
            .iter()
            .filter(|l| l.contains(word))
            .count()
    }

    fn signed_in(&self) -> bool {
        self.imap_log("AUTHENTICATE") + self.imap_log("LOGIN") > 0
            || self.smtp.lock().log.iter().any(|l| l.starts_with("AUTH"))
    }

    fn delivered(&self) -> usize {
        self.smtp.lock().delivered.len()
    }

    /// The record setup saves for a Proton address, with these servers' ports.
    fn account(&self, trusted: Option<&Tls>) -> Account {
        let endpoint = |port| Endpoint {
            host: "127.0.0.1".into(),
            port,
            security: Security::StartTls,
            user: USER.into(),
        };
        let mut account = Account {
            id: AccountId(0),
            address: USER.into(),
            name: "Proton".into(),
            tone: 1,
            profile: ProfileId::Generic,
            identities: Vec::new(),
            mail: ServiceConfig::new(
                MailBackend::Imap(endpoint(self.imap.address.port())),
                CredentialRef::Password,
            ),
            submit: ServiceConfig::new(
                SubmitBackend::Smtp(Smtp {
                    endpoint: endpoint(self.smtp.address.port()),
                    saves_sent: true,
                }),
                CredentialRef::Password,
            ),
            calendar: None,
            semantics: MailSemantics::folders(),
            settings: serde_json::json!({ "sync_days": 30 }),
        };
        if let Some(tls) = trusted {
            for pinned in [Pinned::Mail, Pinned::Submit] {
                record_certificate(&mut account, pinned, fingerprint(tls));
            }
        }
        account
    }
}

fn fingerprint(tls: &Tls) -> Fingerprint {
    Fingerprint::of(&tls.cert)
}

struct App {
    engine: Engine,
    backends: Backends,
    account: Account,
    _dir: TempDir,
}

/// The engine and the backends as the app starts them, with the Account added and running.
async fn app(account: Account) -> App {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(dir.path().join("mail.sqlite")).unwrap();
    let engine = Engine::open(
        Box::new(store),
        dir.path().join("queue.sqlite"),
        Duration::ZERO,
    )
    .await
    .unwrap();
    let id = engine.add_account(account.clone()).await.unwrap();
    let secrets = Arc::new(MemorySecrets::new());
    secrets
        .store(id, SecretKind::Password, PASSWORD)
        .await
        .unwrap();
    let backends = Backends::new(Some(secrets), None);
    let account = Account { id, ..account };
    let session = backends.build(&account).unwrap();
    engine.start(id, session, DEFAULT_POLL).unwrap();
    App {
        engine,
        backends,
        account,
        _dir: dir,
    }
}

impl App {
    async fn send(&self) {
        let draft = Draft {
            to: vec![Address {
                name: None,
                email: "omar@example.com".into(),
            }],
            subject: "Hi".into(),
            text: "Hi.".into(),
            ..Draft::default()
        };
        self.engine
            .send(self.account.id, draft, None, None)
            .await
            .unwrap();
    }

    async fn outbox(&self) -> Vec<OutboxState> {
        let outbox = self.engine.outbox().await.unwrap();
        outbox.into_iter().map(|item| item.state).collect()
    }

    fn blocked(&self) -> Vec<Service> {
        let mut blocked: Vec<_> = self
            .engine
            .blocked(self.account.id)
            .into_iter()
            .filter(|(_, (reason, _))| *reason == Blocked::TrustChanged)
            .map(|(service, _)| service)
            .collect();
        blocked.sort_by_key(|s| *s as u8);
        blocked
    }

    async fn saved(&self) -> Account {
        let accounts = self.engine.read(|s| s.accounts()).await.unwrap();
        accounts
            .into_iter()
            .find(|a| a.id == self.account.id)
            .unwrap()
    }

    /// What the app's "Trust the new certificate" does: save, trust, retry.
    async fn trust_new_certificates(&self) {
        let changed = self.backends.changed_certificates(self.account.id);
        let mut account = self.saved().await;
        for (pinned, fingerprint) in &changed {
            record_certificate(&mut account, *pinned, *fingerprint);
        }
        self.engine.update_account(account).await.unwrap();
        self.backends.trust_certificates(self.account.id, &changed);
        for service in [Service::Mail, Service::Submit] {
            self.engine.retry_service(self.account.id, service);
        }
    }
}

/// Polls `done` until it holds, for at most [`WAIT`].
async fn until(mut done: impl AsyncFnMut() -> bool) {
    let end = tokio::time::Instant::now() + WAIT;
    while !done().await {
        assert!(tokio::time::Instant::now() < end, "timed out");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_connect_pins_bridge_and_the_app_saves_it() {
    let tls = localhost();
    let bridge = Bridge::start(&tls).await;
    let app = app(bridge.account(None)).await;
    app.send().await;
    until(async || {
        app.engine.account_state(app.account.id) == Some(AccountState::Idle)
            && bridge.delivered() == 1
            && app.outbox().await.is_empty()
    })
    .await;
    assert_eq!(bridge.delivered(), 1);
    assert!(bridge.imap_log("FETCH") > 0, "the mail synced");

    let unsaved = app.backends.unsaved_certificates(app.account.id);
    let first = fingerprint(&tls);
    assert_eq!(unsaved, [(Pinned::Mail, first), (Pinned::Submit, first)]);
    app.backends.certificates_saved(app.account.id, &unsaved);
    assert!(app.backends.unsaved_certificates(app.account.id).is_empty());
    assert!(app.backends.changed_certificates(app.account.id).is_empty());
}

/// Bridge was installed again with a new certificate. Mail and sending block before any
/// sign-in, with no retry loop; "Do not trust" (a retry with no trust) keeps the block. After
/// "Trust the new certificate" the record keeps it, and mail syncs and the message goes once.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_bridge_certificate_blocks_until_the_person_trusts_it() {
    let (old, new) = (localhost(), localhost());
    let bridge = Bridge::start(&new).await;
    let app = app(bridge.account(Some(&old))).await;
    app.send().await;
    until(async || app.blocked() == [Service::Mail, Service::Submit]).await;
    assert_eq!(
        app.engine.account_state(app.account.id),
        Some(AccountState::Blocked {
            reason: Blocked::TrustChanged,
            help: None
        })
    );
    let tries = || (bridge.imap.lock().connections, bridge.smtp.lock().log.len());
    let before = tries();
    app.engine.wake(app.account.id);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(tries(), before, "a blocked service is not tried by itself");

    // "Do not trust": nothing is saved or trusted; a retry is refused again.
    app.engine.retry_service(app.account.id, Service::Mail);
    until(async || bridge.imap.lock().connections > before.0).await;
    until(async || app.blocked() == [Service::Mail, Service::Submit]).await;
    assert!(
        !bridge.signed_in(),
        "the password never goes to the new certificate"
    );
    assert_eq!(bridge.delivered(), 0);
    assert_eq!(app.outbox().await, [OutboxState::Queued]);
    assert_eq!(bridge.imap_log("FETCH"), 0, "nothing synced");
    let changed = app.backends.changed_certificates(app.account.id);
    assert_eq!(
        changed,
        [
            (Pinned::Mail, fingerprint(&new)),
            (Pinned::Submit, fingerprint(&new))
        ]
    );

    app.trust_new_certificates().await;
    until(async || {
        app.engine.account_state(app.account.id) == Some(AccountState::Idle)
            && bridge.delivered() == 1
            && app.outbox().await.is_empty()
    })
    .await;
    assert!(app.blocked().is_empty());
    assert_eq!(bridge.delivered(), 1);
    assert!(bridge.imap_log("FETCH") > 0, "the mail synced");
    let saved = app.saved().await;
    for discovered in [&saved.mail.discovered, &saved.submit.discovered] {
        assert_eq!(discovered[CERTIFICATE], fingerprint(&new).to_string());
    }
    assert!(app.backends.unsaved_certificates(app.account.id).is_empty());
}

/// IMAP is pinned and saved; SMTP connects first at the first send, maybe days later. Bridge
/// uses one certificate for both, so SMTP accepts only the one IMAP trusts: another process on
/// the SMTP port gets no password. One "Trust the new certificate" trusts it for both.
#[tokio::test(flavor = "multi_thread")]
async fn smtp_trusts_the_certificate_imap_saved() {
    let (saved, other) = (localhost(), localhost());
    let bridge = Bridge::serve(&saved, &other).await;
    let mut account = bridge.account(None);
    record_certificate(&mut account, Pinned::Mail, fingerprint(&saved));
    let app = app(account).await;
    until(async || bridge.imap_log("FETCH") > 0).await;
    app.send().await;
    until(async || app.blocked() == [Service::Submit]).await;
    assert!(
        !bridge.smtp.lock().log.iter().any(|l| l.starts_with("AUTH")),
        "no password goes to another certificate"
    );
    assert_eq!(bridge.delivered(), 0);
    assert_eq!(app.outbox().await, [OutboxState::Queued]);
    assert!(app.backends.unsaved_certificates(app.account.id).is_empty());

    let changed = app.backends.changed_certificates(app.account.id);
    let new = fingerprint(&other);
    assert_eq!(changed, [(Pinned::Mail, new), (Pinned::Submit, new)]);
    app.trust_new_certificates().await;
    until(async || bridge.delivered() == 1 && app.outbox().await.is_empty()).await;
    let saved = app.saved().await;
    for discovered in [&saved.mail.discovered, &saved.submit.discovered] {
        assert_eq!(discovered[CERTIFICATE], new.to_string());
    }
    assert!(app.backends.changed_certificates(app.account.id).is_empty());
}

/// A record whose servers are not on this computer keeps the CA check, even with a
/// fingerprint in `discovered`: the build makes no pin for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_server_with_a_saved_fingerprint_keeps_the_ca_check() {
    let tls = localhost();
    let bridge = Bridge::start(&tls).await;
    let mut account = bridge.account(Some(&tls));
    for endpoint in [
        match &mut account.mail.backend {
            MailBackend::Imap(e) => e,
            _ => unreachable!(),
        },
        match &mut account.submit.backend {
            SubmitBackend::Smtp(s) => &mut s.endpoint,
            _ => unreachable!(),
        },
    ] {
        endpoint.host = "localhost".into();
    }
    let app = app(account).await;
    until(async || {
        matches!(
            app.engine.account_state(app.account.id),
            Some(AccountState::Offline(_))
        )
    })
    .await;
    assert!(!bridge.signed_in());
    assert!(app.blocked().is_empty());
    assert!(app.backends.changed_certificates(app.account.id).is_empty());
    assert!(app.backends.unsaved_certificates(app.account.id).is_empty());
}
