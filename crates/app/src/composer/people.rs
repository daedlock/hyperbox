//! Keeps the Composer's people (`Contacts`) current. They are read once at start, then again
//! after the mail changes (a sync, a sent Message, an Account change), never on the GUI thread
//! and never for each composition: a read of 100,000 Messages takes about 0.1 s.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cxx_qt::CxxQtThread;
use hyperbox_avatars::{BookAddress, DesktopContacts};
use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{Address, Timestamp};
use hyperbox_core::contract::query::Query;
use hyperbox_core::contract::store::Page;
use hyperbox_store::{Correspondent, correspondents_in, known_by_in};
use hyperbox_sync::{Event, OutboxState};
use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::sleep_until;

use super::qobject;
use crate::compose::Contacts;
use crate::service::Service;

/// After a change, the wait for the rest of its burst (a sync saves its pages one by one).
const SETTLE: Duration = Duration::from_secs(1);
/// The shortest time between two reads while the mail keeps changing.
const GAP: Duration = Duration::from_secs(10);
/// How long the desktop address book is used before it is read again.
const BOOK_LIFE: Duration = Duration::from_secs(10 * 60);
/// The demo reads its people from this many newest Threads.
const DEMO_THREADS: u32 = 2000;

/// Reads the people, gives them to the Composer, and reads them again after each change. A
/// `wake` (a composition opens, the search field takes the focus) reads a change that waits at
/// once, without its settle time. Ends when the Composer is gone.
pub(super) async fn run(
    s: &'static Service,
    qt: CxxQtThread<qobject::Composer>,
    wake: Arc<Notify>,
) {
    let mut events = s.engine.events();
    let mut book = Book::default();
    loop {
        let started = Instant::now();
        let read = load(s, &mut book).await;
        let mut due = match read {
            Ok(contacts) => {
                let contacts = Arc::new(contacts);
                let given = qt.queue(move |mut composer| {
                    composer.as_mut().set_contacts(contacts);
                });
                if given.is_err() {
                    return;
                }
                None
            }
            Err(e) => {
                log::warn!("the people for suggestions did not load: {e}");
                Some(started + GAP)
            }
        };
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    Ok(Event::ThreadsChanged { .. } | Event::Account { .. })
                    | Ok(Event::Outbox { state: OutboxState::Sent, .. })
                    | Err(RecvError::Lagged(_)) => {
                        due.get_or_insert((Instant::now() + SETTLE).max(started + GAP));
                    }
                    Err(RecvError::Closed) => return,
                    Ok(_) => {}
                },
                () = wake.notified(), if due.is_some() => break,
                () = sleep_until(due.unwrap_or_else(Instant::now).into()), if due.is_some() => break,
            }
        }
    }
}

/// The desktop address book as last read, and when.
#[derive(Default)]
struct Book {
    addresses: Arc<Vec<BookAddress>>,
    read: Option<Instant>,
}

/// The people in the store and the address book, ranked, built off the GUI thread.
async fn load(s: &'static Service, book: &mut Book) -> Result<Contacts> {
    let mut own = Vec::new();
    let mut aliases = Vec::new();
    for account in s.accounts() {
        own.push(account.address);
        for identity in account.identities {
            if identity.hosted.is_some() {
                aliases.push(identity.address.email.clone());
            }
            own.push(identity.address.email);
        }
    }
    let now = s.now.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as Timestamp)
    });
    let (mail, known_by) = read_mail(s, own.clone(), aliases, now).await?;
    let mail = s.real_people(mail);
    if book.read.is_none_or(|at| at.elapsed() > BOOK_LIFE) {
        // No Evolution Data Server (or a build without it) is an empty book, not an error.
        let addresses =
            tokio::task::spawn_blocking(|| DesktopContacts.addresses().unwrap_or_default())
                .await
                .unwrap_or_default();
        *book = Book {
            addresses: Arc::new(addresses),
            read: Some(Instant::now()),
        };
    }
    let addresses = Arc::clone(&book.addresses);
    tokio::task::spawn_blocking(move || {
        Contacts::new(&mail, &addresses, &own).with_aliases(known_by)
    })
    .await
    .map_err(|e| hyperbox_core::contract::Error::Storage(format!("a read task stopped: {e}")))
}

/// The people in the mail, and the aliases of those who know the user only by an alias.
type People = (Vec<Correspondent>, HashMap<String, Vec<String>>);

/// Everyone in the store: the read pool's queries on the store file, or in the demo, the
/// Messages of its newest Threads.
async fn read_mail(
    s: &'static Service,
    own: Vec<String>,
    aliases: Vec<String>,
    now: Timestamp,
) -> Result<People> {
    let real = |a: &Address| s.real_person(a.clone()).map(|a| a.email);
    let (own_copy, aliases_copy) = (own.clone(), aliases.clone());
    if let Some(read) = s
        .store_read(move |store| {
            Ok((
                store.correspondents(&own_copy, now)?,
                store.known_by(&own_copy, &aliases_copy, real)?,
            ))
        })
        .await
    {
        return read;
    }
    s.engine
        .read(move |store| {
            let page = Page {
                before: None,
                limit: DEMO_THREADS,
            };
            let mut messages = Vec::new();
            for row in store.threads(&Query::default(), page)? {
                messages.extend(store.thread(row.id)?.into_iter().map(|(meta, _)| meta));
            }
            Ok((
                correspondents_in(&messages, &own, now),
                known_by_in(&messages, &own, &aliases, real),
            ))
        })
        .await
}
