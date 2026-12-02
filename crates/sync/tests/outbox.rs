//! The Outbox: undo window, scheduled send, offline, failures, the Sent copy and restarts.

use std::time::{SystemTime, UNIX_EPOCH};

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_conformance::store::*;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{
    Account, Address, Draft, DraftAttachment, Flags, Identity, MailBackend, MessageBody,
    MessageMeta,
};
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::source::{Action, Change, RemoteSummary, SentCopy};
use hyperbox_sync::{DEFAULT_POLL, DEFAULT_UNDO_WINDOW, Engine, Event, OutboxId, OutboxState};

fn draft() -> Draft {
    Draft {
        from: Some(Address {
            name: Some("Omar Nasser".into()),
            email: "someone-else@example.net".into(),
        }),
        to: vec![Address {
            name: None,
            email: "lina@example.com".into(),
        }],
        subject: "Boarding pass".into(),
        text: "See the attached pass.".into(),
        attachments: vec![DraftAttachment {
            name: "pass.pdf".into(),
            mime_type: "application/pdf".into(),
            data: b"%PDF-1.4 fake".to_vec(),
            content_id: None,
        }],
        ..Draft::default()
    }
}

fn outbox_states(events: &[Event], id: OutboxId) -> Vec<OutboxState> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Outbox { id: i, state, .. } if *i == id => Some(state.clone()),
            _ => None,
        })
        .collect()
}

async fn online(account: Account) -> Setup {
    let gmail = account.mail.backend == MailBackend::GmailRest;
    let fake = Fake::new(if gmail {
        gmail_folders()
    } else {
        imap_folders()
    });
    fake.script().send_keeps_copy = gmail;
    fake.page(
        vec![new(1, &["INBOX"], Flags::default(), Some("t-1"))],
        "c1",
        false,
    );
    let t = setup(account, fake).await;
    t.start();
    run_for(1).await;
    t
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[tokio::test(start_paused = true)]
async fn a_message_leaves_after_the_undo_window() {
    let mut t = online(gmail_account()).await;
    let id = t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(9).await;
    assert!(t.fake.script().sent.is_empty());
    assert_eq!(
        t.engine.outbox().await.unwrap()[0].state,
        OutboxState::Queued
    );
    run_for(2).await;

    let (raw, thread) = t.fake.script().sent[0].clone();
    assert_eq!(t.fake.script().sent.len(), 1);
    assert_eq!(thread, None);
    let text = String::from_utf8_lossy(&raw);
    // The Account's address with the Draft's name, and a Message-ID in its domain.
    assert!(
        text.starts_with("From: Omar Nasser <omar@example.org>\r\n"),
        "{text}"
    );
    let message_id = text
        .lines()
        .find(|l| l.starts_with("Message-ID: <"))
        .unwrap();
    assert!(message_id.ends_with("@example.org>"), "{message_id}");
    assert!(text.contains("pass.pdf"));
    assert!(t.engine.outbox().await.unwrap().is_empty());
    assert_eq!(
        outbox_states(&t.events(), id),
        vec![OutboxState::Queued, OutboxState::Sending, OutboxState::Sent]
    );
    // Gmail keeps its own Sent copy.
    run_for(120).await;
    assert!(t.fake.script().appended.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_message_from_an_identity_keeps_it_and_a_foreign_address_does_not() {
    let mut account = gmail_account();
    account.identities = vec![Identity {
        address: Address {
            name: Some("Support".into()),
            email: "Help@Example.org".into(),
        },
    }];
    let t = online(account).await;
    let from = |email: &str| Draft {
        from: Some(Address {
            name: Some("Omar Nasser".into()),
            email: email.into(),
        }),
        ..draft()
    };
    t.engine
        .send(t.account, from("help@EXAMPLE.org"), None, None)
        .await
        .unwrap();
    run_for(11).await;
    t.engine
        .send(t.account, from("help@example.org.evil.example"), None, None)
        .await
        .unwrap();
    run_for(11).await;
    let sent = t.fake.script().sent.clone();
    let first = String::from_utf8_lossy(&sent[0].0);
    // As the Account spells it, with the draft's name; the Message-ID stays in the Account's
    // domain.
    assert!(
        first.starts_with("From: Omar Nasser <Help@Example.org>\r\n"),
        "{first}"
    );
    let second = String::from_utf8_lossy(&sent[1].0);
    assert!(
        second.starts_with("From: Omar Nasser <omar@example.org>\r\n"),
        "{second}"
    );
}

#[tokio::test(start_paused = true)]
async fn undo_takes_the_message_back_before_it_leaves() {
    let mut t = online(gmail_account()).await;
    let id = t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(5).await;
    let back = t.engine.undo(id).await.unwrap();
    assert_eq!(back.subject, "Boarding pass");
    assert_eq!(back.attachments, draft().attachments);
    run_for(120).await;
    assert!(t.fake.script().sent.is_empty());
    assert!(t.engine.outbox().await.unwrap().is_empty());
    assert_eq!(
        outbox_states(&t.events(), id),
        vec![OutboxState::Queued, OutboxState::Undone]
    );
    assert!(matches!(t.engine.undo(id).await, Err(Error::NotFound(_))));
}

#[tokio::test(start_paused = true)]
async fn hover_preserves_the_remaining_window_and_ignores_late_events() {
    let t = online(gmail_account()).await;
    let id = t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(4).await;
    t.engine.set_undo_held(id, true).await.unwrap();
    run_for(100).await;
    t.engine.set_undo_held(id, true).await.unwrap();
    assert!(t.fake.script().sent.is_empty());
    t.engine.set_undo_held(id, false).await.unwrap();
    run_for(4).await;
    t.engine.set_undo_held(id, false).await.unwrap();
    assert!(t.fake.script().sent.is_empty());
    run_for(3).await;
    assert_eq!(t.fake.script().sent.len(), 1);
    t.engine.set_undo_held(id, true).await.unwrap();
    let next = t.engine.send(t.account, draft(), None, None).await.unwrap();
    assert!(next > id);
    assert!(matches!(
        t.engine.send_now(id).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn send_now_retries_the_original_reply_once() {
    let t = online(gmail_account()).await;
    let reply = t.message_id(1).await;
    t.fake
        .script()
        .send_answers
        .push_back(Err(Error::Rejected("refused".into())));
    let id = t
        .engine
        .send(t.account, draft(), Some(reply), None)
        .await
        .unwrap();
    t.engine.set_undo_held(id, true).await.unwrap();
    run_for(20).await;
    t.engine.send_now(id).await.unwrap();
    t.engine.set_undo_held(id, false).await.unwrap();
    run_for(1).await;
    let failed = &t.engine.outbox().await.unwrap()[0];
    assert_eq!(failed.id, id);
    assert!(matches!(failed.state, OutboxState::Failed(_)));
    t.engine.send_now(id).await.unwrap();
    run_for(3).await;
    assert!(t.engine.outbox().await.unwrap().is_empty());
    let server = t.fake.script();
    assert_eq!(server.sent.len(), 1);
    assert_eq!(server.sent[0].1.as_deref(), Some("t-1"));
    assert!(String::from_utf8_lossy(&server.sent[0].0).contains("pass.pdf"));
}

#[tokio::test(start_paused = true)]
async fn send_all_uses_current_state_when_a_queued_delivery_just_became_unconfirmed() {
    let t = online(gmail_account()).await;
    t.fake
        .script()
        .send_answers
        .push_back(Err(Error::SendUnconfirmed));
    let first = t.engine.send(t.account, draft(), None, None).await.unwrap();
    let second = t.engine.send(t.account, draft(), None, None).await.unwrap();
    t.engine.set_undo_held(second, true).await.unwrap();
    // The quit dialog saw two queued messages. The first then lost its acknowledgment.
    let snapshot = t.engine.outbox().await.unwrap();
    assert_eq!(snapshot.len(), 2);
    assert!(snapshot.iter().all(|m| m.state == OutboxState::Queued));
    run_for(12).await;
    assert_eq!(t.fake.calls("send").len(), 1);

    t.engine.send_all_queued_now().await.unwrap();
    t.engine.set_undo_held(second, false).await.unwrap();
    run_for(12).await;
    let remaining = t.engine.outbox().await.unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, first);
    assert_eq!(
        remaining[0].state,
        OutboxState::Failed(Error::SendUnconfirmed.to_string())
    );
    assert_eq!(t.fake.calls("send").len(), 2);
    assert_eq!(t.fake.script().sent.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn quitting_after_send_now_offline_keeps_one_due_message() {
    let fake = Fake::new(gmail_folders());
    fake.script().down = Some(Error::Offline("disconnected".into()));
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue");
    let (account, id) = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine
            .start(account, Session::single(fake.clone()), DEFAULT_POLL)
            .unwrap();
        let id = engine.send(account, draft(), None, None).await.unwrap();
        engine.set_undo_held(id, true).await.unwrap();
        engine.send_all_queued_now().await.unwrap();
        engine.set_undo_held(id, false).await.unwrap();
        run_for(1).await;
        engine.shutdown().await;
        (account, id)
    };
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    assert_eq!(engine.outbox().await.unwrap()[0].id, id);
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(10).await;
    assert!(fake.script().sent.is_empty());
    fake.script().down = None;
    engine.wake(account);
    run_for(60).await;
    assert_eq!(fake.script().sent.len(), 1);
    assert!(engine.outbox().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn quitting_while_the_server_acknowledges_keeps_the_message_for_review() {
    let fake = Fake::new(gmail_folders());
    fake.script().send_delay = Some(std::time::Duration::from_secs(600));
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue");
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    let account = engine.add_account(gmail_account()).await.unwrap();
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    let id = engine.send(account, draft(), None, None).await.unwrap();
    engine.send_now(id).await.unwrap();
    run_for(3).await;
    assert_eq!(fake.script().sent.len(), 1);
    assert!(matches!(engine.send_now(id).await, Err(Error::Invalid(_))));
    engine.shutdown().await;
    let reopened = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    assert_eq!(
        reopened.outbox().await.unwrap()[0].state,
        OutboxState::Failed(Error::SendUnconfirmed.to_string())
    );
    reopened
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(600).await;
    assert_eq!(fake.script().sent.len(), 1);
    assert_eq!(
        reopened.undo(id).await.unwrap().attachments,
        draft().attachments
    );
}

#[tokio::test(start_paused = true)]
async fn a_scheduled_message_leaves_at_its_time() {
    let t = online(gmail_account()).await;
    let at = unix_now() + 3600;
    t.engine
        .send(t.account, draft(), None, Some(at))
        .await
        .unwrap();
    let listed = t.engine.outbox().await.unwrap();
    assert_eq!(listed[0].send_at, at);
    assert_eq!(listed[0].subject, "Boarding pass");
    run_for(3590).await;
    assert!(t.fake.script().sent.is_empty());
    run_for(20).await;
    assert_eq!(t.fake.script().sent.len(), 1);
}

/// Send later with Hyperbox closed at the time: the Message leaves as soon as it opens again.
#[tokio::test(start_paused = true)]
async fn a_scheduled_message_whose_time_passed_while_closed_leaves_at_start() {
    let fake = Fake::new(gmail_folders());
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let at = unix_now() + 600;
    let account = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine.send(account, draft(), None, Some(at)).await.unwrap();
        assert!(engine.outbox().await.unwrap()[0].scheduled);
        engine.shutdown().await;
        account
    };
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    // It opens an hour later: the time passed while it was closed.
    engine.advance_clock(std::time::Duration::from_secs(3600));
    let waiting = engine.outbox().await.unwrap();
    assert!(!waiting[0].scheduled, "its time has passed: it is due");
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(2).await;
    assert_eq!(fake.script().sent.len(), 1);
    assert!(engine.outbox().await.unwrap().is_empty());
}

/// Offline at the time (no network, so no send): the lists hear that the Message is due, and
/// move it from Scheduled to the Outbox then, not at the next Outbox change.
#[tokio::test(start_paused = true)]
async fn a_scheduled_message_offline_at_its_time_moves_to_the_outbox_then() {
    let mut t = online(gmail_account()).await;
    t.fake.script().down = Some(Error::Offline("network down".into()));
    let id = t
        .engine
        .send(t.account, draft(), None, Some(unix_now() + 600))
        .await
        .unwrap();
    run_for(590).await;
    t.events();
    assert!(t.engine.outbox().await.unwrap()[0].scheduled);
    run_for(15).await;
    assert_eq!(outbox_states(&t.events(), id), [OutboxState::Queued]);
    let waiting = t.engine.outbox().await.unwrap();
    assert!(!waiting[0].scheduled && waiting[0].state == OutboxState::Queued);
    assert!(t.fake.script().sent.is_empty());
}

#[tokio::test(start_paused = true)]
async fn only_a_message_with_a_send_time_to_come_is_scheduled() {
    let t = online(gmail_account()).await;
    let later = t
        .engine
        .send(t.account, draft(), None, Some(unix_now() + 3600))
        .await
        .unwrap();
    let now = t.engine.send(t.account, draft(), None, None).await.unwrap();
    let listed = t.engine.outbox().await.unwrap();
    let scheduled = |id| listed.iter().find(|m| m.id == id).unwrap().scheduled;
    assert!(scheduled(later));
    assert!(!scheduled(now), "the undo window is not a schedule");
}

#[tokio::test(start_paused = true)]
async fn a_new_time_moves_a_scheduled_message() {
    let t = online(gmail_account()).await;
    let id = t
        .engine
        .send(t.account, draft(), None, Some(unix_now() + 3600))
        .await
        .unwrap();
    let sooner = unix_now() + 60;
    t.engine.reschedule(id, sooner).await.unwrap();
    let listed = t.engine.outbox().await.unwrap();
    assert_eq!(listed[0].send_at, sooner);
    assert!(listed[0].scheduled);
    run_for(50).await;
    assert!(t.fake.script().sent.is_empty());
    run_for(20).await;
    assert_eq!(t.fake.script().sent.len(), 1);
    assert!(matches!(
        t.engine.reschedule(id, sooner + 600).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn a_message_in_its_undo_window_can_be_scheduled_instead() {
    let t = online(gmail_account()).await;
    let id = t.engine.send(t.account, draft(), None, None).await.unwrap();
    t.engine.reschedule(id, unix_now() + 3600).await.unwrap();
    assert!(t.engine.outbox().await.unwrap()[0].scheduled);
    run_for(60).await;
    assert!(t.fake.script().sent.is_empty(), "it waits for its new time");
}

/// "Send now and quit" sends what waits for the undo window, not what waits for its time.
#[tokio::test(start_paused = true)]
async fn send_all_now_leaves_scheduled_mail_for_its_time() {
    let t = online(gmail_account()).await;
    let later = t
        .engine
        .send(t.account, draft(), None, Some(unix_now() + 3600))
        .await
        .unwrap();
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    t.engine.send_all_queued_now().await.unwrap();
    run_for(2).await;
    assert_eq!(t.fake.script().sent.len(), 1);
    let left = t.engine.outbox().await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, later);
    assert!(left[0].scheduled);
}

#[tokio::test(start_paused = true)]
async fn the_undo_window_follows_the_setting_and_zero_sends_at_once() {
    let t = online(gmail_account()).await;
    t.engine.set_undo_window(std::time::Duration::ZERO);
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(1).await;
    assert_eq!(t.fake.script().sent.len(), 1, "Off: no undo window");

    t.engine.set_undo_window(std::time::Duration::from_secs(30));
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(25).await;
    assert_eq!(t.fake.script().sent.len(), 1);
    run_for(10).await;
    assert_eq!(t.fake.script().sent.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_send_fails_and_is_not_retried() {
    let mut t = online(gmail_account()).await;
    t.fake
        .script()
        .send_answers
        .push_back(Err(Error::Rejected("recipient refused".into())));
    let id = t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(600).await;
    assert_eq!(t.fake.calls("send").len(), 1);
    let failed = OutboxState::Failed("refused by the server: recipient refused".into());
    assert_eq!(t.engine.outbox().await.unwrap()[0].state, failed);
    assert_eq!(
        outbox_states(&t.events(), id),
        vec![OutboxState::Queued, OutboxState::Sending, failed]
    );
    // The app takes the failed Message back as a Draft.
    assert_eq!(t.engine.undo(id).await.unwrap().subject, "Boarding pass");
}

#[tokio::test(start_paused = true)]
async fn offline_holds_the_outbox_and_sends_once_later() {
    let t = online(gmail_account()).await;
    t.fake.script().down = Some(Error::Offline("network down".into()));
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(120).await;
    assert!(t.fake.calls("send").len() >= 2, "it tried and backs off");
    assert!(t.fake.script().sent.is_empty());
    assert_eq!(
        t.engine.outbox().await.unwrap()[0].state,
        OutboxState::Queued
    );
    t.fake.script().down = None;
    run_for(600).await;
    assert_eq!(t.fake.script().sent.len(), 1);
    assert!(t.engine.outbox().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn imap_appends_the_sent_copy_and_a_failed_append_never_sends_again() {
    let t = online(imap_account()).await;
    t.fake.script().append_answers.push_back(Err(Error::Server {
        message: "busy".into(),
        retry_after: Some(30),
    }));
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(11).await;
    assert_eq!(t.fake.calls("append").len(), 1);
    run_for(60).await;
    let s = t.fake.script();
    assert_eq!(s.sent.len(), 1);
    assert_eq!(s.appended.len(), 1);
    let (folder, raw, flags) = &s.appended[0];
    assert_eq!(folder, "Sent");
    assert_eq!(raw, &s.sent[0].0);
    assert_eq!(
        *flags,
        Flags {
            seen: true,
            ..Flags::default()
        }
    );
}

/// Gmail over IMAP: Gmail's SMTP saves the Sent copy and does not name it. The submission
/// says so ([`SentCopy::ServerKept`] without an id), so the engine appends none (contract v14a).
#[tokio::test(start_paused = true)]
async fn imap_without_sent_copy_appends_nothing() {
    let fake = Fake::new(imap_folders());
    let store = Box::new(hyperbox_store::SqliteStore::in_memory().unwrap());
    let t = setup_on(imap_account(), fake.clone(), store).await;
    t.start();
    run_for(1).await;
    fake.script()
        .send_answers
        .push_back(Ok(SentCopy::ServerKept(None)));
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(120).await;
    assert!(t.engine.outbox().await.unwrap().is_empty());
    let s = fake.script();
    assert_eq!(s.sent.len(), 1);
    assert!(s.appended.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_reply_keeps_the_provider_thread_and_marks_the_message_answered() {
    let t = online(gmail_account()).await;
    let reply = t.message_id(1).await;
    let mut d = draft();
    d.in_reply_to = Some("msg-1@mail.example.com".into());
    d.references = vec!["msg-1@mail.example.com".into()];
    t.engine
        .send(t.account, d, Some(reply), None)
        .await
        .unwrap();
    run_for(11).await;
    assert_eq!(t.fake.script().sent[0].1.as_deref(), Some("t-1"));
    assert!(t.find(1).await.1.flags.answered);
    assert!(t.fake.script().applied.iter().any(|a| matches!(
        a,
        Action::SetFlags { remote_id, changes } if remote_id == "m1" && changes.answered == Some(true)
    )));
}

#[tokio::test(start_paused = true)]
async fn a_draft_that_cannot_be_built_is_refused_at_once() {
    let t = online(gmail_account()).await;
    let mut d = draft();
    d.to = vec![Address {
        name: None,
        email: "bad\r\nBcc: x@example.com".into(),
    }];
    assert!(matches!(
        t.engine.send(t.account, d, None, None).await,
        Err(Error::Invalid(_))
    ));
    assert!(t.engine.outbox().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_outbox_survives_a_restart() {
    let fake = Fake::new(gmail_folders());
    let dir = tempfile::tempdir().unwrap();
    let queue = dir.path().join("queue.sqlite3");
    let at = unix_now() + 600;
    let account = {
        let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
            .await
            .unwrap();
        let account = engine.add_account(gmail_account()).await.unwrap();
        engine.send(account, draft(), None, Some(at)).await.unwrap();
        account
    };
    let engine = Engine::open(file_store(&dir), &queue, DEFAULT_UNDO_WINDOW)
        .await
        .unwrap();
    assert_eq!(engine.outbox().await.unwrap()[0].send_at, at);
    engine
        .start(account, Session::single(fake.clone()), DEFAULT_POLL)
        .unwrap();
    run_for(590).await;
    assert!(fake.script().sent.is_empty());
    run_for(20).await;
    assert_eq!(fake.script().sent.len(), 1);
    let text = String::from_utf8_lossy(&fake.script().sent[0].0).to_string();
    assert!(text.contains("pass.pdf"), "attachments survive the restart");
}

#[tokio::test(start_paused = true)]
async fn the_undo_window_ends_on_time_during_a_long_first_sync() {
    let fake = Fake::new(gmail_folders());
    fake.script().sync_delay = Some(std::time::Duration::from_secs(5));
    for n in 1..=4 {
        fake.page(vec![inbox(n)], &format!("c{n}"), n < 4);
    }
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    // The undo window ends at 11 s; the sync pages come at 5, 10, 15 and 20 s.
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(16).await;
    assert_eq!(fake.script().sent.len(), 1, "sent between two pages");
    assert_eq!(fake.calls("sync").len(), 3, "the sync is not done yet");
    run_for(10).await;
    assert_eq!(
        t.threads(hyperbox_core::contract::query::Query::default())
            .await
            .len(),
        4
    );
}

#[tokio::test(start_paused = true)]
async fn sent_is_reported_once_the_server_took_it_even_when_the_store_fails_after() {
    let store = FailingStore::new();
    let message_fails = store.message_fails.clone();
    let fake = Fake::new(gmail_folders());
    fake.script().send_keeps_copy = true;
    fake.page(
        vec![new(1, &["INBOX"], Flags::default(), Some("t-1"))],
        "c1",
        false,
    );
    let mut t = setup_on(gmail_account(), fake.clone(), Box::new(store)).await;
    t.start();
    run_for(1).await;
    let reply = t.message_id(1).await;
    let id = t
        .engine
        .send(t.account, draft(), Some(reply), None)
        .await
        .unwrap();
    *message_fails.lock().unwrap() = true;
    run_for(11).await;

    assert_eq!(fake.script().sent.len(), 1);
    assert_eq!(
        outbox_states(&t.events(), id),
        vec![OutboxState::Queued, OutboxState::Sending, OutboxState::Sent]
    );
    assert!(t.engine.outbox().await.unwrap().is_empty());
    run_for(600).await;
    assert_eq!(fake.script().sent.len(), 1, "never sent again");
}

#[tokio::test(start_paused = true)]
async fn a_failing_outbox_does_not_stop_new_mail() {
    let fake = Fake::new(gmail_folders());
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    // SMTP 451 again and again: the Message stays in the Outbox.
    fake.script().send_answers.extend((0..50).map(|_| {
        Err(Error::Server {
            message: "451 try again later".into(),
            retry_after: Some(30),
        })
    }));
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(20).await;
    assert!(!fake.calls("send").is_empty());
    // New mail keeps coming while the Outbox fails.
    fake.page(vec![inbox(5)], "c2", false);
    run_for(120).await;
    assert_eq!(t.find(5).await.1.subject, "Gate change 5");
    assert_eq!(
        t.engine.outbox().await.unwrap()[0].state,
        OutboxState::Queued
    );
}

#[tokio::test(start_paused = true)]
async fn a_store_failure_on_the_answered_flag_still_completes_the_send() {
    let store = FailingStore::new();
    let flags_fail = store.flags_fail.clone();
    let fake = Fake::new(gmail_folders());
    fake.script().send_keeps_copy = true;
    fake.page(
        vec![new(1, &["INBOX"], Flags::default(), Some("t-1"))],
        "c1",
        false,
    );
    let mut t = setup_on(gmail_account(), fake.clone(), Box::new(store)).await;
    t.start();
    run_for(1).await;
    let reply = t.message_id(1).await;
    let id = t
        .engine
        .send(t.account, draft(), Some(reply), None)
        .await
        .unwrap();
    *flags_fail.lock().unwrap() = true;
    run_for(11).await;

    assert_eq!(
        outbox_states(&t.events(), id),
        vec![OutboxState::Queued, OutboxState::Sending, OutboxState::Sent]
    );
    assert!(t.engine.outbox().await.unwrap().is_empty());
    // The answered flag was committed with the send: the server gets it.
    assert!(fake.remote("m1").unwrap().flags.answered);
    run_for(600).await;
    assert_eq!(fake.script().sent.len(), 1, "never sent again");
}

/// The server's copy of `raw` as headers only, in `folder` (the sync brings the body later).
fn copy_without_body(fake: &Fake, remote: &str, raw: &[u8], folder: &str) -> Change {
    let text = String::from_utf8(raw.to_vec()).unwrap();
    let (head, _) = text.split_once("\r\n\r\n").unwrap();
    fake.script().bodies.insert(remote.into(), raw.to_vec());
    Change::Summary(RemoteSummary {
        arrived: false,
        remote_id: remote.into(),
        provider_thread: None,
        folders: vec![folder.into()],
        flags: Flags::default(),
        received: None,
        headers: format!("{head}\r\n\r\n").into_bytes(),
        snippet: "Line one Line two".into(),
        size: raw.len() as u64,
    })
}

async fn stored_body(t: &Setup, remote: &str) -> (MessageMeta, MessageBody) {
    let (_, meta) = t.find_remote(remote).await;
    let id = meta.id;
    let (_, meta, body) = t.engine.read(move |s| s.message(id)).await.unwrap();
    (meta, body)
}

/// The copy that SMTP's append put in Sent reads as the bytes that left, before any download;
/// a Message in another Folder with the same Message-ID (one sent back) and a sent Message with
/// files download as before.
#[tokio::test(start_paused = true)]
async fn the_sent_copy_has_the_body_of_the_bytes_that_left() {
    let t = online(imap_account()).await;
    t.fake.script().body_delay = Some(std::time::Duration::from_secs(24 * 3600));
    let text = Draft {
        text: "Hello Sara,\nLine one\nLine two\n\nAfter a blank line".into(),
        html: Some(
            "<div dir=\"auto\">Hello Sara,</div><div dir=\"auto\">Line one<br>Line two</div>\
             <div dir=\"auto\"><br></div><div dir=\"auto\">After a blank line</div>"
                .into(),
        ),
        attachments: Vec::new(),
        ..draft()
    };
    t.engine.send(t.account, text, None, None).await.unwrap();
    t.engine.send(t.account, draft(), None, None).await.unwrap();
    run_for(11).await;
    let (text_raw, files_raw) = {
        let s = t.fake.script();
        (s.sent[0].0.clone(), s.sent[1].0.clone())
    };
    let changes = vec![
        copy_without_body(&t.fake, "sent-1", &text_raw, "Sent"),
        copy_without_body(&t.fake, "back-1", &text_raw, "INBOX"),
        copy_without_body(&t.fake, "sent-2", &files_raw, "Sent"),
    ];
    t.fake.page(changes, "c2", false);
    run_for(120).await;

    let (_, want) = hyperbox_mime::parse(&text_raw, t.account, "sent-1", None).unwrap();
    let (_, body) = stored_body(&t, "sent-1").await;
    assert!(!body.missing, "the Sent copy has its body");
    assert_eq!((&body.text, &body.html), (&want.text, &want.html));
    assert!(
        body.text
            .unwrap()
            .contains("Line one\r\nLine two\r\n\r\nAfter")
    );

    let (_, back) = stored_body(&t, "back-1").await;
    assert!(back.missing, "a Message outside Sent keeps its own body");
    let (meta, files) = stored_body(&t, "sent-2").await;
    assert!(files.missing, "a sent Message with files downloads");
    assert!(meta.attachments.is_empty());
    assert!(t.fake.script().body_ids.is_empty());
}
