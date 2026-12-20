//! The calendar contract (docs/adr/0011, 0016 D5): the values that providers and the local
//! store share, the event actions of the local queue, and [`CalendarSource`], which a calendar
//! provider implements (Google Calendar in `hyperbox-gmail`; CalDAV and Graph later).
//!
//! Stored values keep the JSON of the first calendar build: old rows still load.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::model::AccountId;
use super::{BoxFuture, Result};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Both representations are half-open. All-day bounds are local YYYY-MM-DD dates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarRange {
    pub start_ms: i64,
    pub end_ms: i64,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum When {
    Timed {
        start: i64,
        end: i64,
        timezone: String,
    },
    AllDay {
        start: String,
        end: String,
    },
}

/// What the account may do with an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The account organizes the event: it can edit and delete it.
    Organizer,
    /// The account is invited: it can answer.
    Guest,
    /// Any other copy (a shared calendar, an unknown stored value): read only.
    #[default]
    #[serde(other)]
    Viewer,
}

/// An answer to an invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rsvp {
    Yes,
    Maybe,
    No,
    #[serde(other)]
    Unanswered,
}

/// A guest's line in the guest list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuestStatus {
    Organizer,
    Yes,
    Maybe,
    No,
    #[default]
    #[serde(other)]
    Unanswered,
}

impl From<Rsvp> for GuestStatus {
    fn from(answer: Rsvp) -> Self {
        match answer {
            Rsvp::Yes => Self::Yes,
            Rsvp::Maybe => Self::Maybe,
            Rsvp::No => Self::No,
            Rsvp::Unanswered => Self::Unanswered,
        }
    }
}

/// Whether an event is one occurrence of a series.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Occurrence {
    /// A single event.
    Single,
    /// One expanded occurrence of a repeating event.
    Instance,
    /// A row stored before providers reported the scope. A refresh replaces it.
    #[default]
    Unknown,
}

// Stored and shown as `recurringInstance`: false, true or null (QML reads all three).
impl Serialize for Occurrence {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::Single => s.serialize_bool(false),
            Self::Instance => s.serialize_bool(true),
            Self::Unknown => s.serialize_none(),
        }
    }
}

impl<'de> Deserialize<'de> for Occurrence {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(match Option::<bool>::deserialize(d)? {
            Some(false) => Self::Single,
            Some(true) => Self::Instance,
            None => Self::Unknown,
        })
    }
}

/// The account's own answer: `None` when the account is not a guest. Stored and shown as
/// `""` for `None`, so old rows and QML keep their values.
mod own_answer {
    use super::Rsvp;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<Rsvp>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(answer) => answer.serialize(s),
            None => s.serialize_str(""),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Rsvp>, D::Error> {
        let text = Option::<String>::deserialize(d)?.unwrap_or_default();
        Ok(match text.as_str() {
            "" => None,
            "yes" => Some(Rsvp::Yes),
            "maybe" => Some(Rsvp::Maybe),
            "no" => Some(Rsvp::No),
            _ => Some(Rsvp::Unanswered),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guest {
    #[serde(default)]
    pub email: String,
    pub name: String,
    pub status: GuestStatus,
    pub is_self: bool,
}

/// Who made an event's video room (contract v15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConferenceKind {
    /// Google Meet: the provider makes it on request (`CalendarCapabilities::conferences`).
    Meet,
    /// A Microsoft Teams meeting: Graph makes it on request, on a calendar that allows it
    /// (contract v16c note).
    Teams,
    /// A room of another service that the provider shows (a Google add-on such as Zoom).
    /// Hyperbox only opens it.
    #[serde(other)]
    Other,
}

/// Where a video room is (contract v15).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomState {
    /// Asked for; the provider has not made it yet.
    Pending,
    /// Made: the link to join.
    Ready(String),
    /// The provider could not make it.
    Failed,
}

/// An event's video room (contract v15; it replaces `joinUrl`, `meetPending`, `meetFailed`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConferenceState {
    pub kind: ConferenceKind,
    pub state: RoomState,
}

impl ConferenceState {
    /// The link to join, once the room is made.
    pub fn url(&self) -> Option<&str> {
        match &self.state {
            RoomState::Ready(url) => Some(url),
            RoomState::Pending | RoomState::Failed => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "stored::Details")]
pub struct Details {
    #[serde(rename = "recurringInstance")]
    pub occurrence: Occurrence,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub series_id: String,
    /// The provider's scheduled start before exceptions, in milliseconds (UTC midnight for dates).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_start_ms: Option<i64>,
    pub own_guest_copy: bool,
    /// The event's page in the provider's own app (v15; stored as `googleEventUrl` before).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub web_url: String,
    /// The provider version of this occurrence: a queued action is based on it (v12b). The
    /// object's own revision is [`ObjectInfo::revision`].
    pub etag: String,
    /// `None`: the event has no video room.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conference: Option<ConferenceState>,
    pub location: String,
    pub notes: String,
    pub role: Role,
    #[serde(with = "own_answer")]
    pub response: Option<Rsvp>,
    pub cancelled: bool,
    pub pending: bool,
    pub guests: Vec<Guest>,
}

/// [`Details`] as every build stored it: the v15 names, and the fields they replace.
mod stored {
    use super::{ConferenceKind, ConferenceState, Guest, Occurrence, Role, RoomState, Rsvp};
    use serde::Deserialize;

    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    pub(super) struct Details {
        #[serde(rename = "recurringInstance")]
        occurrence: Occurrence,
        series_id: String,
        original_start_ms: Option<i64>,
        own_guest_copy: bool,
        #[serde(alias = "googleEventUrl")]
        web_url: String,
        etag: String,
        conference: Option<ConferenceState>,
        // Before v15.
        join_url: String,
        meet_pending: bool,
        meet_failed: bool,
        location: String,
        notes: String,
        role: Role,
        #[serde(with = "super::own_answer")]
        response: Option<Rsvp>,
        cancelled: bool,
        pending: bool,
        guests: Vec<Guest>,
    }

    impl From<Details> for super::Details {
        fn from(d: Details) -> Self {
            let state = if d.meet_failed {
                Some(RoomState::Failed)
            } else if d.meet_pending {
                Some(RoomState::Pending)
            } else {
                (!d.join_url.is_empty()).then(|| RoomState::Ready(d.join_url.clone()))
            };
            // Old rows did not keep who made the room; only Meet was ever made on request.
            let kind =
                if d.meet_failed || d.meet_pending || d.join_url.contains("://meet.google.com/") {
                    ConferenceKind::Meet
                } else {
                    ConferenceKind::Other
                };
            Self {
                occurrence: d.occurrence,
                series_id: d.series_id,
                original_start_ms: d.original_start_ms,
                own_guest_copy: d.own_guest_copy,
                web_url: d.web_url,
                etag: d.etag,
                conference: d
                    .conference
                    .or_else(|| state.map(|state| ConferenceState { kind, state })),
                location: d.location,
                notes: d.notes,
                role: d.role,
                response: d.response,
                cancelled: d.cancelled,
                pending: d.pending,
                guests: d.guests,
            }
        }
    }
}

/// One provider occurrence. Its ID is scoped to the remote calendar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteEvent {
    pub uid: String,
    /// The occurrence's RFC 5545 RECURRENCE-ID, from its original start (contract v12c): a
    /// DATE `YYYYMMDD` when that start is all-day, else a UTC `YYYYMMDDTHHMMSSZ`. It never
    /// follows the current `when`, so a moved occurrence keeps its key. `None` for a single
    /// event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_id: Option<String>,
    pub title: String,
    pub when: When,
    pub details: Details,
}

/// One calendar's sync position (contract v15): opaque, one per calendar. A windowed backend
/// (Google, Graph) encodes its window inside it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CalendarCursor(pub String);

/// An item's key (RFC 5545): the object's uid and, for one occurrence of a series, its
/// RECURRENCE-ID in the form of [`RemoteEvent::recurrence_id`]. `None`: a single event or a
/// master.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemKey {
    pub uid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_id: Option<String>,
}

/// A series' repeat rule as RFC 5545 values (contract v15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Recurrence {
    Rule {
        rrule: Vec<String>,
        rdate: Vec<String>,
        exdate: Vec<String>,
    },
}

/// What an item is (contract v15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    Single,
    /// A series, expanded locally by `hyperbox-ical`.
    Master {
        recurrence: Recurrence,
    },
    /// A RECURRENCE-ID override of a master.
    Exception,
    /// An occurrence the server expanded. Kept only for a uid that has no master item (Google
    /// before series masters; Graph patterns the converter does not map). Never expanded locally.
    ServerInstance,
}

/// One object (one iCalendar resource) of a page. Its revision and handle live here only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectInfo {
    pub uid: String,
    /// The object's version (etag). `None`: the provider has none for it, as for a Google
    /// series known only by its expanded occurrences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// The provider's address of the object (the CalDAV href, the Google event id).
    pub handle: String,
    /// The iCalendar text, from a backend that has it (CalDAV).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

/// An event's values, without its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub title: String,
    pub when: When,
    pub details: Details,
}

/// One item of a page: an event, a master, an exception or a server instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarItem {
    pub key: ItemKey,
    pub kind: ItemKind,
    /// The provider's own id for this item (the Google event id, a Graph occurrence id): the
    /// queued actions name the event by it (contract v12b). `None` for CalDAV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    pub event: Event,
}

/// What a page set covers (contract v15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Coverage {
    /// Changes since the cursor: apply them, and remove only `removed`.
    Delta,
    /// Every live item that overlaps the window the engine passed.
    Window,
    /// Every item of the calendar.
    Collection,
}

/// One provider response for one calendar (contract v15). A page carries each object once and
/// each item once; no value is in both.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarPage {
    pub objects: Vec<ObjectInfo>,
    pub items: Vec<CalendarItem>,
    pub removed: Vec<ItemKey>,
    /// With `more`: the position of the next page of this page set. Without: the calendar's
    /// new cursor.
    pub cursor: CalendarCursor,
    pub more: bool,
    /// The same for every page of one page set. Rows with local state are never removed.
    pub coverage: Coverage,
    /// Provider events in this page that the backend could not read: left out, not fatal.
    pub skipped: usize,
}

/// One calendar's staged changes in a refresh: its listing and every page read so far.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarUpdate {
    pub info: CalendarInfo,
    /// The account shade of ADR 0012 for a calendar without a color.
    pub shade: u8,
    /// `None` until the first page.
    pub coverage: Option<Coverage>,
    pub objects: Vec<ObjectInfo>,
    pub items: Vec<CalendarItem>,
    pub removed: Vec<ItemKey>,
    /// The cursor to publish, from the last page. `None` keeps the stored cursor: the page set
    /// is not complete, or it covers a week outside the engine's window.
    pub cursor: Option<CalendarCursor>,
    pub skipped: usize,
}

impl CalendarUpdate {
    pub fn new(info: CalendarInfo, shade: u8) -> Self {
        Self {
            info,
            shade,
            coverage: None,
            objects: Vec::new(),
            items: Vec::new(),
            removed: Vec::new(),
            cursor: None,
            skipped: 0,
        }
    }

    /// Adds one page. The cursor is published only with the last page of the set.
    pub fn add(&mut self, page: CalendarPage) {
        self.coverage = Some(page.coverage);
        self.objects.extend(page.objects);
        self.items.extend(page.items);
        self.removed.extend(page.removed);
        self.skipped += page.skipped;
        self.cursor = (!page.more).then_some(page.cursor);
    }
}

/// A calendar as the provider lists it (contract v15).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarInfo {
    pub remote_id: String,
    pub name: String,
    pub primary: bool,
    pub writable: bool,
    /// The color the server gives the calendar, as the provider's string (Google
    /// `backgroundColor`, CalDAV `calendar-color`). `None`: the server gives none.
    #[serde(default)]
    pub color: Option<String>,
    /// The calendar's IANA time zone. `None`: the server gives none.
    #[serde(default)]
    pub timezone: Option<String>,
}

/// Who sends invitations and answers for this source (contract v15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheduling {
    /// The provider's API sends them (Google).
    Provider,
    /// Nobody: the source cannot invite.
    None,
    /// The server sends them for each event it stores (CalDAV with `calendar-auto-schedule`,
    /// RFC 6638): the engine only writes the event.
    Server,
    /// The server stores events only: the engine sends REQUEST, REPLY and CANCEL by mail
    /// through the account's Outbox (iMIP, RFC 6047).
    Imip,
}

/// What a calendar source can do (contract v15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarCapabilities {
    pub scheduling: Scheduling,
    /// The video rooms the provider makes on request.
    pub conferences: Vec<ConferenceKind>,
    /// How often the engine reads the window when nothing wakes it.
    pub poll: Duration,
    /// The source sends changes (contract v16b). `false`: the queued changes wait on this
    /// computer, none is sent and none is dropped (as CalDAV and Graph were before Hyperbox wrote to them).
    pub writes: bool,
}

/// Which occurrences of a series an action changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    This,
    Following,
    All,
}

/// A repeat rule as the event composer wrote it, expanded in the named time zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatRule {
    /// The composer's rule (JSON), validated by the provider.
    pub draft: String,
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "NewEventRow")]
pub struct NewEvent {
    /// The client id: a retry of the same create never makes a second event.
    pub id: String,
    pub title: String,
    /// A timed event or an all-day one (contract v19). A timed series repeats in its zone.
    pub when: When,
    pub guests: Vec<String>,
    pub add_meet: bool,
    pub repeat: Option<RepeatRule>,
}

/// A queued create as stored: before contract v19 a create had only `startMs` and `endMs`, a
/// timed event in the series' zone (UTC for a single event).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewEventRow {
    id: String,
    title: String,
    when: Option<When>,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    guests: Vec<String>,
    add_meet: bool,
    repeat: Option<RepeatRule>,
}

impl TryFrom<NewEventRow> for NewEvent {
    type Error = &'static str;

    fn try_from(row: NewEventRow) -> std::result::Result<Self, Self::Error> {
        let when = match (row.when, row.start_ms, row.end_ms) {
            (Some(when), None, None) => when,
            (None, Some(start), Some(end)) => When::Timed {
                start,
                end,
                timezone: (row.repeat.as_ref())
                    .map_or("UTC", |r| r.timezone.as_str())
                    .into(),
            },
            _ => return Err("a new event has `when` or `startMs` and `endMs`"),
        };
        Ok(Self {
            id: row.id,
            title: row.title,
            when,
            guests: row.guests,
            add_meet: row.add_meet,
            repeat: row.repeat,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEdit {
    /// `None` keeps the provider's title verbatim, also a missing or private one.
    pub title: Option<String>,
    pub when: Option<When>,
    pub guests: Vec<String>,
    /// Only addresses that the editor removed from its visible list.
    pub removed_guests: Vec<String>,
    pub add_meet: bool,
}

/// What an [`EventAction`] does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    Create(NewEvent),
    Edit(EventEdit),
    /// The organizer deletes the event (or a part of its series).
    Delete,
    /// A guest removes the invitation from their own calendar.
    Remove,
    /// A guest answers the invitation: the account's own answer, nothing else.
    Answer(Rsvp),
    /// The person keeps their copy of a conflict (contract v16c): it goes over the provider's
    /// copy that [`Store::calendar_conflict`](super::store::Store::calendar_conflict) keeps;
    /// over no copy, it is made again; a copy deleted here deletes the provider's.
    Keep,
    /// An iTIP message from mail (contract v16d) for a calendar that the engine schedules
    /// by mail ([`Scheduling::Imip`]): at send time the engine applies it with
    /// `hyperbox_ical::itip::receive` to the provider's current copy and writes the result at
    /// that copy's revision; a newer copy is read and the message applied again. `ics` is the
    /// message text; `sender` is the address the mail transport vouched for, never the
    /// ORGANIZER text. While the scheduling is not known ([`Scheduling::None`]) the action
    /// waits and is sent again; a known scheduling other than `Imip` sends nothing: the
    /// provider applies it itself.
    Itip {
        method: ItipMethod,
        ics: String,
        sender: String,
    },
}

/// The method of a [`Change::Itip`] (RFC 5546).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItipMethod {
    Request,
    Reply,
    Cancel,
}

/// One queued change to one event, as the person asked for it. `request` is stable across
/// retries: a replay after a lost response is recognised by the provider (create: the client
/// id; edits: the edit id). The queue keeps it with the item it names (contract v16b,
/// [`QueuedAction`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventAction {
    pub request: String,
    /// The remote calendar id.
    pub calendar: String,
    /// The id of the event the person acted on: its `instance` (the client id for a create).
    pub uid: String,
    /// The provider version of that event as the person saw it (empty for a create).
    pub etag: String,
    /// The series of an occurrence, when the provider reported one.
    pub series: Option<String>,
    pub scope: Scope,
    pub change: Change,
}

/// One iCalendar object as the engine writes it (contract v16, docs/adr/0016 D6): a series
/// master or a single event with its overrides, and the object's provider identity. Stored as
/// JSON in a conflict (v16b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarObject {
    pub uid: String,
    /// The object's version (etag). `None`: the provider has no version for it, or the object
    /// is new.
    pub revision: Option<String>,
    /// The provider's address of the object; empty for a new one.
    pub handle: String,
    /// The iCalendar text, from a backend that has it (CalDAV). An edit writes it again.
    pub raw: Option<String>,
    /// The series master or the single event. `None`: the provider sent occurrences only.
    pub master: Option<CalendarItem>,
    /// The master's exceptions; without a master, the occurrences the provider sent.
    pub overrides: Vec<CalendarItem>,
}

/// How a write ended (contract v16). Every other end is an [`Error`](super::Error).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteResult {
    Applied(Written),
    /// The provider's copy is newer than the version the write was based on: the provider's
    /// copy. The write did not change it.
    Conflict(Box<CalendarObject>),
}

/// Both copies of an object in a conflict (contract v16c): `None` is gone on that side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The person's copy, as the week shows it.
    pub local: Option<CalendarObject>,
    /// The provider's copy, as the last write or read saw it.
    pub remote: Option<CalendarObject>,
}

/// The provider's identity of an object after a write (contract v16).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// The object's new version. `None`: the provider has none for it (a series known by its
    /// occurrences only), or the object is gone (a delete).
    pub revision: Option<String>,
    pub handle: String,
    /// The video room of the master or the single event after the write. `None`: it has none.
    pub conference: Option<ConferenceState>,
    /// The new version of each item that a per-instance API (Google, Graph) wrote, by key.
    /// Empty for an API that writes the whole object (CalDAV): `revision` covers it.
    pub items: Vec<(ItemKey, String)>,
    /// The provider's iCalendar text of the object at `revision` (contract v16b, CalDAV): the
    /// next write starts from what the provider holds, also the lines another device added.
    /// `None`: the provider keeps no text (Google, Graph), or the object is gone.
    pub raw: Option<String>,
}

/// A stored event row: one occurrence in one local calendar (contract v12b).
#[derive(Debug, Clone)]
pub struct CalendarEvent {
    /// The local calendar id.
    pub calendar: i64,
    pub uid: String,
    pub title: String,
    pub when: When,
    pub details: Details,
}

/// The local side of a queued action (contract v12b).
pub enum LocalChange<'a> {
    /// A create or an edit: the event rows as they look after it.
    Save(&'a [CalendarEvent]),
    /// A delete, a remove or an answer: the event `uid`, and with `series` the occurrences of
    /// that series (from `following`, an original start in milliseconds, when set).
    Series {
        uid: &'a str,
        series: Option<&'a str>,
        following: Option<i64>,
        /// `None` removes the rows; `Some` sets the account's answer on them.
        answer: Option<Rsvp>,
    },
}

/// A queued action that is due (contract v16b): the item it names and the object version its
/// write is based on.
#[derive(Debug, Clone)]
pub struct QueuedAction {
    pub id: i64,
    /// The local calendar.
    pub calendar: i64,
    /// The item the action names: the object's uid and the occurrence's RECURRENCE-ID, or the
    /// client id of a create.
    pub key: ItemKey,
    /// The object's provider version the write is based on: the stored one when the action
    /// was queued, then each earlier action's result. `None`: a create, or an object the
    /// provider gives no version.
    pub revision: Option<String>,
    pub action: EventAction,
    /// Earlier sends of this action. One may have reached the provider.
    pub attempts: u32,
}

/// The account's next queued action (contract v12b).
#[derive(Debug)]
pub enum NextAction {
    Due(Box<QueuedAction>),
    /// The first action waits until this time (Unix milliseconds).
    Wait(i64),
    Idle,
}

/// How a sent action ends (contract v16b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionEnd {
    /// The provider took it: the rows keep their local values. `Some`: the write of the
    /// action's object; its revision goes on the object row and on the later actions, each
    /// written item's version on its row, and the room on the master or single event.
    Applied(Option<Written>),
    /// The provider refused it: it and every later action on its object roll back.
    Rejected,
    /// The provider's copy is newer (`None`: it is gone): the action and every later action on
    /// its object are dropped, the local rows stay as they are with the state `conflict`, and
    /// both copies are kept until the person picks one.
    Conflict(Option<Box<CalendarObject>>),
}

/// A calendar whose refresh failed this round. Its events stay; an expired cursor is dropped,
/// so the next refresh reads the window in full instead of asking for the same expired cursor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailedCalendar {
    pub remote_id: String,
    pub cursor_expired: bool,
}

/// The window and the cursors read before starting network I/O.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarSync {
    /// A background refresh yields to a newer manual request before either publishes.
    pub window: bool,
    pub account: AccountId,
    pub generation: i64,
    pub range: CalendarRange,
    /// The published cursor of each calendar, by remote id.
    pub cursors: HashMap<String, CalendarCursor>,
}

impl CalendarSync {
    pub fn range(&self) -> &CalendarRange {
        &self.range
    }

    pub fn cursor(&self, remote_id: &str) -> Option<&CalendarCursor> {
        self.cursors.get(remote_id)
    }
}

/// Durable staging for one account window. Each accepted page advances revision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarCheckpoint {
    /// The current calendar restarted as a snapshot after an expired cursor.
    #[serde(default)]
    pub restarted: bool,
    /// The provider refused the published cursor on the initial delta request.
    #[serde(default)]
    pub published_cursor_expired: bool,
    pub sync: CalendarSync,
    pub updates: Vec<CalendarUpdate>,
    pub failed: Vec<FailedCalendar>,
    pub index: usize,
    /// The position of the current calendar's next page (a `more` page's cursor).
    pub continuation: Option<CalendarCursor>,
    pub seen: HashSet<CalendarCursor>,
    pub revision: i64,
}

/// A calendar provider for one account. Errors follow [`super::Error`]: `Offline` and
/// `Server` are retried, `Rejected` never, `Auth` waits for sign-in. A newer provider copy is
/// [`WriteResult::Conflict`], never an error (contract v16b).
pub trait CalendarSource: Send + Sync {
    fn capabilities(&self) -> CalendarCapabilities;

    /// The calendars the account can read.
    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>>;

    /// One page of `calendar`'s changes since `cursor` (contract v15). `None`: the first fill
    /// of `window`. The engine passes its current window on every call, and a `more` page's
    /// cursor to get the next page; a windowed backend whose cursor does not cover `window`
    /// returns a `Window` snapshot of `window`. An expired cursor is `Error::CursorExpired`.
    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>>;

    /// Writes a whole object (contract v16). `previous` is the stored copy the write is based
    /// on: `None` creates the object; `Some` must still be the provider's version, else the
    /// result is `Conflict` with the provider's copy. A per-instance API (Google, Graph) diffs
    /// `object` against `previous` to find the master and the occurrences to change; a value
    /// that `previous` has and `object` has not is cleared, never left out. `request` is the
    /// idempotency key: a replay of the same write after a lost answer changes nothing again.
    /// A provider that cannot write yet refuses.
    fn put<'a>(
        &'a self,
        _calendar: &'a str,
        _object: &'a CalendarObject,
        _previous: Option<&'a CalendarObject>,
        _request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async { Err(not_writable()) })
    }

    /// Deletes the object `uid` at `revision` (contract v16): the organizer deletes it for
    /// everyone, a guest removes it from their own calendar. Gone already: `NotFound`. A
    /// provider that cannot write yet refuses. A guest's remove of one occurrence names the
    /// occurrence by its `instance` and its own version (contract v16b).
    fn delete<'a>(
        &'a self,
        _calendar: &'a str,
        _uid: &'a str,
        _revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async { Err(not_writable()) })
    }

    /// Sets the account's own answer on the item `key` (contract v16c, docs/adr/0016 D6): its
    /// own attendee entry only, on the provider's current copy, so another device's changes stay.
    /// `notify` tells the organizer. Not a guest: `Rejected`; gone: `NotFound`. A provider that
    /// cannot answer yet refuses.
    fn respond<'a>(
        &'a self,
        _calendar: &'a str,
        _key: &'a ItemKey,
        _answer: Rsvp,
        _notify: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async { Err(not_writable()) })
    }
}

fn not_writable() -> super::Error {
    super::Error::Rejected("Hyperbox cannot change events of this calendar yet.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_create_queued_before_all_day_events_still_loads_as_a_timed_event() {
        let row = |extra: &str| {
            format!(r#"{{"id":"r1","title":"T","guests":[],"addMeet":false,{extra}}}"#)
        };
        let old: NewEvent =
            serde_json::from_str(&row(r#""startMs":1,"endMs":2,"repeat":null"#)).unwrap();
        assert_eq!(
            old.when,
            When::Timed {
                start: 1,
                end: 2,
                timezone: "UTC".into()
            }
        );
        let series: NewEvent = serde_json::from_str(&row(
            r#""startMs":1,"endMs":2,"repeat":{"draft":"{}","timezone":"Africa/Cairo"}"#,
        ))
        .unwrap();
        assert!(matches!(series.when, When::Timed { timezone, .. } if timezone == "Africa/Cairo"));
        let all_day = NewEvent {
            when: When::AllDay {
                start: "2026-12-20".into(),
                end: "2026-12-21".into(),
            },
            ..old
        };
        let json = serde_json::to_string(&all_day).unwrap();
        assert_eq!(serde_json::from_str::<NewEvent>(&json).unwrap(), all_day);
        assert!(serde_json::from_str::<NewEvent>(&row(r#""startMs":1"#)).is_err());
    }

    #[test]
    fn rows_stored_by_the_first_calendar_build_still_load_and_keep_their_json() {
        let old = r#"{"recurringInstance":null,"ownGuestCopy":true,"etag":"\"1\"",
            "meetPending":false,"meetFailed":false,"location":"","notes":"","joinUrl":"",
            "role":"guest","response":"maybe","cancelled":false,"pending":false,
            "guests":[{"email":"a@example.com","name":"A","status":"organizer","isSelf":false},
                      {"name":"B","status":"later","isSelf":true}]}"#;
        let details: Details = serde_json::from_str(old).unwrap();
        assert_eq!(details.occurrence, Occurrence::Unknown);
        assert_eq!(details.role, Role::Guest);
        assert_eq!(details.response, Some(Rsvp::Maybe));
        assert_eq!(details.guests[0].status, GuestStatus::Organizer);
        assert_eq!(details.guests[1].status, GuestStatus::Unanswered);
        let organizer: Details =
            serde_json::from_str(r#"{"role":"organizer","response":"","recurringInstance":false}"#)
                .unwrap();
        assert_eq!(organizer.response, None);
        assert_eq!(organizer.occurrence, Occurrence::Single);
        let json = serde_json::to_value(&organizer).unwrap();
        assert_eq!(json["response"], "");
        assert_eq!(json["role"], "organizer");
        assert_eq!(json["recurringInstance"], false);
        let unknown: Details = serde_json::from_str(r#"{"role":"owner"}"#).unwrap();
        assert_eq!(unknown.role, Role::Viewer);
        assert_eq!(
            serde_json::to_value(Details::default()).unwrap()["recurringInstance"],
            serde_json::Value::Null
        );
    }

    /// v15 renames the Google-shaped fields; rows and queued `before` copies stored with the
    /// old names load into the neutral ones, and a saved row loads back unchanged.
    #[test]
    fn rows_stored_before_v15_load_their_link_and_video_room() {
        let old: Details = serde_json::from_str(
            r#"{"googleEventUrl":"https://calendar.google.com/calendar/event?eid=x",
                "joinUrl":"https://meet.google.com/abc-defg-hij","meetPending":false}"#,
        )
        .unwrap();
        assert_eq!(
            old.web_url,
            "https://calendar.google.com/calendar/event?eid=x"
        );
        let room = old.conference.clone().unwrap();
        assert_eq!(room.kind, ConferenceKind::Meet);
        assert_eq!(room.url(), Some("https://meet.google.com/abc-defg-hij"));
        let zoom: Details =
            serde_json::from_str(r#"{"joinUrl":"https://work.zoom.us/j/1"}"#).unwrap();
        assert_eq!(zoom.conference.unwrap().kind, ConferenceKind::Other);
        let pending: Details =
            serde_json::from_str(r#"{"joinUrl":"","meetPending":true}"#).unwrap();
        assert_eq!(pending.conference.unwrap().state, RoomState::Pending);
        let failed: Details =
            serde_json::from_str(r#"{"meetPending":false,"meetFailed":true}"#).unwrap();
        assert_eq!(failed.conference.unwrap().state, RoomState::Failed);
        let none: Details = serde_json::from_str(r#"{"joinUrl":""}"#).unwrap();
        assert_eq!(none.conference, None);
        let json = serde_json::to_value(&old).unwrap();
        assert_eq!(json["webUrl"], old.web_url.as_str());
        assert!(json.get("joinUrl").is_none() && json.get("googleEventUrl").is_none());
        let back: Details = serde_json::from_value(json).unwrap();
        assert_eq!(back, old);
    }

    #[test]
    fn a_page_publishes_its_cursor_only_with_the_last_page() {
        let page = |cursor: &str, more| CalendarPage {
            objects: vec![],
            items: vec![],
            removed: vec![ItemKey {
                uid: cursor.into(),
                recurrence_id: None,
            }],
            cursor: CalendarCursor(cursor.into()),
            more,
            coverage: Coverage::Window,
            skipped: 1,
        };
        let mut update = CalendarUpdate::new(CalendarInfo::default(), 1);
        update.add(page("next", true));
        assert_eq!(update.cursor, None);
        update.add(page("final", false));
        assert_eq!(update.cursor, Some(CalendarCursor("final".into())));
        assert_eq!((update.removed.len(), update.skipped), (2, 2));
        assert_eq!(update.coverage, Some(Coverage::Window));
    }
}
