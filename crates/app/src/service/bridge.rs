//! The pinned certificate of an Account on Proton Bridge (contract v14d note, plan P-24). The
//! first connect trusts Bridge's certificate, and this saves its fingerprint in the record.
//! After Bridge is installed again, "Trust the new certificate" saves the new one and tries the
//! blocked services once. "Do not trust" calls nothing: the block stays, and the mail view's
//! banner goes until the next start (owner, 2026-11-19).
//!
//! The account page shows the dates of both certificates (artboard FixBridgeCert): the one
//! trusted is kept in `discovered` as `certificate_valid_from`, and Bridge's new one is read
//! with no sign-in.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use hyperbox_backends::{CERTIFICATE, Pinned, record_certificate};
use hyperbox_core::contract::model::{Account, AccountId};
use hyperbox_core::contract::{Blocked, Error, Result};
use hyperbox_imap::setup::bridge_certificate;
use hyperbox_imap::{Fingerprint, ImapSettings, is_loopback};
use hyperbox_sync::Event;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use super::Service;

/// The key in a service's `discovered` for the trusted certificate's "not before" date
/// (`YYYY-MM-DD`).
pub const VALID_FROM: &str = "certificate_valid_from";

/// The certificate the person trusted in setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trusted {
    pub fingerprint: Fingerprint,
    pub valid_from: Option<String>,
}

/// Writes the trusted certificate in both services' `discovered`, and keeps their other facts.
pub fn record_trusted(account: &mut Account, trusted: &Trusted) {
    for pinned in [Pinned::Mail, Pinned::Submit] {
        record_certificate(account, pinned, trusted.fingerprint);
        let discovered = match pinned {
            Pinned::Mail => &mut account.mail.discovered,
            Pinned::Submit => &mut account.submit.discovered,
        };
        set_valid_from(discovered, trusted.valid_from.clone());
    }
}

/// The Accounts whose new certificate the person did not trust, until the next start.
static DECLINED: Mutex<Option<HashSet<AccountId>>> = Mutex::new(None);

fn declined() -> std::sync::MutexGuard<'static, Option<HashSet<AccountId>>> {
    DECLINED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn forget_declined(id: AccountId) {
    if let Some(set) = declined().as_mut() {
        set.remove(&id);
    }
}

/// The desktop entries of Proton Mail Bridge: its packages, then its Flatpak.
const LAUNCHERS: [&str; 3] = [
    "proton-bridge.desktop",
    "protonmail-bridge.desktop",
    "ch.protonmail.protonmail-bridge.desktop",
];

impl Service {
    /// Saves each certificate that an Account trusted on its first connect, when the Account
    /// reports a state or a Message: its servers answered by then.
    pub(super) fn save_first_certificates(&'static self) {
        let mut events = self.engine.events();
        self.spawn(async move {
            loop {
                let ids = match events.recv().await {
                    Ok(Event::Account { account, .. } | Event::Outbox { account, .. }) => {
                        vec![account]
                    }
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => self.accounts().iter().map(|a| a.id).collect(),
                    Err(RecvError::Closed) => return,
                };
                for id in ids {
                    if let Err(e) = self.save_first_certificate(id).await {
                        eprintln!(
                            "hyperbox: the Bridge certificate is trusted until a restart: {e}"
                        );
                    }
                }
            }
        });
    }

    async fn save_first_certificate(&self, id: AccountId) -> Result<()> {
        if self.backends.unsaved_certificates(id).is_empty() {
            return Ok(());
        }
        let _changing = self.account_changes.lock().await;
        let unsaved = self.backends.unsaved_certificates(id);
        let Some(mut account) = self.account(id) else {
            return Ok(());
        };
        for (pinned, fingerprint) in &unsaved {
            record_certificate(&mut account, *pinned, *fingerprint);
        }
        self.save_accounts(vec![account]).await?;
        self.backends.certificates_saved(id, &unsaved);
        Ok(())
    }

    /// "Trust the new certificate": saves `shown`, the certificate the card shows, and tries the
    /// services it blocked once. It trusts only a certificate that a connect refused and whose
    /// key the server proved. When the refused certificate is another one (a process took a
    /// Bridge port after the card read it), nothing is trusted and the answer is
    /// `Blocked::TrustChanged`: the card reads the certificate again. A refused save trusts
    /// nothing.
    pub async fn trust_new_certificate(&self, id: AccountId, shown: Fingerprint) -> Result<()> {
        // The demo has no pins: its staged Account syncs again when tried.
        if self.is_demo() {
            forget_declined(id);
            self.retry_trust_changed(id);
            return Ok(());
        }
        let _changing = self.account_changes.lock().await;
        let changed = self.backends.changed_certificates(id);
        if changed.is_empty() {
            return Err(Error::Invalid(
                "There is no new certificate to trust.".into(),
            ));
        }
        if changed.iter().any(|(_, fingerprint)| *fingerprint != shown) {
            return Err(Error::Blocked {
                reason: Blocked::TrustChanged,
                help: None,
            });
        }
        forget_declined(id);
        let mut account = self
            .account(id)
            .ok_or_else(|| Error::NotFound("This account is removed.".into()))?;
        for (pinned, fingerprint) in &changed {
            record_certificate(&mut account, *pinned, *fingerprint);
        }
        // The new date, when Bridge still shows the certificate being trusted.
        let read = match mail_server(&account) {
            Some(server) => bridge_certificate(&server.imap).await.ok(),
            None => None,
        };
        for (pinned, fingerprint) in &changed {
            let discovered = match pinned {
                Pinned::Mail => &mut account.mail.discovered,
                Pinned::Submit => &mut account.submit.discovered,
            };
            let date = read.as_ref().filter(|s| s.fingerprint == *fingerprint);
            set_valid_from(discovered, date.and_then(|s| s.valid_from_text()));
        }
        self.save_accounts(vec![account]).await?;
        self.backends.trust_certificates(id, &changed);
        self.retry_trust_changed(id);
        Ok(())
    }

    fn retry_trust_changed(&self, id: AccountId) {
        for (service, (reason, _)) in self.engine.blocked(id) {
            if reason == Blocked::TrustChanged {
                self.engine.retry_service(id, service);
            }
        }
    }

    /// "Do not trust": the block stays; the mail view's banner goes until the next start.
    pub fn decline_new_certificate(&self, id: AccountId) {
        declined().get_or_insert_with(HashSet::new).insert(id);
    }

    pub fn certificate_declined(&self, id: AccountId) -> bool {
        declined().as_ref().is_some_and(|set| set.contains(&id))
    }

    /// The account page's facts of the Bridge card: `{ was, now, launcher }`. `was` and `now`
    /// are `{ fingerprint, validFrom }` (64 hex digits; `YYYY-MM-DD` or null) or null. `now` is
    /// the certificate a connect refused, the only one Trust can trust: null with none;
    /// `launcher`: Proton Mail Bridge has a desktop entry here ("Open Bridge").
    pub async fn bridge_certificates(&self, id: AccountId) -> Value {
        let Some(account) = self.account(id) else {
            return Value::Null;
        };
        let was = account.mail.discovered.get(CERTIFICATE).map(|fingerprint| {
            json!({ "fingerprint": fingerprint, "validFrom": account.mail.discovered.get(VALID_FROM) })
        });
        let now = if self.is_demo() {
            // The demo never connects: Bridge's new certificate is the staged one.
            Some(super::staged::bridge_now())
        } else {
            // Two services that refused two certificates show none: Trust trusts one for both.
            let changed: Vec<_> = self
                .backends
                .changed_certificates(id)
                .into_iter()
                .map(|(_, f)| f)
                .collect();
            let changed = changed
                .first()
                .copied()
                .filter(|first| changed.iter().all(|f| f == first));
            let read = match mail_server(&account) {
                Some(server) => bridge_certificate(&server.imap).await.ok(),
                None => None,
            };
            // Only a refused certificate, which Trust can trust; the read gives its date.
            changed.map(|changed| json!({
                "fingerprint": changed.to_string(),
                "validFrom": read.filter(|s| s.fingerprint == changed).and_then(|s| s.valid_from_text()),
            }))
        };
        // The demo's Bridge has a launcher, so its card shows every action.
        let launcher = self.is_demo()
            || tokio::task::spawn_blocking(bridge_launcher)
                .await
                .ok()
                .flatten()
                .is_some();
        json!({ "was": was, "now": now, "launcher": launcher })
    }

    /// Starts Proton Mail Bridge from its desktop entry, if it has one.
    pub fn open_bridge(&self) {
        self.spawn(async {
            let started = tokio::task::spawn_blocking(|| {
                let entry = bridge_launcher()?;
                let command = exec_of(&std::fs::read_to_string(entry).ok()?)?;
                let (program, args) = command.split_first()?;
                let mut child = std::process::Command::new(program)
                    .args(args)
                    .spawn()
                    .ok()?;
                // Reaped when Bridge ends, so it leaves no zombie.
                std::thread::spawn(move || child.wait());
                Some(())
            })
            .await;
            if !matches!(started, Ok(Some(()))) {
                eprintln!("hyperbox: Proton Mail Bridge did not start");
            }
        });
    }
}

/// The settings of an Account whose mail server is on this computer.
fn mail_server(account: &Account) -> Option<ImapSettings> {
    ImapSettings::from_account(account)
        .ok()
        .filter(|s| is_loopback(&s.imap.host))
}

/// Keeps `date` as the trusted certificate's date; none removes an old one.
fn set_valid_from(discovered: &mut Value, date: Option<String>) {
    match date {
        Some(date) => discovered[VALID_FROM] = json!(date),
        None => {
            if let Some(facts) = discovered.as_object_mut() {
                facts.remove(VALID_FROM);
            }
        }
    }
}

/// The first desktop entry of Bridge in the XDG data directories.
fn bridge_launcher() -> Option<PathBuf> {
    let dirs = hyperbox_desktop::data_dirs();
    LAUNCHERS.iter().find_map(|name| {
        dirs.iter()
            .map(|d| d.join("applications").join(name))
            .find(|p| p.is_file())
    })
}

/// The command of a desktop entry's `Exec` key (Desktop Entry spec 1.5, "The Exec key"):
/// words split at spaces, double quotes kept together, field codes (`%f`, `%U`, …) left out.
fn exec_of(entry: &str) -> Option<Vec<String>> {
    let mut in_entry = false;
    let line = entry.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            return None;
        }
        line.strip_prefix("Exec=").filter(|_| in_entry)
    })?;
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut escaped, mut started) = (false, false, false);
    for c in line.chars() {
        match c {
            _ if escaped => {
                word.push(c);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' => {
                quoted = !quoted;
                started = true;
            }
            ' ' | '\t' if !quoted => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    words.retain(|w| !(w.len() == 2 && w.starts_with('%')));
    (!words.is_empty()).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exec_key_gives_the_command() {
        let entry = "[Desktop Entry]\nName=Proton Mail Bridge\nExec=protonmail-bridge %U\n";
        assert_eq!(exec_of(entry), Some(vec!["protonmail-bridge".to_owned()]));
        let flatpak = "[Desktop Entry]\nExec=/usr/bin/flatpak run --branch=stable \"--command=bridge gui\" ch.protonmail.protonmail-bridge @@u %u @@\n";
        assert_eq!(
            exec_of(flatpak).unwrap(),
            [
                "/usr/bin/flatpak",
                "run",
                "--branch=stable",
                "--command=bridge gui",
                "ch.protonmail.protonmail-bridge",
                "@@u",
                "@@"
            ]
        );
        // An action's Exec is not the entry's.
        let action = "[Desktop Action quit]\nExec=rm -rf /\n[Desktop Entry]\nExec=bridge\n";
        assert_eq!(exec_of(action), Some(vec!["bridge".to_owned()]));
        assert_eq!(exec_of("[Desktop Entry]\nName=Bridge\n"), None);
        assert_eq!(exec_of("[Desktop Entry]\nExec=%U\n"), None);
    }

    #[test]
    fn survives_garbage_entries() {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let alphabet = b"[]=\"\\ %\tExec\n";
        for _ in 0..3000 {
            let text: String = (0..(state % 120))
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    alphabet[(state % alphabet.len() as u64) as usize] as char
                })
                .collect();
            let _ = exec_of(&format!("[Desktop Entry]\n{text}"));
        }
    }

    #[test]
    fn a_trusted_certificate_is_kept_with_its_date() {
        let mut account =
            super::super::staged::Fix::Bridge.account(hyperbox_demo::demo_accounts()[0].clone());
        let trusted = Trusted {
            fingerprint: Fingerprint::of(b"bridge"),
            valid_from: Some("2026-11-18".into()),
        };
        record_trusted(&mut account, &trusted);
        for discovered in [&account.mail.discovered, &account.submit.discovered] {
            assert_eq!(
                discovered[CERTIFICATE],
                json!(trusted.fingerprint.to_string())
            );
            assert_eq!(discovered[VALID_FROM], json!("2026-11-18"));
        }
        record_trusted(
            &mut account,
            &Trusted {
                valid_from: None,
                ..trusted
            },
        );
        assert!(
            account.mail.discovered.get(VALID_FROM).is_none(),
            "no stale date"
        );
    }

    /// The race of review UI 1: the card shows Bridge's new certificate B. Before the click, a
    /// queued send meets another process with certificate C on the SMTP port, so the pin keeps
    /// C as the last refused one. "Trust the new certificate" for B must not trust C: nothing is
    /// trusted, the password never goes to C, and the card reads the certificate again.
    #[test]
    fn trust_trusts_only_the_certificate_the_card_shows() {
        use hyperbox_auth::{SecretKind, Secrets};
        use hyperbox_conformance::imap::{FakeImap, PASSWORD, USER};
        use hyperbox_conformance::servers::Mode;
        use hyperbox_conformance::smtp::FakeSmtp;
        use hyperbox_conformance::tls::localhost;
        use hyperbox_core::contract::model::{
            Address, CredentialRef, Draft, Endpoint, MailBackend, MailSemantics, ProfileId,
            Security, ServiceConfig, Smtp, SubmitBackend,
        };
        use hyperbox_sync::AccountState;
        use std::time::Duration;

        use super::super::gmail::tests::{Test, save};

        let (trusted, bridge, other) = (localhost(), localhost(), localhost());
        let print = |tls: &hyperbox_conformance::tls::Tls| Fingerprint::of(&tls.cert);
        let mut servers = None;
        let mut id = AccountId(0);
        let test = Test::start(
            "bridge-race",
            Duration::from_secs(60),
            |runtime, _, dir, secrets| {
                let (imap, smtp) = runtime.block_on(async {
                    let imap = FakeImap::start(Mode::StartTls, &bridge, &[]).await;
                    imap.lock().add_mailbox("INBOX", &[], 101);
                    (imap, FakeSmtp::start(Mode::StartTls, &other).await)
                });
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
                    tone: 3,
                    profile: ProfileId::Proton,
                    identities: Vec::new(),
                    mail: ServiceConfig::new(
                        MailBackend::Imap(endpoint(imap.address.port())),
                        CredentialRef::Password,
                    ),
                    submit: ServiceConfig::new(
                        SubmitBackend::Smtp(Smtp {
                            endpoint: endpoint(smtp.address.port()),
                            saves_sent: true,
                        }),
                        CredentialRef::Password,
                    ),
                    calendar: None,
                    semantics: MailSemantics::folders(),
                    settings: json!({ "sync_days": 30 }),
                };
                record_trusted(
                    &mut account,
                    &Trusted {
                        fingerprint: print(&trusted),
                        valid_from: None,
                    },
                );
                id = save(runtime, dir, secrets, account, None);
                runtime
                    .block_on(secrets.store(id, SecretKind::Password, PASSWORD))
                    .unwrap();
                servers = Some((imap, smtp));
            },
        );
        let (imap, smtp) = servers.unwrap();
        let s = &test.service;
        test.wait_for(id, |state| {
            matches!(
                state,
                AccountState::Blocked {
                    reason: Blocked::TrustChanged,
                    ..
                }
            )
        });

        // The card shows Bridge's B.
        let facts = test.block_on(s.bridge_certificates(id));
        let shown = print(&bridge).to_string();
        assert_eq!(facts["now"]["fingerprint"], json!(shown));

        // A queued send meets C on the SMTP port.
        let draft = Draft {
            to: vec![Address {
                name: None,
                email: "omar@example.com".into(),
            }],
            subject: "Hi".into(),
            text: "Hi.".into(),
            ..Draft::default()
        };
        test.block_on(async {
            let queued = s.engine.send(id, draft, None, None).await.unwrap();
            s.engine.send_now(queued).await.unwrap();
        });
        let changed_to_c = || {
            s.backends
                .changed_certificates(id)
                .iter()
                .all(|(_, f)| *f == print(&other))
        };
        for _ in 0..500 {
            if changed_to_c() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(changed_to_c(), "the pin keeps C as the last refused one");

        // The click on Trust, for the certificate the card shows.
        let answer = test.block_on(s.trust_new_certificate(id, print(&bridge)));
        assert!(
            matches!(
                answer,
                Err(Error::Blocked {
                    reason: Blocked::TrustChanged,
                    ..
                })
            ),
            "the certificate the card shows is not the refused one: {answer:?}"
        );
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            !smtp.lock().log.iter().any(|l| l.starts_with("AUTH")),
            "the password never goes to C"
        );
        assert_eq!(
            imap.lock()
                .log
                .iter()
                .filter(|l| l.contains("LOGIN") || l.contains("AUTHENTICATE"))
                .count(),
            0
        );
        let saved = s.account(id).unwrap();
        for discovered in [&saved.mail.discovered, &saved.submit.discovered] {
            assert_eq!(discovered[CERTIFICATE], json!(print(&trusted).to_string()));
        }
        // The card reads again and shows C, which the person can then look at and trust.
        let facts = test.block_on(s.bridge_certificates(id));
        assert_eq!(
            facts["now"]["fingerprint"],
            json!(print(&other).to_string())
        );
        test.block_on(s.trust_new_certificate(id, print(&other)))
            .unwrap();
        let saved = s.account(id).unwrap();
        for discovered in [&saved.mail.discovered, &saved.submit.discovered] {
            assert_eq!(discovered[CERTIFICATE], json!(print(&other).to_string()));
        }
    }
}
