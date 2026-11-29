//! Invitations from mail through the engine (HB-199): a synced mail and a downloaded body
//! become invitations, and the answer goes to the organizer once, through the Outbox.

use hyperbox_conformance::engine::*;
use hyperbox_conformance::mail::*;
use hyperbox_core::contract::calendar::Rsvp;
use hyperbox_core::contract::model::Flags;
use hyperbox_core::contract::source::{Change, RemoteMessage, RemoteSummary};
use hyperbox_sync::InvitationOutcome;

const GOOGLE: &[u8] = include_bytes!("fixtures/imip/google-request.eml");
const APPLE: &[u8] = include_bytes!("fixtures/imip/apple-request.eml");

fn delivered(remote_id: &str, raw: &[u8]) -> Change {
    Change::New(RemoteMessage {
        remote_id: remote_id.into(),
        provider_thread: None,
        folders: vec!["INBOX".into()],
        flags: Flags::default(),
        received: None,
        raw: raw.to_vec(),
    })
}

/// The REPLY mails the fake server took.
fn replies(fake: &Fake) -> Vec<String> {
    (fake.script().sent.iter())
        .map(|(raw, _)| String::from_utf8_lossy(raw).into_owned())
        .filter(|raw| raw.contains("method=REPLY") || raw.contains("method=\"REPLY\""))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_synced_invitation_is_answered_once_by_mail() {
    let fake = Fake::new(imap_folders());
    fake.page(
        vec![delivered("g1", GOOGLE), delivered("a1", APPLE), inbox(3)],
        "c1",
        false,
    );
    let t = setup(imap_account(), fake.clone()).await;
    t.start();
    run_for(1).await;

    let (_, google) = t.find_remote("g1").await;
    let invitation = t.engine.invitation(google.id).await.unwrap().unwrap();
    assert_eq!(invitation.outcome, InvitationOutcome::Taken);
    let copy = invitation.copy.as_ref().unwrap();
    assert_eq!(copy.master.as_ref().unwrap().title, "Design review");
    let (_, plain) = t.find(3).await;
    assert_eq!(t.engine.invitation(plain.id).await.unwrap(), None);

    let id = invitation.id.unwrap();
    for _ in 0..2 {
        (t.engine)
            .answer_invitation(t.account, id, Rsvp::Yes, "answer-1".into())
            .await
            .unwrap();
    }
    run_for(30).await;
    let sent = replies(&fake);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("<lina@example.com>"), "{}", sent[0]);
    assert!(
        sent[0].contains("Subject: Accepted: Design review"),
        "{}",
        sent[0]
    );
    let answered = t.engine.invitation(google.id).await.unwrap().unwrap();
    let text = answered.copy.unwrap().to_ics().unwrap();
    assert!(text.contains("PARTSTAT=ACCEPTED"), "{text}");
    let (_, apple) = t.find_remote("a1").await;
    let apple = t.engine.invitation(apple.id).await.unwrap().unwrap();
    assert_eq!(apple.outcome, InvitationOutcome::Taken);
}

/// A Gmail-style sync gives the headers only; the invitation comes with the body.
#[tokio::test(start_paused = true)]
async fn an_invitation_comes_with_its_downloaded_body() {
    let fake = Fake::new(gmail_folders());
    let text = String::from_utf8_lossy(GOOGLE).into_owned();
    let (head, _) = text.split_once("\r\n\r\n").unwrap();
    fake.script().bodies.insert("g1".into(), GOOGLE.to_vec());
    let summary = Change::Summary(RemoteSummary {
        arrived: false,
        remote_id: "g1".into(),
        provider_thread: None,
        folders: vec!["INBOX".into()],
        flags: Flags::default(),
        received: Some(1_795_165_200),
        headers: format!("{head}\r\n\r\n").into_bytes(),
        snippet: "Design review".into(),
        size: GOOGLE.len() as u64,
    });
    fake.page(vec![summary], "c1", false);
    let t = setup(gmail_account(), fake.clone()).await;
    t.start();
    run_for(1).await;
    let (thread, meta) = t.find_remote("g1").await;
    // The headers alone hold no invitation (the background download may have run).
    t.engine.fetch_bodies(thread).await.unwrap();
    let invitation = t.engine.invitation(meta.id).await.unwrap().unwrap();
    assert_eq!(invitation.outcome, InvitationOutcome::Taken);
}
