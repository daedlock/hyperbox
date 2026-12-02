//! Server copies of local drafts (`mirror_draft`) on the fake Graph mail service: a copy in
//! Drafts from the signed MIME, a new revision that replaces it, a lost answer that makes no
//! second copy, a delete, drafts that Hyperbox did not write (or that Outlook changed), a save
//! cut before the old copy went, a large draft built whole before it shows in Drafts, and the
//! error kinds.
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph_mail::{DRAFTS, FakeGraphMail, TOKEN, TRASH};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::source::{Change, DraftMirror, MailSource};
use hyperbox_graph::{GraphMail, MailboxLimit};

const KEY: &str = "01234567-89ab-4cde-8fab-0123456789ab";
const SECRET: [u8; 32] = [7; 32];

fn source(fake: &FakeGraphMail) -> GraphMail {
    GraphMail::routed(FakeToken::new(TOKEN), &fake.uri(), &MailboxLimit::new()).unwrap()
}

/// The identity the engine gives revision `revision`, after a first try (`attempted`) and with
/// the last confirmed location.
fn mirror(revision: i64, confirmed: Option<(i64, &str)>) -> DraftMirror {
    let mut draft = DraftMirror::new(KEY, revision, SECRET).unwrap();
    draft.attempted = true;
    draft.confirmed = confirmed.map(|(r, l)| (r, l.to_owned()));
    draft
}

/// The bytes the engine sends: the revision header, the MIME, the proof.
fn signed(draft: &DraftMirror, subject: &str, attachment: Option<&[u8]>) -> Vec<u8> {
    let mut raw = format!(
        "{}: {}\r\nFrom: Lina <lina@example.com>\r\nTo: Sam <sam@example.com>\r\n\
         Subject: {subject}\r\nMessage-ID: <{}>\r\nMIME-Version: 1.0\r\n",
        DraftMirror::REVISION_HEADER,
        draft.revision(),
        draft.message_id()
    );
    match attachment {
        None => raw.push_str("Content-Type: text/plain; charset=utf-8\r\n\r\nSee you there.\r\n"),
        Some(bytes) => {
            let lines: Vec<String> = STANDARD
                .encode(bytes)
                .as_bytes()
                .chunks(76)
                .map(|c| String::from_utf8(c.to_vec()).unwrap())
                .collect();
            raw.push_str(&format!(
                "Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\n\
                 Content-Type: text/plain; charset=utf-8\r\n\r\nThe report.\r\n--b1\r\n\
                 Content-Type: application/pdf; name=\"report.pdf\"\r\n\
                 Content-Disposition: attachment; filename=\"report.pdf\"\r\n\
                 Content-Transfer-Encoding: base64\r\n\r\n{}\r\n--b1--\r\n",
                lines.join("\r\n")
            ));
        }
    }
    draft.sign(raw.as_bytes())
}

/// The live items in `folder`: id and subject, by id.
fn items(fake: &FakeGraphMail, folder: &str) -> Vec<(String, String)> {
    fake.state()
        .messages
        .iter()
        .filter(|(_, m)| m.folder == folder && !m.deleted)
        .map(|(id, m)| (id.clone(), m.json["subject"].as_str().unwrap().to_owned()))
        .collect()
}

fn pair(id: &str, subject: &str) -> (String, String) {
    (id.to_owned(), subject.to_owned())
}

#[tokio::test]
async fn a_save_makes_one_copy_in_drafts_and_the_sync_lists_it_at_that_location() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    assert!(mail.connect().await.unwrap().draft_mirror);
    let first = DraftMirror::new(KEY, 1, SECRET).unwrap();
    let raw = signed(&first, "Plans", None);

    let location = mail
        .mirror_draft(&first, Some(&raw))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(items(&fake, DRAFTS), [pair(&location, "Plans")]);
    assert_eq!(fake.state().mime[&location], raw);
    assert_eq!(fake.state().messages[&location].json["isDraft"], true);
    // The engine hides its own copy by (Message-ID, location): the sync gives both.
    let page = mail.folder_page(DRAFTS, None, 10).await.unwrap();
    let listed: Vec<_> = page
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Summary(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].remote_id, location);
    assert!(listed[0].flags.draft);
    let headers = String::from_utf8_lossy(&listed[0].headers);
    assert!(
        headers.contains(&format!("Message-ID: <{}>", first.message_id())),
        "{headers}"
    );
}

#[tokio::test]
async fn a_new_revision_makes_its_copy_then_removes_the_old_one_for_good() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let first = mirror(1, None);
    let old = mail
        .mirror_draft(&first, Some(&signed(&first, "Plans", None)))
        .await
        .unwrap()
        .unwrap();
    fake.take_seen();

    let second = mirror(2, Some((1, &old)));
    let new = mail
        .mirror_draft(&second, Some(&signed(&second, "Plans v2", None)))
        .await
        .unwrap()
        .unwrap();

    assert_ne!(new, old);
    assert_eq!(items(&fake, DRAFTS), [pair(&new, "Plans v2")]);
    assert!(items(&fake, TRASH).is_empty(), "never to Deleted Items");
    let writes: Vec<String> = fake
        .take_seen()
        .into_iter()
        .filter(|s| s.method == "POST")
        .map(|s| s.path)
        .collect();
    assert_eq!(
        writes,
        [
            "/v1.0/me/mailFolders/drafts/messages".to_owned(),
            format!("/v1.0/me/messages/{old}/permanentDelete"),
        ],
        "the new copy first, then the old one"
    );
}

#[tokio::test]
async fn a_retry_after_a_lost_answer_finds_the_copy_and_makes_no_second_one() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let draft = DraftMirror::new(KEY, 1, SECRET).unwrap();
    let raw = signed(&draft, "Plans", None);
    fake.state().lost_writes = 1;

    let lost = mail.mirror_draft(&draft, Some(&raw)).await.unwrap_err();
    assert!(lost.is_transient(), "{lost:?}");
    let made = items(&fake, DRAFTS);
    assert_eq!(made.len(), 1, "Graph made it");
    fake.take_seen();

    let again = mirror(1, None);
    let location = mail
        .mirror_draft(&again, Some(&raw))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(items(&fake, DRAFTS), made);
    assert_eq!(location, made[0].0, "the copy the lost request made");
    assert!(
        fake.take_seen().iter().all(|s| s.method == "GET"),
        "no second create, no delete"
    );
}

#[tokio::test]
async fn a_delete_removes_every_copy_up_to_the_revision() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let first = mirror(1, None);
    let old = mail
        .mirror_draft(&first, Some(&signed(&first, "Plans", None)))
        .await
        .unwrap()
        .unwrap();

    let gone = mirror(2, Some((1, &old)));
    assert_eq!(mail.mirror_draft(&gone, None).await.unwrap(), None);

    assert!(items(&fake, DRAFTS).is_empty());
    assert!(items(&fake, TRASH).is_empty());
    // Nothing left to remove: a second delete changes nothing and succeeds.
    assert_eq!(mail.mirror_draft(&gone, None).await.unwrap(), None);
}

#[tokio::test]
async fn a_newer_copy_is_never_replaced_by_a_late_save() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let newer = mirror(3, None);
    let kept = mail
        .mirror_draft(&newer, Some(&signed(&newer, "Plans v3", None)))
        .await
        .unwrap()
        .unwrap();

    let late = mirror(2, None);
    assert_eq!(
        mail.mirror_draft(&late, Some(&signed(&late, "Plans v2", None)))
            .await
            .unwrap(),
        None
    );
    assert_eq!(items(&fake, DRAFTS), [pair(&kept, "Plans v3")]);
}

/// Drafts with the Message-ID that Hyperbox did not write, or that Outlook changed after
/// Hyperbox wrote them, stay through a new revision and a delete.
#[tokio::test]
async fn a_draft_hyperbox_did_not_write_or_that_outlook_changed_is_never_touched() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    // Another client saved a draft with the same Message-ID and no revision header.
    fake.deliver(DRAFTS, "theirs", "Their draft", "2026-12-01T09:00:00Z");
    fake.state().messages.get_mut("theirs").unwrap().json["internetMessageId"] =
        format!("<{}>", DraftMirror::message_id_of(KEY)).into();
    fake.state().messages.get_mut("theirs").unwrap().json["isDraft"] = true.into();
    // A person's own draft.
    fake.deliver(DRAFTS, "other", "Other draft", "2026-12-01T09:00:00Z");
    let first = mirror(1, None);
    let edited = mail
        .mirror_draft(&first, Some(&signed(&first, "Plans", None)))
        .await
        .unwrap()
        .unwrap();
    fake.edit_draft(&edited, "Plans, edited in Outlook");

    let second = mirror(2, Some((1, &edited)));
    let new = mail
        .mirror_draft(&second, Some(&signed(&second, "Plans v2", None)))
        .await
        .unwrap()
        .unwrap();
    let mut left = items(&fake, DRAFTS);
    left.sort();
    let mut want = vec![
        pair(&new, "Plans v2"),
        pair(&edited, "Plans, edited in Outlook"),
        pair("other", "Other draft"),
        pair("theirs", "Their draft"),
    ];
    want.sort();
    assert_eq!(left, want);

    mail.mirror_draft(&mirror(3, Some((2, &new))), None)
        .await
        .unwrap();
    want.retain(|(id, _)| *id != new);
    let mut left = items(&fake, DRAFTS);
    left.sort();
    assert_eq!(left, want);
}

/// The worst cut: the new copy is made, and the connection drops before the old one goes. The
/// next run keeps the new copy, removes the old one, and makes no third.
#[tokio::test]
async fn a_save_cut_before_the_old_copy_went_is_finished_by_the_next_run() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let first = mirror(1, None);
    let old = mail
        .mirror_draft(&first, Some(&signed(&first, "Plans", None)))
        .await
        .unwrap()
        .unwrap();
    let second = mirror(2, Some((1, &old)));
    let raw = signed(&second, "Plans v2", None);
    fake.state().refused_deletes = 1;

    let cut = mail.mirror_draft(&second, Some(&raw)).await.unwrap_err();
    assert!(cut.is_transient(), "{cut:?}");
    let both = items(&fake, DRAFTS);
    assert_eq!(both.len(), 2, "both copies: nothing lost");
    let made = both.iter().find(|(id, _)| *id != old).unwrap().clone();

    let new = mail
        .mirror_draft(&second, Some(&raw))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(items(&fake, DRAFTS), std::slice::from_ref(&made));
    assert_eq!(new, made.0, "no third copy");
}

/// Graph may keep the `X-` headers of a MIME draft only as internet-header properties.
#[tokio::test]
async fn copies_are_found_by_their_header_properties_too() {
    let fake = FakeGraphMail::start().await;
    fake.state().headers_as_properties = true;
    let mail = source(&fake);
    let first = mirror(1, None);
    let old = mail
        .mirror_draft(&first, Some(&signed(&first, "Plans", None)))
        .await
        .unwrap()
        .unwrap();

    let second = mirror(2, Some((1, &old)));
    let new = mail
        .mirror_draft(&second, Some(&signed(&second, "Plans v2", None)))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(items(&fake, DRAFTS), [pair(&new, "Plans v2")]);
}

/// Over Graph's 4 MB request: built whole in the hidden folder, then copied to Drafts, so
/// Drafts never shows a copy without its attachment.
#[tokio::test]
async fn a_large_draft_shows_in_drafts_only_whole() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let report: Vec<u8> = (0..3_200_000u32).map(|i| (i % 251) as u8).collect();
    let first = mirror(1, None);

    let location = mail
        .mirror_draft(&first, Some(&signed(&first, "Report", Some(&report))))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(items(&fake, DRAFTS), [pair(&location, "Report")]);
    let files = fake.state().attachments[&location].clone();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].bytes, report);
    assert_eq!(files[0].name, "report.pdf");
    let hidden: Vec<String> = fake
        .state()
        .folders
        .iter()
        .filter(|f| f.hidden)
        .map(|f| f.id.clone())
        .collect();
    assert_eq!(hidden.len(), 1);
    assert!(items(&fake, &hidden[0]).is_empty(), "no hidden draft stays");

    // A smaller next revision replaces it.
    let second = mirror(2, Some((1, &location)));
    let new = mail
        .mirror_draft(&second, Some(&signed(&second, "Report v2", None)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(items(&fake, DRAFTS), [pair(&new, "Report v2")]);
}

/// A large save whose hidden draft could not be removed: the copy in Drafts counts, and the
/// leftover goes when the draft is deleted.
#[tokio::test]
async fn a_hidden_draft_that_a_large_save_left_goes_with_the_draft() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let report: Vec<u8> = (0..3_200_000u32).map(|i| (i % 241) as u8).collect();
    let first = mirror(1, None);
    fake.state().refused_deletes = 1;

    let location = mail
        .mirror_draft(&first, Some(&signed(&first, "Report", Some(&report))))
        .await
        .unwrap()
        .unwrap();
    let hidden = fake
        .state()
        .folders
        .iter()
        .find(|f| f.hidden)
        .unwrap()
        .id
        .clone();
    assert_eq!(items(&fake, &hidden).len(), 1);
    assert_eq!(items(&fake, DRAFTS), [pair(&location, "Report")]);

    mail.mirror_draft(&mirror(2, Some((1, &location))), None)
        .await
        .unwrap();
    assert!(items(&fake, DRAFTS).is_empty());
    assert!(items(&fake, &hidden).is_empty());
}

#[tokio::test]
async fn failures_map_to_the_contract_kinds() {
    let fake = FakeGraphMail::start().await;
    let mail = source(&fake);
    let draft = mirror(1, None);
    let raw = signed(&draft, "Plans", None);

    fake.fault(503, Some("2"), None);
    let busy = mail.mirror_draft(&draft, Some(&raw)).await.unwrap_err();
    assert!(
        matches!(
            busy,
            Error::Server {
                retry_after: Some(2),
                ..
            }
        ),
        "{busy:?}"
    );

    // Graph refuses the MIME: never tried again, and nothing is made.
    fake.state().refused_creates = 1;
    let refused = mail.mirror_draft(&draft, Some(&raw)).await.unwrap_err();
    assert!(matches!(refused, Error::Rejected(_)), "{refused:?}");
    assert!(items(&fake, DRAFTS).is_empty());

    let stale = GraphMail::routed(
        FakeToken::rotating(&["stale-1", "stale-2"]),
        &fake.uri(),
        &MailboxLimit::new(),
    )
    .unwrap();
    let auth = stale.mirror_draft(&draft, Some(&raw)).await.unwrap_err();
    assert!(matches!(auth, Error::Auth(_)), "{auth:?}");

    let offline = GraphMail::routed(
        FakeToken::new(TOKEN),
        "http://127.0.0.1:9",
        &MailboxLimit::new(),
    )
    .unwrap();
    let off = offline.mirror_draft(&draft, Some(&raw)).await.unwrap_err();
    assert!(matches!(off, Error::Offline(_)), "{off:?}");
    assert!(items(&fake, DRAFTS).is_empty());
}
