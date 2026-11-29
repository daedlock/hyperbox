//! The attachment cache records (contract v11): use order, eviction, records that go with
//! their Message and Account, and the files to download ahead.

use hyperbox_core::contract::Error;
use hyperbox_core::contract::store::{CachedFile, CachedKind};

use super::*;

fn file(message: MessageId, part: &str, kind: CachedKind, size: u64) -> CachedFile {
    let suffix = if kind == CachedKind::File { "f" } else { "t" };
    CachedFile {
        message,
        part: part.into(),
        kind,
        path: format!("{}-{part}/{suffix}", message.0),
        size,
    }
}

fn attachment(part: &str, size: u64, inline: bool) -> AttachmentInfo {
    AttachmentInfo {
        name: format!("file{part}.pdf"),
        mime_type: "application/pdf".into(),
        size,
        part: part.into(),
        inline,
    }
}

fn add(f: &mut Fixture, remote_id: &str, date: i64, attachments: Vec<AttachmentInfo>) -> MessageId {
    let mut meta = message(f.account, remote_id);
    meta.date = date;
    meta.attachments = attachments;
    f.store.upsert_message(&meta, &text("hello")).unwrap()
}

#[test]
fn a_cached_file_reads_back_and_is_marked_used() {
    let mut f = fixture();
    let id = add(&mut f, "a", 100, vec![attachment("2", 10, false)]);
    assert_eq!(
        f.store.cached_file(id, "2", CachedKind::File, 5).unwrap(),
        None
    );
    let cached = file(id, "2", CachedKind::File, 10);
    f.store.add_cached_file(&cached, 5).unwrap();
    assert_eq!(
        f.store.cached_file(id, "2", CachedKind::File, 6).unwrap(),
        Some(cached.clone())
    );
    // The thumbnail is its own record.
    assert_eq!(
        f.store
            .cached_file(id, "2", CachedKind::Thumbnail, 6)
            .unwrap(),
        None
    );
    f.store
        .forget_cached_file(id, "2", CachedKind::File)
        .unwrap();
    assert_eq!(
        f.store.cached_file(id, "2", CachedKind::File, 7).unwrap(),
        None
    );
    assert!(f.store.cached_paths().unwrap().is_empty());
}

#[test]
fn a_full_cache_forgets_the_least_recently_used_files_first() {
    let mut f = fixture();
    let a = add(&mut f, "a", 100, vec![attachment("2", 40, false)]);
    let b = add(&mut f, "b", 100, vec![attachment("2", 40, false)]);
    let c = add(&mut f, "c", 100, vec![attachment("2", 40, false)]);
    f.store
        .add_cached_file(&file(a, "2", CachedKind::File, 40), 1)
        .unwrap();
    f.store
        .add_cached_file(&file(b, "2", CachedKind::File, 40), 2)
        .unwrap();
    f.store
        .add_cached_file(&file(c, "2", CachedKind::File, 40), 3)
        .unwrap();
    // `a` is used again: `b` is now the oldest.
    f.store.cached_file(a, "2", CachedKind::File, 4).unwrap();

    let gone = f.store.evict_cached_files(80, (c, "2")).unwrap();
    assert_eq!(gone, vec![file(b, "2", CachedKind::File, 0).path]);
    assert!(
        f.store
            .cached_file(b, "2", CachedKind::File, 5)
            .unwrap()
            .is_none()
    );
    assert!(
        f.store
            .cached_file(a, "2", CachedKind::File, 5)
            .unwrap()
            .is_some()
    );

    // The file just written stays, even when it alone is over the cap.
    let gone = f.store.evict_cached_files(10, (c, "2")).unwrap();
    assert_eq!(gone, vec![file(a, "2", CachedKind::File, 0).path]);
    assert_eq!(
        f.store.cached_paths().unwrap(),
        vec![file(c, "2", CachedKind::File, 0).path]
    );
}

#[test]
fn records_go_with_their_message_and_account() {
    let mut f = fixture();
    let a = add(&mut f, "a", 100, vec![attachment("2", 10, false)]);
    let b = add(&mut f, "b", 100, vec![attachment("2", 10, false)]);
    f.store
        .add_cached_file(&file(a, "2", CachedKind::File, 10), 1)
        .unwrap();
    f.store
        .add_cached_file(&file(a, "2", CachedKind::Thumbnail, 1), 1)
        .unwrap();
    f.store
        .add_cached_file(&file(b, "2", CachedKind::File, 10), 1)
        .unwrap();

    f.store.delete_message(f.account, "a").unwrap();
    assert_eq!(
        f.store.cached_paths().unwrap(),
        vec![file(b, "2", CachedKind::File, 0).path]
    );
    // A file that arrives after its Message is gone is refused; the caller deletes it.
    assert!(matches!(
        f.store
            .add_cached_file(&file(a, "2", CachedKind::File, 10), 2),
        Err(Error::NotFound(_))
    ));

    f.store.remove_account(f.account).unwrap();
    assert!(f.store.cached_paths().unwrap().is_empty());
}

#[test]
fn files_to_download_ahead_are_small_recent_and_not_cached() {
    let mut f = fixture();
    let old = add(&mut f, "old", 100, vec![attachment("2", 10, false)]);
    let new = add(
        &mut f,
        "new",
        900,
        vec![
            attachment("2", 10, false),
            attachment("3", 5_000_001, false),
            attachment("4", 10, true),
            attachment("5", 5_000_000, false),
        ],
    );
    let mid = add(&mut f, "mid", 500, vec![attachment("2", 10, false)]);
    f.store
        .add_cached_file(&file(mid, "2", CachedKind::File, 10), 1)
        .unwrap();
    // A thumbnail alone does not count as the file.
    f.store
        .add_cached_file(&file(new, "5", CachedKind::Thumbnail, 1), 1)
        .unwrap();

    let found = f
        .store
        .uncached_attachments(f.account, 200, 5_000_000, 10)
        .unwrap();
    let found: Vec<(MessageId, String)> = found.into_iter().map(|(m, a)| (m, a.part)).collect();
    assert_eq!(found, vec![(new, "2".into()), (new, "5".into())]);

    let found = f
        .store
        .uncached_attachments(f.account, 0, 5_000_000, 3)
        .unwrap();
    let found: Vec<(MessageId, String)> = found.into_iter().map(|(m, a)| (m, a.part)).collect();
    assert_eq!(
        found,
        vec![(new, "2".into()), (new, "5".into()), (old, "2".into())]
    );
}
