//! Messages saved without their body (contract v8): kept bodies, `set_body`, the search index.

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::MessageBody;
use hyperbox_core::contract::query;

use super::*;

const MISSING: MessageBody = MessageBody {
    smime: None,
    text: None,
    html: None,
    missing: true,
};

fn search(f: &Fixture, words: &str) -> usize {
    f.rows(&query::parse(words).unwrap()).len()
}

fn read(f: &Fixture, remote_id: &str) -> (MessageMeta, MessageBody) {
    f.store
        .thread(f.thread_of(remote_id))
        .unwrap()
        .into_iter()
        .find(|(m, _)| m.remote_id == remote_id)
        .unwrap()
}

#[test]
fn a_summary_reads_back_without_a_body_and_is_listed_as_missing() {
    let mut f = fixture();
    let mut old = message(f.account, "old");
    old.date = 100;
    let mut new = message(f.account, "new");
    new.date = 900;
    let full = message(f.account, "full");
    f.store.upsert_message(&old, &MISSING).unwrap();
    f.store.upsert_message(&new, &MISSING).unwrap();
    f.add_with(&full, "volcano");

    let (_, body) = read(&f, "new");
    assert_eq!(body, MISSING);
    assert_eq!(read(&f, "full").1, text("volcano"));
    let missing = |limit| f.store.missing_bodies(f.account, limit).unwrap();
    assert_eq!(
        missing(10),
        [("new".to_string(), 1234), ("old".to_string(), 1234)],
        "newest first, with sizes"
    );
    assert_eq!(missing(1), [("new".to_string(), 1234)]);
    // A summary is still found by its subject and its people.
    assert_eq!(search(&f, "subject:new"), 1);
    assert_eq!(search(&f, "from:sam"), 3);
}

#[test]
fn set_body_saves_the_body_attachments_and_index() {
    let mut f = fixture();
    f.store
        .upsert_message(&message(f.account, "a"), &MISSING)
        .unwrap();
    assert_eq!(search(&f, "glacier"), 0);
    let row = f.rows(&Query::default())[0].clone();
    assert!(!row.has_attachments);

    f.store
        .set_body(f.account, "a", &[attachment(false)], &text("glacier"))
        .unwrap();

    let (meta, body) = read(&f, "a");
    assert_eq!(body, text("glacier"));
    assert_eq!(meta.attachments, [attachment(false)]);
    assert!(f.rows(&Query::default())[0].has_attachments);
    assert_eq!(search(&f, "glacier"), 1);
    assert_eq!(search(&f, "subject:a"), 1, "the index keeps the headers");
    assert!(f.store.missing_bodies(f.account, 10).unwrap().is_empty());

    // Saved again (a second download): replaced, indexed once.
    f.store
        .set_body(f.account, "a", &[], &text("lagoon"))
        .unwrap();
    assert_eq!(search(&f, "glacier"), 0);
    assert_eq!(search(&f, "lagoon"), 1);
    assert!(read(&f, "a").0.attachments.is_empty());
}

#[test]
fn a_summary_never_replaces_a_stored_body() {
    let mut f = fixture();
    let mut meta = message(f.account, "a");
    meta.attachments = vec![attachment(false)];
    f.add_with(&meta, "volcano");

    // The first sync starts again and brings the Message without its body.
    let mut summary = message(f.account, "a");
    summary.subject = "Renamed".into();
    summary.flags.seen = true;
    f.store.upsert_message(&summary, &MISSING).unwrap();

    let (saved, body) = read(&f, "a");
    assert_eq!(body, text("volcano"));
    assert_eq!(saved.attachments, [attachment(false)]);
    assert_eq!(saved.subject, "Renamed", "the headers are the new ones");
    assert!(saved.flags.seen);
    assert_eq!(search(&f, "volcano"), 1);
    assert!(f.rows(&Query::default())[0].has_attachments);
    assert!(f.store.missing_bodies(f.account, 10).unwrap().is_empty());
}

#[test]
fn set_body_of_a_gone_message_is_not_found_and_a_missing_body_is_refused() {
    let mut f = fixture();
    assert!(matches!(
        f.store.set_body(f.account, "gone", &[], &text("x")),
        Err(Error::NotFound(_))
    ));
    f.store
        .upsert_message(&message(f.account, "a"), &MISSING)
        .unwrap();
    assert!(matches!(
        f.store.set_body(f.account, "a", &[], &MISSING),
        Err(Error::Invalid(_))
    ));
    assert_eq!(read(&f, "a").1, MISSING);
}

#[test]
fn remote_ids_since_leaves_out_older_messages() {
    let mut f = fixture();
    for (id, date) in [("a", 100), ("b", 500), ("c", 900)] {
        let mut m = message(f.account, id);
        m.date = date;
        f.add(&m);
    }
    assert_eq!(
        f.store.remote_ids_since(f.account, 500).unwrap(),
        ["b", "c"]
    );
    assert_eq!(f.store.remote_ids_since(f.account, 0).unwrap().len(), 3);
}

#[test]
fn smime_follows_the_downloaded_body_and_only_the_newest_message() {
    use hyperbox_core::contract::model::Smime;
    let mut f = fixture();
    let first = message(f.account, "first");
    let mut signed = text("Signed");
    signed.smime = Some(Box::new(Smime::Verified(first.from.email.clone())));
    f.store.upsert_message(&first, &MISSING).unwrap();
    f.store.set_body(f.account, "first", &[], &signed).unwrap();
    f.store.upsert_message(&first, &MISSING).unwrap();
    assert_eq!(read(&f, "first").1, signed);
    assert_eq!(f.rows(&query::parse("").unwrap())[0].smime, signed.smime);
    let mut next = reply(f.account, "second", "first");
    next.date = first.date + 1;
    f.add(&next);
    let rows = f.rows(&query::parse("").unwrap());
    assert_eq!(rows.len(), 1);
    assert!(rows[0].smime.is_none());
    assert_eq!(read(&f, "first").1, signed);
}
