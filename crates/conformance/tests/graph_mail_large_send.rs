//! A message over Graph's 4 MB request limit (HB-247) on the fake Graph mail service: a hidden
//! draft from the person's MIME, its largest attachments one by one (a `fileAttachment` under
//! 3 MB, an upload session above), then `send`. A cut answer at each step sends the message at
//! most once and leaves no draft, and the engine never sees the draft.
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{
    DRAFTS, FakeAttachment, FakeFolder, FakeGraphMail, FakeMessage, SENT, TOKEN,
};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Address, Draft, DraftAttachment};
use hyperbox_core::contract::source::{Change, MailSource, MailSubmission, SentCopy, SyncCursor};
use hyperbox_graph::{Graph, GraphMail, MailboxLimit};
use serde_json::json;

const MESSAGE_ID: &str = "<hb-247-1@example.com>";

fn source(fake: &FakeGraphMail) -> GraphMail {
    GraphMail::routed(FakeToken::new(TOKEN), &fake.uri(), &MailboxLimit::new()).unwrap()
}

fn bytes(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add((i >> 8) as u8) ^ seed)
        .collect()
}

/// One attachment of [`message`].
struct File {
    name: &'static str,
    content_type: &'static str,
    content_id: Option<&'static str>,
    bytes: Vec<u8>,
}

/// The files of the 25 MB message: two over 3 MB (upload sessions), one of 2.5 MB (one
/// request), and a 1.5 MB file and an inline picture that stay in the draft's MIME.
fn files() -> Vec<File> {
    let file = |name, content_type, content_id, n, seed| File {
        name,
        content_type,
        content_id,
        bytes: bytes(n, seed),
    };
    vec![
        file("pic.png", "image/png", Some("pic@example.com"), 600_000, 1),
        file("report.pdf", "application/pdf", None, 8_000_000, 2),
        file("photos.zip", "application/zip", None, 6_000_000, 3),
        file("plan.jpg", "image/jpeg", None, 2_500_000, 4),
        file("notes.jpg", "image/jpeg", None, 1_500_000, 5),
    ]
}

fn base64_lines(bytes: &[u8]) -> String {
    let text = STANDARD.encode(bytes);
    let lines: Vec<&str> = text
        .as_bytes()
        .chunks(76)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    lines.join("\r\n")
}

/// A reply with the files, as the composer builds it: about 25 MB.
fn message(files: &[File]) -> Vec<u8> {
    let mut raw = format!(
        "From: Lina <lina@example.com>\r\n\
To: Sam <sam@example.com>\r\n\
Subject: Photos from Friday\r\n\
Message-ID: {MESSAGE_ID}\r\n\
In-Reply-To: <thread-1@example.com>\r\n\
References: <thread-0@example.com> <thread-1@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
\r\n\
--outer\r\n\
Content-Type: multipart/related; boundary=\"inner\"\r\n\
\r\n\
--inner\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Here they are <img src=\"cid:pic@example.com\"></p>\r\n"
    );
    for file in files {
        let (boundary, disposition) = match file.content_id {
            Some(_) => ("inner", "inline"),
            None => ("outer", "attachment"),
        };
        if boundary == "outer" && !raw.contains("--inner--") {
            raw.push_str("--inner--\r\n\r\n");
        }
        raw.push_str(&format!(
            "--{boundary}\r\nContent-Type: {}; name=\"{}\"\r\n\
Content-Disposition: {disposition}; filename=\"{}\"\r\n",
            file.content_type, file.name, file.name
        ));
        if let Some(id) = file.content_id {
            raw.push_str(&format!("Content-ID: <{id}>\r\n"));
        }
        raw.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
        raw.push_str(&base64_lines(&file.bytes));
        raw.push_str("\r\n");
    }
    raw.push_str("--outer--\r\n");
    raw.into_bytes()
}

/// The paths of the requests the fake saw that end with `tail`.
fn count(fake: &FakeGraphMail, tail: &str) -> usize {
    fake.state()
        .seen
        .iter()
        .filter(|s| s.path.ends_with(tail))
        .count()
}

/// The messages in `folder` that are still there.
fn in_folder(fake: &FakeGraphMail, folder: &str) -> Vec<String> {
    let state = fake.state();
    state
        .messages
        .iter()
        .filter(|(_, m)| m.folder == folder && !m.deleted)
        .map(|(id, _)| id.clone())
        .collect()
}

/// The ids of the hidden folders.
fn hidden_folders(fake: &FakeGraphMail) -> Vec<String> {
    let state = fake.state();
    state
        .folders
        .iter()
        .filter(|f| f.hidden)
        .map(|f| f.id.clone())
        .collect()
}

/// Every draft that is still on the server, in any folder.
fn drafts_left(fake: &FakeGraphMail) -> Vec<String> {
    let state = fake.state();
    state
        .messages
        .iter()
        .filter(|(_, m)| !m.deleted && m.json["isDraft"] == true)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Every sync page until `more` is false.
async fn drain(mail: &GraphMail) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut cursor: Option<SyncCursor> = None;
    for _ in 0..1_000 {
        let page = mail.sync(cursor.as_ref(), 100).await.unwrap();
        changes.extend(page.changes);
        cursor = Some(page.cursor);
        if !page.more {
            return changes;
        }
    }
    panic!("the sync never ended");
}

/// The one message sent, with its attachments, is the person's message.
fn assert_sent_once(fake: &FakeGraphMail, files: &[File]) {
    assert_eq!(count(fake, "/send"), 1, "one send request");
    assert_eq!(count(fake, "/sendMail"), 0);
    let sent = in_folder(fake, SENT);
    assert_eq!(sent.len(), 1, "one copy in Sent Items: {sent:?}");
    let state = fake.state();
    assert_eq!(state.sent.len(), 1);
    let skeleton = String::from_utf8_lossy(&state.sent[0]).into_owned();
    for header in [
        format!("Message-ID: {MESSAGE_ID}"),
        "In-Reply-To: <thread-1@example.com>".into(),
        "References: <thread-0@example.com> <thread-1@example.com>".into(),
        "Subject: Photos from Friday".into(),
    ] {
        assert!(skeleton.contains(&header), "{header}");
    }
    let message = &state.messages[&sent[0]];
    assert_eq!(message.json["internetMessageId"], MESSAGE_ID);
    // The skeleton keeps the small files; the others are attachments of the draft.
    let added = &state.attachments[&sent[0]];
    for file in files {
        let in_mime = skeleton.contains(&format!("name=\"{}\"", file.name));
        let as_attachment = added.iter().filter(|a| a.name == file.name).count();
        assert_eq!(
            u8::from(in_mime) + as_attachment as u8,
            1,
            "{} goes once",
            file.name
        );
    }
    for (name, uploaded) in [
        ("report.pdf", true),
        ("photos.zip", true),
        ("plan.jpg", false),
    ] {
        let file = files.iter().find(|f| f.name == name).unwrap();
        let expected = FakeAttachment {
            name: name.into(),
            content_type: file.content_type.into(),
            content_id: None,
            inline: false,
            bytes: file.bytes.clone(),
            uploaded,
        };
        assert!(
            added.contains(&expected),
            "{name} with its bytes, uploaded: {uploaded}"
        );
    }
    assert_eq!(
        state.uploads_with_token, 0,
        "no token goes to the upload link"
    );
}

#[tokio::test]
async fn a_25_mb_message_goes_out_once_through_a_hidden_draft() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let files = files();
    let raw = message(&files);
    assert!(raw.len() > 24_000_000, "{}", raw.len());

    let sent = MailSubmission::send(&mail, &raw, Some("conv-thread-1")).await;

    assert_eq!(sent, Ok(SentCopy::ServerKept(None)));
    assert_sent_once(&fake, &files);
    assert!(drafts_left(&fake).is_empty());
    assert!(in_folder(&fake, DRAFTS).is_empty(), "never in Drafts");
    let hidden = hidden_folders(&fake);
    assert_eq!(hidden.len(), 1);
    // 3 MiB per PUT: 8 MB in 3 requests, 6 MB in 2.
    assert_eq!(count(&fake, "/AttachmentSessions/s-1"), 3);
    assert_eq!(count(&fake, "/AttachmentSessions/s-2"), 2);
    // The engine never sees the hidden folder; it sees the one sent copy in Sent Items.
    let folders = mail.folders().await.unwrap();
    assert!(folders.iter().all(|f| f.remote_id != hidden[0]));
    let summaries: Vec<_> = drain(&mail)
        .await
        .into_iter()
        .filter_map(|c| match c {
            Change::Summary(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].folders, [SENT]);
    assert!(!summaries[0].flags.draft);

    // A second message reuses the folder.
    let mut second = raw.clone();
    let at = second.windows(9).position(|w| w == b"hb-247-1@").unwrap();
    second[at + 7] = b'2';
    MailSubmission::send(&mail, &second, None).await.unwrap();
    assert_eq!(hidden_folders(&fake), hidden);
    let makes = fake
        .state()
        .seen
        .iter()
        .filter(|s| s.method == "POST" && s.path == "/v1.0/me/mailFolders")
        .count();
    assert_eq!(makes, 1, "one folder make");
}

/// The answer of the write number `step` (from 0) is lost after the server made it. The first
/// try fails and sends nothing; the engine's next try sends the message once and leaves no
/// draft.
async fn cut_at(step: usize, path_end: &str) {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let files = files();
    let raw = message(&files);
    {
        let mut state = fake.state();
        state.writes_before_loss = step;
        state.lost_writes = 1;
    }

    let err = MailSubmission::send(&mail, &raw, None).await.unwrap_err();

    let cut = fake
        .state()
        .seen
        .iter()
        .filter(|s| s.method != "GET")
        .nth(step)
        .map(|s| s.path.clone())
        .unwrap();
    assert!(cut.ends_with(path_end), "step {step} is {cut}");
    assert!(err.is_transient(), "the engine tries again: {err:?}");
    assert!(fake.state().sent.is_empty(), "nothing sent");

    MailSubmission::send(&mail, &raw, None).await.unwrap();

    assert_sent_once(&fake, &files);
    assert!(drafts_left(&fake).is_empty(), "{:?}", drafts_left(&fake));
    assert_eq!(hidden_folders(&fake).len(), 1);
}

#[tokio::test]
async fn a_cut_at_the_folder_make_sends_once_and_makes_one_folder() {
    cut_at(0, "/v1.0/me/mailFolders").await;
}

#[tokio::test]
async fn a_cut_at_the_draft_make_sends_once_and_leaves_no_draft() {
    cut_at(1, "/messages").await;
}

#[tokio::test]
async fn a_cut_at_an_upload_session_make_sends_once_and_leaves_no_draft() {
    cut_at(2, "/createUploadSession").await;
}

#[tokio::test]
async fn a_cut_at_each_upload_chunk_sends_once_and_leaves_no_draft() {
    // Writes 3-5 are the 8 MB file's chunks, 7-8 the 6 MB file's.
    for (step, session) in [(3, "s-1"), (4, "s-1"), (5, "s-1"), (7, "s-2"), (8, "s-2")] {
        cut_at(step, &format!("/AttachmentSessions/{session}")).await;
    }
}

#[tokio::test]
async fn a_cut_at_the_attachment_request_sends_once_and_leaves_no_draft() {
    cut_at(9, "/attachments").await;
}

#[tokio::test]
async fn a_cut_at_send_is_unconfirmed_and_never_sends_again() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let files = files();
    let raw = message(&files);
    {
        let mut state = fake.state();
        state.writes_before_loss = 10;
        state.lost_writes = 1;
    }

    let err = MailSubmission::send(&mail, &raw, None).await.unwrap_err();

    assert_eq!(err, Error::SendUnconfirmed);
    assert_sent_once(&fake, &files);
    let last = fake.state().seen.last().map(|s| s.path.clone()).unwrap();
    assert!(last.ends_with("/send"), "nothing after send: {last}");
    assert!(drafts_left(&fake).is_empty());
}

#[tokio::test]
async fn a_message_at_the_limit_still_goes_in_one_send_mail() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let mut files = files();
    files.truncate(1);
    files[0].bytes.truncate(2_000_000);
    let raw = message(&files);
    assert!(raw.len() < 3_000_000);

    MailSubmission::send(&mail, &raw, None).await.unwrap();

    let seen = fake.take_seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].path, "/v1.0/me/sendMail");
    assert_eq!(fake.state().sent, [raw]);
}

/// The fallback client of an account on IMAP has no `Mail.ReadWrite`: it cannot make a draft,
/// so a large message is refused before any request, as before.
#[tokio::test]
async fn the_imap_fallback_client_refuses_a_large_message_before_any_request() {
    let fake = FakeGraphMail::start().await;
    let graph = Graph::routed(FakeToken::new(TOKEN), &fake.uri()).unwrap();

    let err = MailSubmission::send(&graph, &message(&files()), None)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Invalid(_)), "{err:?}");
    assert!(fake.take_seen().is_empty());
}

/// An item `send` took can stay in the hidden folder until Exchange moves it to Sent Items.
/// The person's "send again" then removes only a draft (`isDraft: true`); an item that is not a
/// draft stays, whatever its Message-ID.
#[tokio::test]
async fn a_retry_removes_only_a_draft_never_a_sent_item() {
    for is_draft in [false, true] {
        let fake = FakeGraphMail::start().await;
        {
            let mut state = fake.state();
            state.folders.push(FakeFolder {
                hidden: true,
                ..FakeFolder::new("f-hidden", "Hyperbox outgoing", None)
            });
            let json = json!({
                "id": "taken-1",
                "parentFolderId": "f-hidden",
                "internetMessageId": MESSAGE_ID,
                "isDraft": is_draft,
            });
            state.messages.insert(
                "taken-1".into(),
                FakeMessage {
                    folder: "f-hidden".into(),
                    json,
                    version: 1,
                    deleted: false,
                    left: Vec::new(),
                },
            );
        }
        let mail = source(&fake);
        let files = files();

        MailSubmission::send(&mail, &message(&files), None)
            .await
            .unwrap();

        let removed = count(&fake, "/taken-1/permanentDelete");
        let left = in_folder(&fake, "f-hidden").contains(&"taken-1".to_owned());
        assert_eq!(removed, usize::from(is_draft), "isDraft {is_draft}");
        assert_eq!(left, !is_draft, "isDraft {is_draft}");
        assert_eq!(count(&fake, "/send"), 1);
    }
}

/// The hidden folder made before the rename (2026-11-28) gets the new name and stays in use:
/// a draft a cut try left in it is still removed, and no second folder is made. When Graph's
/// answer to the rename is lost, the send goes on in the same folder.
#[tokio::test]
async fn the_folder_of_the_old_name_is_renamed_and_keeps_its_drafts() {
    for lost in [false, true] {
        let fake = FakeGraphMail::start().await;
        {
            let mut state = fake.state();
            state.folders.push(FakeFolder {
                hidden: true,
                ..FakeFolder::new("f-old", "Hushbox outgoing", None)
            });
            // A person's own folder of the old name is never touched.
            state.folders.push(FakeFolder::new(
                "f-person",
                "Hushbox outgoing",
                Some("f-inbox"),
            ));
            let json = json!({
                "id": "left-1",
                "parentFolderId": "f-old",
                "internetMessageId": MESSAGE_ID,
                "isDraft": true,
            });
            state.messages.insert(
                "left-1".into(),
                FakeMessage {
                    folder: "f-old".into(),
                    json,
                    version: 1,
                    deleted: false,
                    left: Vec::new(),
                },
            );
            if lost {
                state.lost_writes = 1;
            }
        }
        let mail = source(&fake);
        let files = files();

        MailSubmission::send(&mail, &message(&files), None)
            .await
            .unwrap();

        let state = fake.state();
        let name = |id: &str| {
            state
                .folders
                .iter()
                .find(|f| f.id == id)
                .unwrap()
                .name
                .clone()
        };
        assert_eq!(name("f-old"), "Hyperbox outgoing", "lost {lost}");
        assert_eq!(name("f-person"), "Hushbox outgoing", "lost {lost}");
        drop(state);
        assert_eq!(hidden_folders(&fake), ["f-old"], "lost {lost}");
        assert_eq!(count(&fake, "/left-1/permanentDelete"), 1, "lost {lost}");
        assert_eq!(count(&fake, "/send"), 1, "lost {lost}");
        assert_sent_once(&fake, &files);
        assert!(drafts_left(&fake).is_empty(), "lost {lost}");
    }
}

/// The hidden folder of the old name gets the new name at the first folder list of a run, also
/// when no large message is sent; the list does not show it, and later lists look no more.
#[tokio::test]
async fn the_first_folder_list_renames_the_folder_of_the_old_name() {
    let fake = FakeGraphMail::start().await;
    fake.state().folders.push(FakeFolder {
        hidden: true,
        ..FakeFolder::new("f-old", "Hushbox outgoing", None)
    });
    let mail = source(&fake);

    let folders = mail.folders().await.unwrap();
    mail.folders().await.unwrap();

    assert!(folders.iter().all(|f| f.remote_id != "f-old"));
    let state = fake.state();
    let old = state.folders.iter().find(|f| f.id == "f-old").unwrap();
    assert_eq!(old.name, "Hyperbox outgoing");
    let patches = state.seen.iter().filter(|s| s.method == "PATCH").count();
    assert_eq!(patches, 1, "one rename");
    let looks = state
        .seen
        .iter()
        .filter(|s| s.method == "GET" && s.query.contains("includeHiddenFolders"))
        .count();
    assert_eq!(looks, 1, "one look in the run");
}

/// The draft was gone when `send` came (404): Graph did not take it, so the engine tries
/// again (`Server`), and the next try sends once.
#[tokio::test]
async fn a_draft_gone_at_send_is_tried_again_and_sends_once() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let files = files();
    let raw = message(&files);
    fake.state().draft_gone_at_send = true;

    let err = MailSubmission::send(&mail, &raw, None).await.unwrap_err();

    assert!(matches!(err, Error::Server { .. }), "{err:?}");
    assert!(fake.state().sent.is_empty());
    fake.take_seen();

    MailSubmission::send(&mail, &raw, None).await.unwrap();

    assert_sent_once(&fake, &files);
    assert!(drafts_left(&fake).is_empty());
}

/// Outlook keeps only a part of a range: the next `PUT` starts where `nextExpectedRanges`
/// says, and the file arrives whole.
#[tokio::test]
async fn an_upload_goes_on_from_the_next_expected_range() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let files = files();
    fake.state().short_puts = 1;

    MailSubmission::send(&mail, &message(&files), None)
        .await
        .unwrap();

    // A PUT that started at the end of the short range would get 416 and fail the send.
    assert_eq!(fake.state().short_puts, 0, "one PUT was kept short");
    assert_sent_once(&fake, &files);
}

/// A message as the composer writes it (`hyperbox_mime::build`), with one large file.
fn composed(file: DraftAttachment) -> Vec<u8> {
    let draft = Draft {
        from: Some(Address {
            name: Some("Lina".into()),
            email: "lina@example.com".into(),
        }),
        to: vec![Address {
            name: None,
            email: "sam@example.com".into(),
        }],
        subject: "The export".into(),
        text: "Here it is.".into(),
        attachments: vec![file],
        ..Draft::default()
    };
    hyperbox_mime::build(&draft, 1_794_304_800, "hb-247-1@example.com").unwrap()
}

/// The one attachment the draft got, sent once.
fn sent_attachment(fake: &FakeGraphMail) -> FakeAttachment {
    assert_eq!(count(fake, "/send"), 1);
    let sent = in_folder(fake, SENT);
    assert_eq!(sent.len(), 1);
    let state = fake.state();
    let added = &state.attachments[&sent[0]];
    assert_eq!(added.len(), 1, "{added:?}");
    added[0].clone()
}

/// A 5 MB CSV with LF line ends: the composer writes it quoted-printable. It goes out once,
/// through an upload session, with its bytes.
#[tokio::test]
async fn a_large_text_file_from_the_composer_goes_out_with_its_bytes() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let mut csv = Vec::new();
    for row in 0..200_000 {
        csv.extend_from_slice(format!("{row},caf\u{e9} {row},{}\n", row * 7).as_bytes());
    }
    assert!(csv.len() > 5_000_000, "{}", csv.len());
    let raw = composed(DraftAttachment {
        name: "export.csv".into(),
        mime_type: "text/csv".into(),
        data: csv.clone(),
        content_id: None,
    });
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("quoted-printable"), "the composer's encoding");

    MailSubmission::send(&mail, &raw, None).await.unwrap();

    let file = sent_attachment(&fake);
    assert_eq!(file.name, "export.csv");
    assert!(
        file.content_type.starts_with("text/csv"),
        "{}",
        file.content_type
    );
    assert!(file.uploaded);
    assert!(file.bytes == csv, "the same bytes");
    assert!(drafts_left(&fake).is_empty());
}

/// A forwarded mail of 4.5 MB (`message/rfc822`, as the composer writes it): one file of type
/// `message/rfc822` with the mail's bytes.
#[tokio::test]
async fn a_large_forwarded_mail_goes_out_with_its_bytes() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let forwarded = format!(
        "From: Omar <omar@example.org>\r\n\
To: Lina <lina@example.com>\r\n\
Subject: Scans\r\n\
Message-ID: <scans@example.org>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"scans\"\r\n\
\r\n\
--scans\r\n\
Content-Type: text/plain\r\n\
\r\n\
The scans.\r\n\
--scans\r\n\
Content-Type: application/pdf; name=\"scans.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{}\r\n\
--scans--\r\n",
        base64_lines(&bytes(3_400_000, 9))
    )
    .into_bytes();
    assert!(forwarded.len() > 4_500_000, "{}", forwarded.len());
    let raw = composed(DraftAttachment {
        name: "Scans.eml".into(),
        mime_type: "message/rfc822".into(),
        data: forwarded.clone(),
        content_id: None,
    });

    MailSubmission::send(&mail, &raw, None).await.unwrap();

    let file = sent_attachment(&fake);
    assert_eq!(file.name, "Scans.eml");
    assert_eq!(file.content_type, "message/rfc822");
    assert!(file.uploaded);
    assert!(file.bytes == forwarded, "the same bytes");
    assert!(drafts_left(&fake).is_empty());
}
