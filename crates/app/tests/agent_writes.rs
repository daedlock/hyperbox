//! The writes that agents make (and the UI makes the same way, `hyperbox::commands`), cut off:
//! offline they wait in the queue, a crash right after them keeps both the local change and the
//! queued job, no Message is lost, and the undo steps put every Thread back.

use std::path::Path;
use std::time::Duration;

use hyperbox::commands;
use hyperbox_core::contract::model::{AccountId, FolderRole, ThreadId};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::session::Session;
use hyperbox_core::contract::store::Page;
use hyperbox_demo::{DemoSource, demo_accounts};
use hyperbox_store::SqliteStore;
use hyperbox_sync::{DEFAULT_POLL, EditorDraft, Engine};

const UNDO: Duration = Duration::from_millis(100);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

async fn open(dir: &Path) -> Engine {
    let store = SqliteStore::open(dir.join("mail.sqlite")).unwrap();
    Engine::open(Box::new(store), dir.join("queue.sqlite"), UNDO)
        .await
        .unwrap()
}

/// Every Message of every Thread, by id, with its Folders.
async fn mail(engine: &Engine) -> Vec<(i64, Vec<i64>)> {
    engine
        .read(|store| {
            let page = Page {
                before: None,
                limit: 10_000,
            };
            let mut all = Vec::new();
            for row in store.threads(&Query::default(), page)? {
                for (m, _) in store.thread(row.id)? {
                    all.push((m.id.0, m.folders.iter().map(|f| f.0).collect()));
                }
            }
            all.sort();
            Ok(all)
        })
        .await
        .unwrap()
}

async fn inbox(engine: &Engine, account: AccountId) -> (i64, Vec<ThreadId>) {
    engine
        .read(move |store| {
            let inbox = store
                .folders(account)?
                .into_iter()
                .find(|f| f.role == Some(FolderRole::Inbox))
                .map_or(-1, |f| f.id.0);
            let page = Page {
                before: None,
                limit: 50,
            };
            let rows = store.threads(&Query::unified_inbox(), page)?;
            Ok((inbox, rows.into_iter().map(|r| r.id).collect()))
        })
        .await
        .unwrap()
}

/// Jobs that wait for the server.
fn queued(dir: &Path) -> i64 {
    let db = rusqlite::Connection::open(dir.join("queue.sqlite")).unwrap();
    db.query_row(
        "SELECT count(*) FROM actions WHERE state='queued'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn organize_offline_survives_a_crash_and_undo_puts_every_thread_back() {
    let dir = tempfile::tempdir().unwrap();
    // A synced copy of the first demo Account, then the server goes away for good.
    let (account, before) = {
        let rt = runtime();
        let result = rt.block_on(async {
            let engine = open(dir.path()).await;
            let demo = demo_accounts().remove(0);
            let source = std::sync::Arc::new(DemoSource::new(demo.tone));
            let account = engine.add_account(demo).await.unwrap();
            engine
                .start(account, Session::single(source), DEFAULT_POLL)
                .unwrap();
            for _ in 0..500 {
                if inbox(&engine, account).await.1.len() >= 4 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            (account, mail(&engine).await)
        });
        rt.shutdown_timeout(Duration::from_secs(1));
        result
    };
    assert!(before.len() >= 4);

    // Offline (no loop runs): each write changes the store and waits in the queue; then a crash.
    let (threads, steps) = {
        let rt = runtime();
        let result = rt.block_on(async {
            let engine = open(dir.path()).await;
            let (_, threads) = inbox(&engine, account).await;
            let mut steps = Vec::new();
            steps.extend(commands::archive(&engine, threads[0]).await.unwrap());
            steps.extend(commands::trash(&engine, threads[1]).await.unwrap());
            steps.extend(
                commands::set_starred(&engine, threads[2], true)
                    .await
                    .unwrap(),
            );
            steps.extend(
                commands::set_unread(&engine, threads[3], true)
                    .await
                    .unwrap(),
            );
            (threads, steps)
        });
        // The crash: no settle, no close.
        rt.shutdown_timeout(Duration::ZERO);
        result
    };
    assert!(queued(dir.path()) >= 4, "the writes wait for the server");

    let rt = runtime();
    rt.block_on(async {
        let engine = open(dir.path()).await;
        let after = mail(&engine).await;
        let ids = |list: &[(i64, Vec<i64>)]| list.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        assert_eq!(ids(&after), ids(&before), "no Message is lost");
        let (inbox_id, now) = inbox(&engine, account).await;
        assert!(
            !now.contains(&threads[0]),
            "the archive stays after the restart"
        );
        assert!(
            !now.contains(&threads[1]),
            "the trash stays after the restart"
        );

        commands::undo(&engine, steps).await.unwrap();
        let (_, back) = inbox(&engine, account).await;
        for thread in &threads[..4] {
            assert!(back.contains(thread), "{thread:?} is in the Inbox again");
        }
        let restored = mail(&engine).await;
        assert_eq!(ids(&restored), ids(&before));
        let trashed = engine
            .read({
                let thread = threads[1];
                move |store| store.thread(thread)
            })
            .await
            .unwrap();
        for (m, _) in trashed {
            let sorted = |mut list: Vec<i64>| {
                list.sort_unstable();
                list
            };
            let was = before.iter().find(|(id, _)| *id == m.id.0).unwrap();
            assert_eq!(
                sorted(m.folders.iter().map(|f| f.0).collect()),
                sorted(was.1.clone()),
                "a deleted message is back in its own folders"
            );
        }
        for ((id, folders), (_, was)) in restored.iter().zip(&before) {
            assert_eq!(
                folders.contains(&inbox_id),
                was.contains(&inbox_id),
                "message {id} has its Inbox back as it was"
            );
        }
        let flags = engine
            .read(move |store| {
                Ok(store
                    .thread(threads[2])?
                    .into_iter()
                    .chain(store.thread(threads[3])?)
                    .map(|(m, _)| (m.flags.starred, m.flags.seen))
                    .collect::<Vec<_>>())
            })
            .await
            .unwrap();
        assert!(
            flags.iter().all(|(starred, _)| !starred),
            "the star is undone"
        );
    });
}

fn editor(revision: i64, text: &str) -> EditorDraft {
    EditorDraft {
        key: "0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c11".into(),
        account: AccountId(1),
        revision,
        updated: revision,
        editor: format!(r#"{{"account":1,"kind":"new","text":"{text}","revision":{revision}}}"#),
        summary: format!(
            r#"{{"id":"0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c11","account":1,"subject":"{text}"}}"#
        ),
        content: hyperbox_core::contract::model::Draft {
            subject: text.into(),
            text: text.into(),
            ..Default::default()
        },
    }
}

#[test]
fn an_agents_draft_survives_a_crash_and_its_delete_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let key = editor(1, "").key;
    {
        let rt = runtime();
        rt.block_on(async {
            let engine = open(dir.path()).await;
            engine.add_account(demo_accounts().remove(0)).await.unwrap();
            engine
                .save_editor(editor(1, "Q4 numbers"), None)
                .await
                .unwrap();
        });
        rt.shutdown_timeout(Duration::ZERO);
    }
    let rt = runtime();
    rt.block_on(async {
        let engine = open(dir.path()).await;
        let saved = engine.editor(key.clone(), None).await.unwrap();
        assert!(
            saved.unwrap().contains("Q4 numbers"),
            "the draft survives the crash"
        );
        // delete_draft: the discard, then its undo saves the editor state again.
        let files = engine.discard_editor(key.clone(), 2).await.unwrap();
        assert_eq!(engine.editor(key.clone(), None).await.unwrap(), None);
        engine
            .save_editor(editor(3, "Q4 numbers"), files)
            .await
            .unwrap();
        let back = engine.editor(key.clone(), None).await.unwrap();
        assert!(
            back.unwrap().contains("Q4 numbers"),
            "the undo brings it back"
        );
    });
}
