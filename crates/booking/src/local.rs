//! The local copy of the host's booking data (the spec's "Offline" state): event types,
//! schedules, calendars and the first page of each bookings view show from it with no network,
//! and edits apply to it at once and wait in a queue until the service takes them.
//!
//! The copy is one JSON file in the app's data folder, written whole (a temporary file, then a
//! rename), so a crash leaves the old copy or the new one, never half of one. The service is the
//! source of the truth: a refresh replaces the copy and applies the queued edits on top again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hyperbox_core::contract::Error;
use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::error::{Failure, Result};
use crate::model::*;

/// One edit that waits for the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
// A few edits wait at a time: their size does not matter, and a box would change every match.
#[allow(clippy::large_enum_variant)]
pub enum Edit {
    PutEventType {
        #[serde(rename = "eventType")]
        event_type: EventType,
    },
    DeleteEventType {
        id: String,
    },
    PutSchedule {
        schedule: Schedule,
    },
    DeleteSchedule {
        id: String,
    },
    PatchHost {
        patch: HostPatch,
    },
    PutCalendars {
        calendars: Vec<CalendarChoice>,
    },
}

impl Edit {
    /// What the edit is about, for the screens: the event type or schedule id, "host" or
    /// "calendars".
    pub fn target(&self) -> &str {
        match self {
            Edit::PutEventType { event_type } => &event_type.id,
            Edit::DeleteEventType { id } | Edit::DeleteSchedule { id } => id,
            Edit::PutSchedule { schedule } => &schedule.id,
            Edit::PatchHost { .. } => "host",
            Edit::PutCalendars { .. } => "calendars",
        }
    }

    /// This edit says everything the older one said.
    fn replaces(&self, older: &Edit) -> bool {
        use Edit::*;
        self.target() == older.target()
            && matches!(
                (self, older),
                (
                    PutEventType { .. } | DeleteEventType { .. },
                    PutEventType { .. }
                ) | (
                    PutSchedule { .. } | DeleteSchedule { .. },
                    PutSchedule { .. }
                ) | (PutCalendars { .. }, PutCalendars { .. })
            )
    }

    /// The service may take the two edits in one order only: an event type needs its schedule,
    /// and a link must be free.
    fn ordered_with(&self, other: &Edit) -> bool {
        use Edit::*;
        let event = |e: &Edit| {
            matches!(
                e,
                PutEventType { .. }
                    | DeleteEventType { .. }
                    | PutSchedule { .. }
                    | DeleteSchedule { .. }
            )
        };
        event(self) && event(other)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Data {
    pub host: Option<Host>,
    pub connections: Vec<Connection>,
    pub calendars: Vec<CalendarChoice>,
    pub schedules: Vec<Schedule>,
    pub event_types: Vec<EventType>,
    /// The first page of each view, by its name ("upcoming", …).
    pub bookings: BTreeMap<String, Vec<Booking>>,
    pub queue: Vec<Edit>,
    /// The last change the app has seen (`GET /api/v1/changes?since=`).
    pub seq: u64,
    /// The changes feed has been read once: later changes are new to the host.
    pub seen_changes: bool,
    /// When the copy last matched the service (ISO time).
    pub synced_at: Option<String>,
    /// The setup while booking is not on yet; `None` once it is on.
    pub setup: Option<Setup>,
    /// The event types of the last time booking was on: turning it on again brings them back.
    pub kept: Vec<EventType>,
    /// The last calendar that took new bookings: when none does (booking is paused), the screens
    /// name the account that held it.
    pub last_target: Option<CalendarChoice>,
}

/// The setup on this computer until booking is on (booking.md J1): the host's choices, saved
/// as they make them, and what "Turn on" already did on the service. A setup that stopped (a
/// crash, the network) goes on where it stopped and never makes a thing twice: the schedule
/// and the event type keep their ids from the first try, and every call is a put.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Setup {
    /// The step the host is on: 1 the link, 2 the calendars, 3 the hours.
    pub step: u8,
    pub name: String,
    pub slug: String,
    pub email: String,
    /// Every calendar the setup lists (`check_busy` is the host's choice), one `target`.
    pub calendars: Vec<CalendarChoice>,
    /// "Working hours": the hours step, in the zone it names.
    pub schedule: Schedule,
    /// The id of the first event type ("30 min meeting").
    pub event_type_id: String,
    pub done: Progress,
}

/// The steps of "Turn on" that the service already took.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Progress {
    /// The host exists, and its key is in the keyring.
    pub host: bool,
    /// The accounts (ids) whose calendar access the service has.
    pub access: Vec<String>,
    pub calendars: bool,
    pub schedule: bool,
    pub event_types: bool,
}

impl Setup {
    /// The accounts (ids) with a calendar to check or to add bookings to: their access goes to
    /// the service.
    pub fn accounts(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for c in self.calendars.iter().filter(|c| c.check_busy || c.target) {
            if !ids.contains(&c.connection_id) {
                ids.push(c.connection_id.clone());
            }
        }
        ids
    }

    /// The calendars the service gets: the checked ones and the target.
    pub fn chosen(&self) -> Vec<CalendarChoice> {
        self.calendars
            .iter()
            .filter(|c| c.check_busy || c.target)
            .cloned()
            .collect()
    }
}

/// How a drain of the queue ended.
#[derive(Debug, Default)]
pub struct Drained {
    pub sent: usize,
    /// Edits the service refused for good; they are gone from the queue and the copy is read
    /// again at the next refresh.
    pub refused: Vec<(Edit, Failure)>,
    /// The drain stopped here (offline, busy, the key no longer works); the edits stay.
    pub waiting: Option<Failure>,
}

/// A booking change and the booking as it is now (`None` when the service no longer has it).
pub type Seen = (Change, Option<Booking>);

pub struct Local {
    path: Option<PathBuf>,
    /// The demo's fixed "now" (UTC ms); `None` reads the clock.
    now_ms: Option<i64>,
    pub data: Data,
}

impl Local {
    /// A copy that is never written (the demo, tests).
    pub fn memory() -> Self {
        Self {
            path: None,
            now_ms: None,
            data: Data::default(),
        }
    }

    /// The copy decides past and upcoming at this time (the demo's fixed "now").
    pub fn at(mut self, now_ms: Option<i64>) -> Self {
        self.now_ms = now_ms;
        self
    }

    pub fn now(&self) -> jiff::Timestamp {
        self.now_ms
            .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
            .unwrap_or_else(jiff::Timestamp::now)
    }

    /// The copy in `path`. A missing file is an empty copy; an unreadable one is kept beside
    /// as `<name>.bad` and the copy starts empty (the service fills it again).
    pub fn open(path: &Path) -> Self {
        let data = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Data::default()
            }),
            Err(_) => Data::default(),
        };
        Self {
            path: Some(path.to_owned()),
            now_ms: None,
            data,
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec(&self.data).map_err(std::io::Error::other)?;
        let temp = path.with_extension("json.tmp");
        {
            use std::io::Write;
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        std::fs::rename(&temp, path)
    }

    /// Booking is off: the copy and its queue are gone. The event types stay on this computer
    /// for the next time (the Turn off dialog says so).
    pub fn clear(&mut self) {
        let mut kept: Vec<EventType> = std::mem::take(&mut self.data.event_types)
            .into_iter()
            .filter(|e| e.kind == EventKind::Standard)
            .collect();
        if kept.is_empty() {
            kept = std::mem::take(&mut self.data.kept);
        }
        self.data = Data {
            kept,
            ..Data::default()
        };
    }

    /// Booking is on: the setup finished and the copy has the host.
    pub fn is_on(&self) -> bool {
        self.data.host.is_some() && self.data.setup.is_none()
    }

    /// Applies `edit` to the copy at once and queues it. The queue keeps the order in which the
    /// person made the edits, since each was right on top of the ones before it. An older edit of
    /// the same item leaves the queue only when nothing after it can depend on it.
    pub fn edit(&mut self, edit: Edit) {
        apply(&mut self.data, &edit);
        let queue = &mut self.data.queue;
        if let Edit::PatchHost { patch } = &edit
            && let Some(Edit::PatchHost { patch: queued }) = queue
                .iter_mut()
                .find(|e| matches!(e, Edit::PatchHost { .. }))
        {
            merge_patch(queued, patch);
            return;
        }
        if let Some(i) = queue.iter().rposition(|e| edit.replaces(e))
            && !queue[i + 1..].iter().any(|e| e.ordered_with(&edit))
        {
            queue.remove(i);
        }
        queue.push(edit);
    }

    /// Sends the queue in order. A refusal drops that edit and goes on; an error that may
    /// pass (offline, busy, auth) stops and keeps the rest.
    pub async fn drain(&mut self, client: &Client) -> Drained {
        let mut drained = Drained::default();
        while let Some(edit) = self.next_edit() {
            let answer = send(client, &edit).await;
            if !self.finish(&edit, answer, &mut drained) {
                break;
            }
        }
        drained
    }

    /// The edit to send next.
    pub fn next_edit(&self) -> Option<Edit> {
        self.data.queue.first().cloned()
    }

    /// Records the answer to `edit` (sent with [`send`]); false when the drain must stop. A
    /// newer edit of the same item that came while it was sent stays in the queue.
    pub fn finish(
        &mut self,
        edit: &Edit,
        answer: Result<Option<Edit>>,
        drained: &mut Drained,
    ) -> bool {
        let remove = |queue: &mut Vec<Edit>| {
            if let Some(i) = queue.iter().position(|e| e == edit) {
                queue.remove(i);
            }
        };
        match answer {
            Ok(answer) => {
                remove(&mut self.data.queue);
                // A newer local edit of the item wins over the service's answer to the old one.
                let newer = self.data.queue.iter().any(|e| e.target() == edit.target());
                if let Some(answer) = answer.filter(|_| !newer) {
                    apply(&mut self.data, &answer);
                }
                drained.sent += 1;
                true
            }
            Err(failure) if failure.retries() || matches!(failure.error, Error::Auth(_)) => {
                drained.waiting = Some(failure);
                false
            }
            Err(failure) => {
                remove(&mut self.data.queue);
                // A newer edit of the item has the person's last word: only its answer counts.
                if !self.data.queue.iter().any(|e| e.replaces(edit)) {
                    drained.refused.push((edit.clone(), failure));
                }
                true
            }
        }
    }

    /// Reads everything again from the service, then applies the queued edits on top, so a
    /// change that waits still shows.
    pub async fn refresh(&mut self, client: &Client) -> Result<()> {
        let fetched = fetch(client).await?;
        self.adopt(fetched);
        Ok(())
    }

    /// Takes what [`fetch`] read as the copy, with the queued edits on top.
    pub fn adopt(&mut self, fetched: Fetched) {
        let now = self.now();
        let data = &mut self.data;
        data.host = Some(fetched.host);
        data.connections = fetched.connections;
        data.calendars = fetched.calendars;
        data.schedules = fetched.schedules;
        data.event_types = fetched.event_types;
        // Past and canceled are read when the list shows them; keep the last ones.
        for (view, rows) in fetched.bookings {
            data.bookings.insert(view.name().to_owned(), rows);
        }
        for edit in data.queue.clone() {
            apply(data, &edit);
        }
        if let Some(target) = data.calendars.iter().find(|c| c.target) {
            data.last_target = Some(target.clone());
        }
        data.synced_at = Some(now.to_string());
    }

    /// Keeps one page of a view (the bookings list read it from the service).
    pub fn keep_page(&mut self, view: View, bookings: Vec<Booking>) {
        self.data.bookings.insert(view.name().to_owned(), bookings);
    }

    /// The new changes, each with its booking as it is now. The first read after turning
    /// booking on only learns where the feed is: those bookings are not new to the host.
    pub async fn changes(&mut self, client: &Client) -> Result<Vec<Seen>> {
        let read = read_changes(client, self.data.seq).await?;
        Ok(self.adopt_changes(read))
    }

    /// Takes what [`read_changes`] read: the bookings go in their views, and the changes are
    /// new to the host unless this is the first read of the feed.
    pub fn adopt_changes(&mut self, read: ReadChanges) -> Vec<Seen> {
        let first = !self.data.seen_changes;
        self.data.seen_changes = true;
        if read.seq <= self.data.seq && read.seen.is_empty() {
            return Vec::new();
        }
        self.data.seq = self.data.seq.max(read.seq);
        for booking in read.seen.iter().filter_map(|(_, b)| b.clone()) {
            self.put_booking(booking);
        }
        if first { Vec::new() } else { read.seen }
    }

    /// Puts a booking in the cached view it now belongs to, out of every other one.
    pub fn put_booking(&mut self, booking: Booking) {
        let view = view_of(&booking, self.now());
        for (name, rows) in self.data.bookings.iter_mut() {
            rows.retain(|b| b.id != booking.id);
            if name == view.name() {
                rows.push(booking.clone());
            }
        }
        if !self.data.bookings.contains_key(view.name()) {
            self.data
                .bookings
                .insert(view.name().to_owned(), vec![booking]);
        }
        if let Some(rows) = self.data.bookings.get_mut(view.name()) {
            rows.sort_by(|a, b| match view {
                View::Past | View::Canceled => b.start.cmp(&a.start),
                _ => a.start.cmp(&b.start),
            });
        }
    }

    /// A booking from the copy, by id.
    pub fn booking(&self, id: &str) -> Option<&Booking> {
        self.data.bookings.values().flatten().find(|b| b.id == id)
    }
}

/// Where a booking shows in the list.
pub fn view_of(booking: &Booking, now: jiff::Timestamp) -> View {
    match booking.status {
        BookingStatus::Canceled | BookingStatus::Declined => View::Canceled,
        BookingStatus::Pending => View::Pending,
        BookingStatus::Confirmed => {
            let ended = booking
                .end
                .parse::<jiff::Timestamp>()
                .is_ok_and(|end| end <= now);
            if ended { View::Past } else { View::Upcoming }
        }
    }
}

/// The changes after a sequence number, with their bookings, and the number to read from next.
#[derive(Debug, Clone, Default)]
pub struct ReadChanges {
    pub seen: Vec<Seen>,
    pub seq: u64,
}

/// The changes after `since`. A booking that cannot be read now ends the read before its
/// change, so the next read starts there again.
pub async fn read_changes(client: &Client, since: u64) -> Result<ReadChanges> {
    let feed = client.changes(since).await?;
    let mut read = ReadChanges {
        seen: Vec::new(),
        seq: since,
    };
    for change in feed.changes {
        if change.seq <= read.seq {
            continue;
        }
        let booking = if change.kind == ChangeKind::ConnectionError || change.booking_id.is_empty()
        {
            None
        } else {
            match client.booking(&change.booking_id).await {
                Ok(booking) => Some(booking),
                Err(Failure {
                    error: Error::NotFound(_),
                    ..
                }) => None,
                Err(failure) if read.seen.is_empty() => return Err(failure),
                Err(_) => return Ok(read),
            }
        };
        read.seq = change.seq;
        read.seen.push((change, booking));
    }
    read.seq = read.seq.max(feed.seq);
    Ok(read)
}

/// What a refresh read from the service.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub host: Host,
    pub connections: Vec<Connection>,
    pub calendars: Vec<CalendarChoice>,
    pub schedules: Vec<Schedule>,
    pub event_types: Vec<EventType>,
    pub bookings: Vec<(View, Vec<Booking>)>,
}

/// Reads the host's data from the service: the host, the calendar access, the schedules, the
/// event types and the first page of the upcoming and pending bookings.
pub async fn fetch(client: &Client) -> Result<Fetched> {
    let host = client.host().await?;
    let connections = client.connections().await?;
    let calendars = client.calendars().await?;
    let schedules = client.schedules().await?;
    let mut event_types = client.event_types().await?;
    event_types.sort_by_key(|e| e.position);
    let mut bookings = Vec::new();
    for view in [View::Upcoming, View::Pending] {
        let page = client
            .bookings(&BookingQuery {
                view,
                ..Default::default()
            })
            .await?;
        bookings.push((view, page.bookings));
    }
    Ok(Fetched {
        host,
        connections,
        calendars,
        schedules,
        event_types,
        bookings,
    })
}

/// The edit as the service took it (the answer of a put carries the read-only `url`).
pub async fn send(client: &Client, edit: &Edit) -> Result<Option<Edit>> {
    let gone_is_done = |r: Result<()>| match r {
        Err(Failure {
            error: Error::NotFound(_),
            ..
        }) => Ok(None),
        other => other.map(|()| None),
    };
    match edit {
        Edit::PutEventType { event_type } => client
            .put_event_type(event_type)
            .await
            .map(|event_type| Some(Edit::PutEventType { event_type })),
        Edit::DeleteEventType { id } => gone_is_done(client.delete_event_type(id).await),
        Edit::PutSchedule { schedule } => client
            .put_schedule(schedule)
            .await
            .map(|schedule| Some(Edit::PutSchedule { schedule })),
        Edit::DeleteSchedule { id } => gone_is_done(client.delete_schedule(id).await),
        Edit::PatchHost { patch } => {
            let host = client.update_host(patch).await?;
            Ok(Some(Edit::PatchHost {
                patch: HostPatch {
                    slug: Some(host.slug),
                    name: Some(host.name),
                    welcome: Some(host.welcome),
                    avatar_url: Some(host.avatar_url),
                    timezone: Some(host.timezone),
                    email: Some(host.email),
                    brand_color: Some(host.brand_color),
                    notify_email: Some(host.notify_email),
                },
            }))
        }
        Edit::PutCalendars { calendars } => client
            .put_calendars(calendars)
            .await
            .map(|calendars| Some(Edit::PutCalendars { calendars })),
    }
}

fn apply(data: &mut Data, edit: &Edit) {
    match edit {
        Edit::PutEventType { event_type } => {
            let mut event_type = event_type.clone();
            let old = data.event_types.iter().position(|e| e.id == event_type.id);
            if event_type.url.is_empty() {
                // Until the service answers: the link it will have.
                let host = data.host.as_ref().map_or("", |h| h.url.as_str());
                if !host.is_empty() && event_type.kind == EventKind::Standard {
                    event_type.url = format!("{}/{}", host.trim_end_matches('/'), event_type.slug);
                } else if let Some(i) = old {
                    event_type.url = data.event_types[i].url.clone();
                }
            }
            match old {
                Some(i) => data.event_types[i] = event_type,
                None => data.event_types.push(event_type),
            }
            data.event_types.sort_by_key(|e| e.position);
        }
        Edit::DeleteEventType { id } => data.event_types.retain(|e| e.id != *id),
        Edit::PutSchedule { schedule } => {
            match data.schedules.iter_mut().find(|s| s.id == schedule.id) {
                Some(old) => *old = schedule.clone(),
                None => data.schedules.push(schedule.clone()),
            }
        }
        Edit::DeleteSchedule { id } => data.schedules.retain(|s| s.id != *id),
        Edit::PatchHost { patch } => {
            if let Some(host) = &mut data.host {
                if let Some(slug) = &patch.slug
                    && *slug != host.slug
                {
                    if let Some(base) = host.url.rsplit_once('/').map(|(base, _)| base.to_owned()) {
                        host.url = format!("{base}/{slug}");
                    }
                    host.slug = slug.clone();
                }
                set(&mut host.name, &patch.name);
                set(&mut host.welcome, &patch.welcome);
                set(&mut host.avatar_url, &patch.avatar_url);
                set(&mut host.timezone, &patch.timezone);
                set(&mut host.email, &patch.email);
                set(&mut host.brand_color, &patch.brand_color);
                set(&mut host.notify_email, &patch.notify_email);
            }
        }
        Edit::PutCalendars { calendars } => {
            data.calendars = calendars.clone();
            if let Some(target) = calendars.iter().find(|c| c.target) {
                data.last_target = Some(target.clone());
            }
        }
    }
}

fn set<T: Clone>(field: &mut T, value: &Option<T>) {
    if let Some(value) = value {
        *field = value.clone();
    }
}

fn merge_patch(into: &mut HostPatch, from: &HostPatch) {
    macro_rules! take {
        ($($f:ident),*) => { $( if from.$f.is_some() { into.$f = from.$f.clone(); } )* };
    }
    take!(
        slug,
        name,
        welcome,
        avatar_url,
        timezone,
        email,
        brand_color,
        notify_email
    );
}

#[cfg(test)]
mod tests;
