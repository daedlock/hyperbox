use hyperbox_conformance::{
    imap::{FakeImap, PASSWORD},
    servers::{Mode, password, settings, source, submission},
    smtp::FakeSmtp,
    suite::{self, MailFixture, PushFixture},
    tls::localhost,
};
use hyperbox_core::contract::{
    model::{Account, MailSemantics},
    source::{MailSource, MailSubmission},
};
use hyperbox_imap::ImapLimits;
use std::sync::Arc;
use tokio::sync::Notify;

struct Fixture {
    gmail: bool,
    refused: Arc<dyn MailSource>,
    imap: FakeImap,
    smtp: FakeSmtp,
    gate: Arc<Notify>,
    source: Arc<dyn MailSource>,
    submission: Arc<dyn MailSubmission>,
}
async fn build(caps: &[&str]) -> Fixture {
    build_capped(caps, None).await
}
/// With IDLE on several connections: Fastmail's cap of 8 leaves 5 for IDLE (P-09a).
async fn build_push(caps: &[&str]) -> Fixture {
    build_capped(caps, Some(8)).await
}
async fn build_capped(caps: &[&str], max_connections: Option<u8>) -> Fixture {
    let tls = localhost();
    let imap = FakeImap::start(Mode::Tls, &tls, caps).await;
    imap.lock().add_mailbox("INBOX", &[], 101);
    if max_connections.is_some() {
        imap.lock().add_mailbox("Archive", &["\\Archive"], 102);
    }
    let smtp = FakeSmtp::start(Mode::Tls, &tls).await;
    let gate = Arc::new(Notify::new());
    smtp.lock().envelope_gate = Some(gate.clone());
    let servers = settings((imap.address, Mode::Tls), (smtp.address, Mode::Tls));
    let make = |pass| {
        let client = source(servers.clone(), password(pass), &tls);
        let client = match max_connections {
            Some(max_connections) => {
                let semantics = MailSemantics {
                    max_connections,
                    ..MailSemantics::folders()
                };
                let unlimited = ImapLimits {
                    bytes: None,
                    commands: None,
                };
                client.with_limits(&semantics, unlimited)
            }
            None => client,
        };
        if caps.contains(&"X-GM-EXT-1") {
            client.with_gmail_extensions()
        } else {
            client
        }
    };
    let source = Arc::new(make(PASSWORD));
    let refused = Arc::new(make("wrong"));
    let submission = Arc::new(submission(&servers, password(PASSWORD), &tls));
    Fixture {
        gmail: caps.contains(&"X-GM-EXT-1"),
        refused,
        imap,
        smtp,
        gate,
        source,
        submission,
    }
}
impl MailFixture for Fixture {
    fn cut_next_fetch(&self) -> Box<dyn Fn() + Send + Sync> {
        let server = self.imap.server.clone();
        Box::new(move || {
            server
                .lock()
                .unwrap()
                .fail_next("UID FETCH", "* BYE interrupted fetch")
        })
    }
    async fn seed(&self) {
        let mut server = self.imap.lock();
        for i in 1..=4 {
            let uid = server.append(
                "INBOX",
                &hyperbox_conformance::servers::message(
                    &format!("m{i}@example.com"),
                    &format!("Fixture {i}"),
                ),
                "11-Nov-2026 10:00:00 +0000",
                &[],
            );
            if self.gmail {
                server.message("INBOX", uid).gmail = Some(hyperbox_conformance::imap::Gmail {
                    id: i,
                    thread: i,
                    labels: ["\\Inbox".into()].into(),
                });
            }
        }
    }
    fn ids(&self) -> Vec<String> {
        (1..=4)
            .map(|i| {
                if self.gmail {
                    format!("gm:{i}")
                } else {
                    format!("INBOX/101:{i}")
                }
            })
            .collect()
    }
    fn ids_after_sweep(&self) -> Vec<String> {
        if self.gmail {
            ["gm:1", "gm:3", "gm:4"]
        } else {
            ["INBOX/101:1", "INBOX/102:3", "INBOX/102:4"]
        }
        .map(String::from)
        .to_vec()
    }
    async fn expire_and_remove_two(&self) {
        let mut s = self.imap.lock();
        s.expunge("INBOX", 1);
        s.expunge("INBOX", 2);
        s.mailbox("INBOX").uidvalidity = 102;
    }
    fn refused_source(&self) -> Arc<dyn MailSource> {
        self.refused.clone()
    }
    fn account(&self) -> Account {
        hyperbox_conformance::engine::imap_account()
    }
    fn source(&self) -> Arc<dyn MailSource> {
        self.source.clone()
    }
    fn submission(&self) -> Arc<dyn MailSubmission> {
        self.submission.clone()
    }
    async fn at_gate(&self) {
        self.gate.notified().await;
    }
    async fn read_started(&self) -> bool {
        !self.imap.lock().logged("LIST").is_empty()
    }
    async fn attempts(&self) -> usize {
        let server = self.smtp.lock();
        assert!(server.delivered.is_empty());
        assert_eq!(
            server.log.iter().filter(|s| s.starts_with("AUTH ")).count(),
            1
        );
        server.log.iter().filter(|s| s.as_str() == "DATA").count()
    }
}
impl PushFixture for Fixture {
    fn other_folder(&self) -> String {
        "Archive".into()
    }
    async fn deliver_to_inbox(&self) -> String {
        let raw = hyperbox_conformance::servers::message("new@example.com", "Pushed");
        let uid = self
            .imap
            .lock()
            .append("INBOX", &raw, "12-Nov-2026 10:00:00 +0000", &[]);
        format!("INBOX/101:{uid}")
    }
}
mod push {
    use super::*;
    #[tokio::test]
    async fn new_mail_in_inbox_shows_within_2_s_while_another_folder_is_open() {
        for caps in [
            &["UIDPLUS", "IDLE"][..],
            &["UIDPLUS", "IDLE", "CONDSTORE"],
            &["UIDPLUS", "IDLE", "CONDSTORE", "QRESYNC", "ENABLE"],
        ] {
            let fixture = build_push(caps).await;
            suite::new_mail_in_inbox_shows_within_2_s_while_another_folder_is_open(&fixture).await;
        }
    }
}
mod plain {
    use super::*;
    suite::mail!(|| build(&["UIDPLUS"]));
}
mod condstore {
    use super::*;
    suite::mail!(|| build(&["UIDPLUS", "CONDSTORE"]));
}
mod qresync {
    use super::*;
    suite::mail!(|| build(&["UIDPLUS", "CONDSTORE", "QRESYNC", "ENABLE"]));
}
mod gmail_mode {
    use super::*;
    suite::mail!(|| build(&["UIDPLUS", "X-GM-EXT-1"]));
}
