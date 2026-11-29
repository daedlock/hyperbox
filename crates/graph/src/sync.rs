//! The read sync of one calendar: `calendarView/delta` (docs/adr/0016 D5, "Graph is a windowed
//! backend").
//!
//! A delta round is bound to the window of its first request: Graph encodes `startDateTime`
//! and `endDateTime` in every link it sends. So the cursor holds the window and the delta link
//! together, and a run for another window starts a new round ([`Coverage::Window`]).
//!
//! - Pages follow `@odata.nextLink`; the `@odata.deltaLink` comes with the last page only, and
//!   only then does the run give a [`Cursor`]. Any error ends the run without one: a run cut
//!   between pages leaves the caller's old cursor, and the next run starts the round again.
//! - A page over the size limit is asked for again with half the events, down to 10; a page
//!   still over the limit is `Rejected` (the same request gives the same page, so a retry
//!   cannot help).
//! - Graph sends instances (single events, occurrences, exceptions), never series masters. The
//!   run GETs the master of a series once per run when an instance of it comes or goes (a
//!   removed occurrence changes the master's `cancelledOccurrences`). A master is reported
//!   removed only when Graph answers 404 for it, never because its instances left the window
//!   (a series with occurrences outside the window, an edit that replaces the occurrences
//!   across pages). A master Graph refuses (403: a private item in a shared calendar) is left
//!   out, and its instances stay server instances.
//! - `@removed` carries only an id, and Graph also sends it for events *outside* the window
//!   (added, changed or deleted there). The run reports a removal only for an id the caller
//!   holds inside the window, or one this run gave as live: never a blind delete.
//! - An expired delta link (`syncStateNotFound`, or 410 with `Location`) is `CursorExpired`.
//! - A link that leaves Graph's root is never followed (Evolution's M365 backend checks the
//!   same: the token would go with it).

use std::collections::{BTreeSet, HashMap, HashSet};

use jiff::Timestamp;
use reqwest::{StatusCode, Url};
use serde_json::Value;

use crate::Graph;
use crate::api::{self, PAGE_SIZE, Request};
use crate::error::{self, Asked, Result};
use crate::event::{Event, Span};
use hyperbox_core::contract;

/// Pages of one run before Graph is called broken.
const MAX_PAGES: usize = 10_000;
/// The fields of a series master. `cancelledOccurrences` and `exceptionOccurrences` come only
/// when asked for by name.
const MASTER_SELECT: &str = "id,changeKey,iCalUId,type,subject,body,start,end,isAllDay,\
isCancelled,isOrganizer,location,organizer,attendees,responseStatus,showAs,sensitivity,webLink,\
isOnlineMeeting,onlineMeetingProvider,onlineMeeting,recurrence,originalStartTimeZone,\
originalEndTimeZone,seriesMasterId,originalStart,cancelledOccurrences,transactionId";
const MASTER_EXPAND: &str = "exceptionOccurrences($select=id)";
const CURSOR_TAG: &str = "graph1";

/// Where the next run starts: the window and Graph's delta link. Opaque to the caller, who
/// saves it with the last page only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor(pub String);

impl Cursor {
    fn new(window: &Span, link: &Url) -> Self {
        Self(format!(
            "{CURSOR_TAG} {} {} {link}",
            window.start, window.end
        ))
    }

    /// The window and the link. `None` for a cursor this crate did not make, or whose link
    /// left Graph's root (a stored value is not trusted with the token).
    fn read(&self) -> Option<(Span, Url)> {
        let mut parts = self.0.split(' ');
        if parts.next()? != CURSOR_TAG {
            return None;
        }
        let start: Timestamp = parts.next()?.parse().ok()?;
        let end: Timestamp = parts.next()?.parse().ok()?;
        let link = api::delta_link(parts.next()?)?;
        parts
            .next()
            .is_none()
            .then_some((Span { start, end }, link))
    }
}

/// What a run covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// A new round: every live instance in the window is in the run's pages; the caller sweeps
    /// what the run did not give, after the last page only.
    Window,
    /// The changes since the cursor: apply only.
    Delta,
}

/// One page. An id is in one list only: the last thing Graph said of it in the page.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Instances: single events, occurrences, exceptions.
    pub events: Vec<Event>,
    /// The masters of series whose instances came or went in this page.
    pub masters: Vec<Event>,
    /// Ids the server removed: instances inside the window, and masters Graph answered 404
    /// for.
    pub removed: Vec<String>,
    /// On the last page only: save it in the same transaction as this page.
    pub cursor: Option<Cursor>,
}

/// What the caller holds of one instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// Its UTC span.
    pub span: Span,
    /// Its series master, for an occurrence or an exception.
    pub series: Option<String>,
}

/// One run of the read sync, page by page.
pub struct Run<'a> {
    graph: &'a Graph,
    calendar: String,
    window: Span,
    coverage: Coverage,
    known: &'a HashMap<String, Known>,
    /// `None` after the last page and after an error.
    next: Option<Url>,
    links: HashSet<String>,
    pages: usize,
    /// Events per page; halved after a page over the limit.
    page_size: u32,
    /// Instances this run gave as live (inside the window), with their series.
    live: HashMap<String, Option<String>>,
    /// Series whose master this run asked for.
    masters: HashSet<String>,
}

/// What a GET of a master gave.
enum Master {
    Found(Box<Event>),
    /// 404: the series is gone.
    Gone,
    /// 403: Graph does not give this item to the person.
    Hidden,
}

impl Graph {
    /// The run that syncs `calendar` for `window`. `cursor`: the last run's, when it finished;
    /// a cursor for another window starts a new round. `known`: the caller's instances of this
    /// calendar by id; a removal is reported only for one inside the window, and a removed
    /// occurrence makes the run read its series' master again.
    pub fn changes<'a>(
        &'a self,
        calendar: &str,
        window: Span,
        cursor: Option<&Cursor>,
        known: &'a HashMap<String, Known>,
    ) -> Result<Run<'a>> {
        if window.start >= window.end {
            return Err(contract::Error::Invalid("the sync window is empty".into()));
        }
        let (coverage, next) = match cursor.and_then(Cursor::read) {
            Some((was, link)) if was == window => (Coverage::Delta, link),
            _ => {
                let mut url = self
                    .api
                    .url(&["me", "calendars", calendar, "calendarView", "delta"]);
                url.query_pairs_mut()
                    .append_pair("startDateTime", &window.start.to_string())
                    .append_pair("endDateTime", &window.end.to_string());
                (Coverage::Window, url)
            }
        };
        Ok(Run {
            graph: self,
            calendar: calendar.into(),
            window,
            coverage,
            known,
            next: Some(next),
            links: HashSet::new(),
            pages: 0,
            page_size: PAGE_SIZE,
            live: HashMap::new(),
            masters: HashSet::new(),
        })
    }

    /// One event of `calendar` by id, with a master's recurrence, cancelled occurrences and
    /// exceptions; `None` when it is gone. The path names the calendar, so an event of a
    /// calendar another person shared is found too.
    pub async fn event(&self, calendar: &str, id: &str) -> Result<Option<Event>> {
        let request = self.event_request(calendar, id);
        match self.api.json(&request).await {
            Ok(value) => serde_json::from_value(value)
                .map(Some)
                .map_err(|_| error::unreadable()),
            Err(contract::Error::NotFound(_)) => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub(crate) fn event_request(&self, calendar: &str, id: &str) -> Request {
        let mut url = self.api.url(&["me", "calendars", calendar, "events", id]);
        url.query_pairs_mut()
            .append_pair("$select", MASTER_SELECT)
            .append_pair("$expand", MASTER_EXPAND);
        Request::get(url, Asked::Item)
    }

    async fn master(&self, calendar: &str, id: &str) -> Result<Master> {
        let request = self.event_request(calendar, id);
        let answer = self.api.send(&request).await?;
        if answer.is_success() {
            let event = serde_json::from_slice(&answer.body).map_err(|_| error::unreadable())?;
            return Ok(Master::Found(Box::new(event)));
        }
        match answer.status {
            StatusCode::NOT_FOUND if answer.busy.is_none() => Ok(Master::Gone),
            StatusCode::FORBIDDEN => Ok(Master::Hidden),
            _ => Err(self.api.failure(&answer, Asked::Item).await),
        }
    }
}

/// What Graph said last of one id in a page.
enum Said {
    Live(Box<Event>),
    Removed,
}

impl Run<'_> {
    pub fn coverage(&self) -> Coverage {
        self.coverage
    }

    /// The next page; `None` after the last one.
    pub async fn next(&mut self) -> Result<Option<Page>> {
        let Some(url) = self.next.take() else {
            return Ok(None);
        };
        // An error leaves `next` empty: the run ends without a cursor.
        self.page(url).await.map(Some)
    }

    async fn page(&mut self, url: Url) -> Result<Page> {
        self.pages += 1;
        if self.pages > MAX_PAGES {
            return Err(error::link_loop());
        }
        let body = self.graph.api.delta_body(&url, &mut self.page_size).await?;
        let next = body.get("@odata.nextLink").and_then(Value::as_str);
        let delta = body.get("@odata.deltaLink").and_then(Value::as_str);
        let (next, cursor) = match (next, delta) {
            (Some(next), None) => {
                let url = api::delta_link(next).ok_or_else(error::foreign_link)?;
                if !self.links.insert(url.to_string()) {
                    return Err(error::link_loop());
                }
                (Some(url), None)
            }
            (None, Some(delta)) => {
                let url = api::delta_link(delta).ok_or_else(error::foreign_link)?;
                (None, Some(Cursor::new(&self.window, &url)))
            }
            _ => return Err(error::unreadable()),
        };
        let mut said: Vec<(String, Said)> = Vec::new();
        let items = body.get("value").and_then(Value::as_array);
        for item in items.ok_or_else(error::unreadable)? {
            let entry = if item.get("@removed").is_some() {
                let id = item.get("id").and_then(Value::as_str);
                (id.ok_or_else(error::unreadable)?.to_owned(), Said::Removed)
            } else {
                let event: Event =
                    serde_json::from_value(item.clone()).map_err(|_| error::unreadable())?;
                (event.id.clone(), Said::Live(Box::new(event)))
            };
            said.retain(|(id, _)| *id != entry.0);
            said.push(entry);
        }
        let mut page = Page {
            cursor,
            ..Page::default()
        };
        // Series whose instances came or went in this page, in a stable order.
        let mut touched = BTreeSet::new();
        for (id, what) in said {
            match what {
                Said::Live(event) => {
                    touched.extend(event.series_master_id.clone());
                    self.live.insert(id, event.series_master_id.clone());
                    page.events.push(*event);
                }
                Said::Removed => {
                    let known = self.known.get(&id);
                    let ours = self.live.remove(&id);
                    touched.extend(ours.clone().flatten());
                    touched.extend(known.and_then(|k| k.series.clone()));
                    let inside =
                        ours.is_some() || known.is_some_and(|k| k.span.overlaps(&self.window));
                    if inside {
                        page.removed.push(id);
                    }
                }
            }
        }
        for series in touched {
            if !self.masters.insert(series.clone()) {
                continue;
            }
            match self.graph.master(&self.calendar, &series).await? {
                Master::Found(master) => page.masters.push(*master),
                Master::Gone => page.removed.push(series),
                Master::Hidden => {}
            }
        }
        self.next = next;
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> Span {
        Span {
            start: "2025-11-18T00:00:00Z".parse().unwrap(),
            end: "2028-11-18T00:00:00Z".parse().unwrap(),
        }
    }

    #[test]
    fn a_cursor_keeps_its_window_and_refuses_a_link_off_graph() {
        let link =
            Url::parse("https://graph.microsoft.com/v1.0/me/calendarView/delta?$deltatoken=x")
                .unwrap();
        let cursor = Cursor::new(&window(), &link);
        assert_eq!(cursor.read(), Some((window(), link)));
        let moved = Cursor(cursor.0.replace("graph.microsoft.com", "graph.example.com"));
        assert_eq!(moved.read(), None);
        assert_eq!(Cursor("graph1 nonsense".into()).read(), None);
        assert_eq!(Cursor(format!("{} extra", cursor.0)).read(), None);
    }
}
