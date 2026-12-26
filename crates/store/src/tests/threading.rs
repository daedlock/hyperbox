//! Threading (docs/adr/0006): provider threads, references both ways, merges, out-of-order
//! arrival.

use super::*;

fn gmail(f: &Fixture, remote_id: &str, provider_thread: &str) -> MessageMeta {
    MessageMeta {
        provider_thread: Some(provider_thread.into()),
        ..message(f.account, remote_id)
    }
}

/// The remote ids of every Thread, each sorted, the Threads sorted.
fn threads(f: &Fixture) -> Vec<Vec<String>> {
    let mut all: Vec<Vec<String>> = f
        .rows(&Query::default())
        .iter()
        .map(|row| {
            let mut ids: Vec<String> = f
                .store
                .thread(row.id)
                .unwrap()
                .into_iter()
                .map(|(m, _)| m.remote_id)
                .collect();
            ids.sort();
            ids
        })
        .collect();
    all.sort();
    all
}

fn groups(groups: &[&[&str]]) -> Vec<Vec<String>> {
    groups
        .iter()
        .map(|g| g.iter().map(|s| s.to_string()).collect())
        .collect()
}

#[test]
fn a_provider_thread_groups_messages() {
    let mut f = fixture();
    let a = gmail(&f, "a", "t1");
    let b = gmail(&f, "b", "t1");
    let c = gmail(&f, "c", "t2");
    f.add(&a);
    f.add(&b);
    f.add(&c);
    assert_eq!(threads(&f), groups(&[&["a", "b"], &["c"]]));
}

#[test]
fn a_provider_thread_wins_over_references() {
    let mut f = fixture();
    let a = gmail(&f, "a", "t1");
    let b = MessageMeta {
        provider_thread: Some("t2".into()),
        ..reply(f.account, "b", "a")
    };
    f.add(&a);
    f.add(&b);
    assert_eq!(threads(&f), groups(&[&["a"], &["b"]]));
}

#[test]
fn in_reply_to_joins_the_parent() {
    let mut f = fixture();
    f.add(&message(f.account, "a"));
    let mut b = message(f.account, "b");
    b.in_reply_to = Some(mid("a"));
    f.add(&b);
    assert_eq!(threads(&f), groups(&[&["a", "b"]]));
}

#[test]
fn references_join_an_ancestor() {
    let mut f = fixture();
    f.add(&message(f.account, "a"));
    let mut c = message(f.account, "c");
    c.references = vec![mid("a"), mid("b")];
    f.add(&c);
    assert_eq!(threads(&f), groups(&[&["a", "c"]]));
}

#[test]
fn a_parent_that_arrives_late_joins_its_reply() {
    let mut f = fixture();
    f.add(&reply(f.account, "b", "a"));
    let thread = f.thread_of("b");
    f.add(&message(f.account, "a"));
    assert_eq!(threads(&f), groups(&[&["a", "b"]]));
    assert_eq!(f.thread_of("a"), thread);
}

#[test]
fn a_chain_that_arrives_backwards_ends_in_one_thread() {
    let mut f = fixture();
    // c answers b, b answers a; each names only its parent. They arrive c, a, b.
    f.add(&reply(f.account, "c", "b"));
    f.add(&message(f.account, "a"));
    assert_eq!(threads(&f), groups(&[&["a"], &["c"]]));
    f.add(&reply(f.account, "b", "a"));
    assert_eq!(threads(&f), groups(&[&["a", "b", "c"]]));
    assert_eq!(f.thread_count(), 1);
}

#[test]
fn one_message_merges_two_threads_into_the_oldest() {
    let mut f = fixture();
    f.add(&message(f.account, "a"));
    f.add(&message(f.account, "b"));
    let (ta, tb) = (f.thread_of("a"), f.thread_of("b"));
    assert!(ta < tb);

    let mut c = reply(f.account, "c", "b");
    c.references = vec![mid("a"), mid("b")];
    c.date = 5_000;
    f.add(&c);

    assert_eq!(threads(&f), groups(&[&["a", "b", "c"]]));
    assert_eq!(f.thread_count(), 1);
    let row = &f.rows(&Query::default())[0];
    assert_eq!((row.id, row.count, row.date), (ta, 3, 5_000));
}

#[test]
fn a_late_parent_joins_all_its_replies() {
    let mut f = fixture();
    f.add(&reply(f.account, "b", "a"));
    let mut c = message(f.account, "c");
    c.in_reply_to = Some(mid("a"));
    c.references = Vec::new();
    c.message_id = Some(mid("c"));
    // b and c both name a, so they already share a Thread.
    f.add(&c);
    assert_eq!(threads(&f), groups(&[&["b", "c"]]));
    f.add(&message(f.account, "a"));
    assert_eq!(threads(&f), groups(&[&["a", "b", "c"]]));
}

#[test]
fn replies_to_a_missing_parent_share_a_thread() {
    let mut f = fixture();
    f.add(&reply(f.account, "b", "a"));
    f.add(&reply(f.account, "c", "a"));
    f.add(&message(f.account, "z"));
    assert_eq!(threads(&f), groups(&[&["b", "c"], &["z"]]));
}

#[test]
fn copies_with_one_message_id_share_a_thread() {
    let mut f = fixture();
    let a = message(f.account, "a");
    let copy = MessageMeta {
        remote_id: "a-copy".into(),
        ..a.clone()
    };
    f.add(&a);
    f.add(&copy);
    assert_eq!(threads(&f), groups(&[&["a", "a-copy"]]));
}

#[test]
fn the_same_subject_alone_does_not_thread() {
    let mut f = fixture();
    let mut a = message(f.account, "a");
    let mut b = message(f.account, "b");
    a.subject = "Lunch".into();
    b.subject = "Lunch".into();
    f.add(&a);
    f.add(&b);
    assert_eq!(threads(&f), groups(&[&["a"], &["b"]]));
}

#[test]
fn messages_without_ids_stay_alone() {
    let mut f = fixture();
    for id in ["a", "b"] {
        let mut m = message(f.account, id);
        m.message_id = None;
        f.add(&m);
    }
    assert_eq!(threads(&f), groups(&[&["a"], &["b"]]));
}

#[test]
fn empty_ids_and_references_link_nothing() {
    let mut f = fixture();
    for (id, message_id) in [("a", ""), ("b", " "), ("c", "")] {
        let mut m = message(f.account, id);
        m.message_id = Some(message_id.into());
        m.in_reply_to = Some(" ".into());
        m.references = vec![String::new(), "\t".into()];
        f.add(&m);
    }
    assert_eq!(threads(&f), groups(&[&["a"], &["b"], &["c"]]));
    let refs: i64 = f
        .store
        .conn
        .query_row("SELECT count(*) FROM message_refs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(refs, 0);
}

#[test]
fn threads_stay_in_their_account() {
    let mut f = fixture();
    let other = f.store.add_account(&imap_account(2)).unwrap();
    f.add(&message(f.account, "a"));
    f.add(&reply(other, "b", "a"));
    f.add(&MessageMeta {
        provider_thread: Some("t".into()),
        ..message(f.account, "c")
    });
    f.add(&MessageMeta {
        provider_thread: Some("t".into()),
        ..message(other, "d")
    });
    assert_eq!(f.rows(&Query::default()).len(), 4);
    assert_eq!(f.thread_count(), 4);
}

#[test]
fn a_message_saved_again_keeps_its_thread() {
    let mut f = fixture();
    f.add(&message(f.account, "a"));
    f.add(&reply(f.account, "b", "a"));
    let thread = f.thread_of("b");
    // The new copy of b names no parent; Threads never split.
    f.add(&message(f.account, "b"));
    assert_eq!(f.thread_of("b"), thread);
    assert_eq!(threads(&f), groups(&[&["a", "b"]]));
    // A lone Message saved again keeps its Thread id too.
    f.add(&message(f.account, "z"));
    let z = f.thread_of("z");
    f.add(&message(f.account, "z"));
    assert_eq!(f.thread_of("z"), z);
}

#[test]
fn a_message_saved_again_with_a_new_parent_merges() {
    let mut f = fixture();
    f.add(&message(f.account, "a"));
    f.add(&message(f.account, "b"));
    f.add(&reply(f.account, "b", "a"));
    assert_eq!(threads(&f), groups(&[&["a", "b"]]));
    assert_eq!(f.thread_count(), 1);
}

/// The clock of the sender can be ahead: the draft of the answer is then the oldest of the thread.
#[test]
fn a_draft_gives_the_thread_no_title() {
    let mut f = fixture();
    let mut mail = message(f.account, "a");
    mail.subject = "Question about the plan".into();
    mail.date = 2_000;
    f.add(&mail);
    let mut draft = reply(f.account, "draft", "a");
    draft.subject = "Re: Question about the plan".into();
    draft.date = 1_000;
    draft.flags.draft = true;
    f.add(&draft);
    let title = |f: &Fixture| {
        let rows = f.rows(&Query::default());
        assert_eq!(rows.len(), 1);
        rows[0].subject.clone()
    };
    assert_eq!(title(&f), "Question about the plan");

    // Drafts with nothing beside them are all there is.
    f.store.delete_message(f.account, "a").unwrap();
    assert_eq!(title(&f), "Re: Question about the plan");
}
