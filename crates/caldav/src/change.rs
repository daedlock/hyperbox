//! The engine's writes (contract v16b, docs/adr/0016 D6): [`CalendarSource::put`] and
//! [`CalendarSource::delete`] over [`CalDav::put`] and [`CalDav::delete`]. The engine sends the
//! whole object with its iCalendar text; `previous` names the stored copy, whose href and etag
//! guard the write.
//!
//! | Write | The server says | Result |
//! | --- | --- | --- |
//! | create (`previous` without an href and etag) | stored | `Applied` with the server's etag, href and text |
//! | | an object with this UID in this calendar, with the same events as ours | `Applied`: the UID is the client's own, so it is this create's first write (a replay) |
//! | | the same, with other events | `Conflict` with the server's copy: another device changed it after the first write |
//! | | an object with this UID in another calendar | `Rejected`: the event stays in that calendar |
//! | replace | stored | `Applied` |
//! | | a newer copy with the same events as ours | `Applied`: a replay of a write whose answer was lost |
//! | | any other newer copy | `Conflict` with the server's copy |
//! | | gone | `NotFound` |
//! | delete | done, or gone | `Applied` with no revision, or `NotFound` |
//! | | a newer copy | `Conflict` with the server's copy |
//! | | the calendar itself is not there | `Server`: the delete waits. `NotFound` would end it, and the event would stay in a calendar that comes back |
//!
//! Two copies have the same events when their events read the same (`read.rs`): the line ends,
//! the order of lines and the properties a server adds (DTSTAMP, its own) do not count. The
//! engine keeps no href for a delete: a `calendar-query` by UID finds it.
//!
//! [`CalendarSource::put`]: hyperbox_core::contract::calendar::CalendarSource::put
//! [`CalendarSource::delete`]: hyperbox_core::contract::calendar::CalendarSource::delete

use hyperbox_core::contract::calendar::{
    CalendarItem, CalendarObject, WriteResult, Written as Applied,
};
use hyperbox_core::contract::{Error, Result};
use reqwest::Url;

use crate::calendars::SyncSupport;
use crate::read::items;
use crate::sync::Entry;
use crate::{CalDav, Calendar, Deleted, Href, Object, Put, Written, dav, error};

impl CalDav {
    /// Writes `object` to `calendar` (a collection href), over `previous` when it has one.
    pub(crate) async fn put_object(
        &self,
        calendar: &str,
        object: &CalendarObject,
        previous: Option<&CalendarObject>,
    ) -> Result<WriteResult> {
        let ics = object.raw.as_deref().ok_or_else(|| {
            Error::Invalid("Hyperbox has no calendar text to write for this event.".into())
        })?;
        let target = collection(calendar);
        let stored = previous.and_then(|p| {
            let etag = p.revision.as_deref().filter(|e| !e.is_empty())?;
            p.handle
                .starts_with('/')
                .then(|| (Href::new(p.handle.as_str()), etag))
        });
        let put = match &stored {
            Some((href, etag)) => Put::Replace { href, etag },
            None => Put::Create { uid: &object.uid },
        };
        match self.put(&target, put, ics).await? {
            Written::Stored(server) => Ok(WriteResult::Applied(self.applied(&server))),
            Written::AlreadyThere(server) if !self.in_calendar(&target, &server.href)? => {
                Err(Error::Rejected(
                    "This event is already in another calendar of this account.".into(),
                ))
            }
            Written::AlreadyThere(server) | Written::Conflict(server)
                if self.same(&server, ics) =>
            {
                Ok(WriteResult::Applied(self.applied(&server)))
            }
            Written::AlreadyThere(server) | Written::Conflict(server) => {
                Ok(WriteResult::Conflict(Box::new(self.copy(server))))
            }
            Written::Removed => Err(gone()),
        }
    }

    /// Deletes the object `uid` of `calendar` if its etag is still `revision`.
    pub(crate) async fn delete_object(
        &self,
        calendar: &str,
        uid: &str,
        revision: &str,
    ) -> Result<WriteResult> {
        let target = collection(calendar);
        let found = self.find(&target, uid).await.map_err(|e| match e {
            Error::NotFound(_) => error::no_calendar(),
            e => e,
        })?;
        let href = found.ok_or_else(gone)?.href;
        match self.delete(&target, &href, revision).await? {
            Deleted::Done => Ok(WriteResult::Applied(Applied {
                revision: None,
                handle: href.as_str().to_owned(),
                conference: None,
                items: Vec::new(),
                raw: None,
            })),
            Deleted::Conflict(server) => Ok(WriteResult::Conflict(Box::new(self.copy(server)))),
        }
    }

    /// The object whose UID is `uid`, as the server has it now. A `text-match` finds every UID
    /// that holds `uid`, so each one is read back and its UID compared. A server without that
    /// query (iCloud) gets the object named by the UID first, as most clients name it, then
    /// every object of the calendar.
    pub(crate) async fn find(&self, calendar: &Calendar, uid: &str) -> Result<Option<Object>> {
        let collection = dav::same_origin(&self.home, &calendar.href)?;
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:prop-filter name="UID"><c:text-match collation="i;octet">{}</c:text-match></c:prop-filter></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#,
            dav::escape(uid)
        );
        let hrefs = match self.query_hrefs(&collection, body).await? {
            Some(hrefs) => hrefs,
            None => self.named_then_listed(&collection, uid).await?,
        };
        for href in hrefs {
            let url = dav::same_origin(&collection, &href)?;
            let Some(object) = self.read_back(&url).await? else {
                continue;
            };
            if items(&object, &self.me()).is_some_and(|(info, _)| info.uid == uid) {
                return Ok(Some(object));
            }
        }
        Ok(None)
    }

    /// The href that the UID names, then every other object of the collection.
    async fn named_then_listed(&self, collection: &Url, uid: &str) -> Result<Vec<String>> {
        let named = collection
            .join(&crate::write::object_name(uid)?)
            .map_err(|_| error::unreadable())?
            .path()
            .to_owned();
        let listing = self
            .listing(collection)
            .await?
            .ok_or_else(error::unreadable)?;
        let others: Vec<String> = (listing.entries.into_values())
            .filter(|l| matches!(l.entry, Entry::Present(_)))
            .filter(|l| crate::href::key(&l.href) != crate::href::key(&named))
            .map(|l| l.href)
            .collect();
        Ok(std::iter::once(named).chain(others).collect())
    }

    /// Whether `href` is an object of `calendar`.
    fn in_calendar(&self, calendar: &Calendar, href: &Href) -> Result<bool> {
        let collection = dav::same_origin(&self.home, &calendar.href)?;
        let object = dav::same_origin(&collection, href.as_str())?;
        let parent = object.join("./").map_err(|_| error::unreadable())?;
        Ok(crate::href::key(parent.path()) == crate::href::key(collection.path()))
    }

    /// The server's copy as the engine stores it, with its text: the next write starts from
    /// it. Each item takes the object's etag, as a read gives it, so that an edit queued
    /// before the next read is based on this copy.
    pub(crate) fn applied(&self, server: &Object) -> Applied {
        let items = items(server, &self.me())
            .map(|(_, items)| items)
            .unwrap_or_default();
        Applied {
            revision: Some(server.etag.clone()),
            handle: server.href.as_str().to_owned(),
            conference: whole(&items).and_then(|m| m.event.details.conference.clone()),
            items: (items.into_iter())
                .map(|i| (i.key, server.etag.clone()))
                .collect(),
            raw: Some(server.ics.clone()),
        }
    }

    /// Whether the server's copy holds the same events as the text `ours`.
    fn same(&self, server: &Object, ours: &str) -> bool {
        if lines(&server.ics) == lines(ours) {
            return true;
        }
        let mine = Object {
            ics: ours.to_owned(),
            ..server.clone()
        };
        let me = &self.me();
        match (items(server, me), items(&mine, me)) {
            (Some((a, x)), Some((b, y))) => a.uid == b.uid && x == y,
            _ => false,
        }
    }

    /// The server's copy as a [`CalendarObject`]: its text, and its events when this crate
    /// reads them.
    fn copy(&self, server: Object) -> CalendarObject {
        let read = items(&server, &self.me());
        let Object { href, etag, ics } = server;
        let (uid, (master, overrides)) = match read {
            Some((info, items)) => (
                info.uid,
                items
                    .into_iter()
                    .partition::<Vec<_>, _>(|i| i.key.recurrence_id.is_none()),
            ),
            None => (String::new(), (Vec::new(), Vec::new())),
        };
        CalendarObject {
            uid,
            revision: Some(etag),
            handle: href.as_str().to_owned(),
            raw: Some(ics),
            master: master.into_iter().next(),
            overrides,
        }
    }
}

/// The collection the engine names by its href.
pub(crate) fn collection(href: &str) -> Calendar {
    Calendar {
        href: href.to_owned(),
        name: String::new(),
        color: None,
        writable: true,
        sync: SyncSupport {
            collection: false,
            ctag: false,
        },
    }
}

fn whole(items: &[CalendarItem]) -> Option<&CalendarItem> {
    items.iter().find(|i| i.key.recurrence_id.is_none())
}

/// The text's lines, with LF or CRLF ends (a multiget read-back can turn CRLF into LF).
fn lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect()
}

fn gone() -> Error {
    Error::NotFound("This event was deleted on another device.".into())
}
