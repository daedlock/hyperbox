//! The event model: one VEVENT, a series master or one of its overrides. The fields Hyperbox
//! reads are typed; every property keeps its line as the server wrote it. A write patches
//! those lines (CTO, HB-183): a field that did not change keeps its line with its parameters,
//! a changed field gets a new value in its own line, and a field the source did not have is
//! added at the end. Sub-components (VALARM) are written back unchanged.

use crate::calendar::{Tree, Zones, parse_rule};
use crate::time::{
    Key, Stamp, date_from_string, date_time, date_to_string, date_value, local_time, local_value,
    midnight, ms_of, resolve, stamp, stamps, until_key, utc_from_ms, utc_time, utc_value, wall,
    zone,
};
use calcard::icalendar::{
    ICalendarComponent, ICalendarDuration, ICalendarEntry, ICalendarParameter,
    ICalendarParameterName, ICalendarParameterValue, ICalendarParticipationStatus,
    ICalendarProperty, ICalendarStatus, ICalendarValue, ICalendarValueType, Uri,
};
use chrono::{Duration, NaiveDateTime, NaiveTime};
use hyperbox_core::contract::calendar::When;
use jiff::tz::TimeZone;
use std::collections::HashSet;

/// The largest SEQUENCE: an RFC 5545 INTEGER is at most 2147483647.
pub const MAX_SEQUENCE: u32 = i32::MAX as u32;

/// State that Hyperbox keeps on a received copy, as an `X-HYPERBOX-` line. A mark is set by
/// the receiving code only: an incoming copy never brings one, and none stays by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// A THISANDFUTURE override that Hyperbox made from another one in this calendar only: it
    /// carries a shift on after its occurrence was answered or changed alone.
    Carrier,
    /// A copy taken from a first REQUEST that the organizer's SENT-BY sent, which named
    /// itself: the organizer has not confirmed it yet.
    Unconfirmed,
    /// On an unconfirmed copy: the organizer's own message came. Its first message drops
    /// what the delegate let in, one time; later ones are checked as on any copy.
    Heard,
}

/// The prefixes of Hyperbox's own properties and parameters: the current one, and the one
/// before the rename from Hushbox (2026-11-28), which copies stored before then carry. Both
/// are read; only the current one is written, and a mark or record written replaces one of the
/// old name.
pub(crate) const OWN_PREFIXES: [&str; 2] = ["X-HYPERBOX-", "X-HUSHBOX-"];

/// Whether `name` is one of `names` (a current name and its old one), without case.
fn named(name: &str, names: [&str; 2]) -> bool {
    names.iter().any(|n| name.eq_ignore_ascii_case(n))
}

impl Mark {
    /// The current name, then the old one.
    fn names(self) -> [&'static str; 2] {
        match self {
            Self::Carrier => ["X-HYPERBOX-CARRIER", "X-HUSHBOX-CARRIER"],
            Self::Unconfirmed => ["X-HYPERBOX-UNCONFIRMED", "X-HUSHBOX-UNCONFIRMED"],
            Self::Heard => ["X-HYPERBOX-HEARD", "X-HUSHBOX-HEARD"],
        }
    }
}

fn is_stamp(line: &Line) -> bool {
    line.field == Field::Other && line.entry.name == ICalendarProperty::Dtstamp
}

fn is_mark(line: &Line) -> bool {
    let name = line.entry.name.as_str();
    [Mark::Carrier, Mark::Unconfirmed, Mark::Heard]
        .iter()
        .map(|m| m.names())
        .chain([CANCELLED, ENDED])
        .any(|names| named(name, names))
}

/// The CANCEL of one occurrence that a copy took, on its master (the current name, then the old).
const CANCELLED: [&str; 2] = ["X-HYPERBOX-CANCELLED", "X-HUSHBOX-CANCELLED"];
/// The CANCEL of an occurrence and the later ones (RANGE=THISANDFUTURE) that a copy took.
const ENDED: [&str; 2] = ["X-HYPERBOX-ENDED", "X-HUSHBOX-ENDED"];

/// The CANCELs that a master keeps: the newest.
const MAX_CANCELLED: usize = 50;

/// A CANCEL that a received copy took, kept on its master (`X-HYPERBOX-CANCELLED`, or
/// `X-HYPERBOX-ENDED` with `range`). A message without a master never raises the master's
/// SEQUENCE, so a delayed REQUEST older than the CANCEL is found by these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cancelled {
    pub id: String,
    pub range: bool,
    /// SEQUENCE, then DTSTAMP: the order of RFC 5546 2.1.5.
    pub version: (u32, Option<i64>),
    /// Sent by a delegate while the copy was unconfirmed (`FROM=DELEGATE`): the organizer's
    /// messages are not compared with it.
    pub delegate: bool,
}

impl Cancelled {
    fn read(entry: &ICalendarEntry) -> Option<Self> {
        let name = entry.name.as_str();
        let range = named(name, ENDED);
        if !range && !named(name, CANCELLED) {
            return None;
        }
        let param = |name: &str| {
            entry
                .params
                .iter()
                .find(|p| p.name.as_str().eq_ignore_ascii_case(name))
                .and_then(|p| p.value.as_text())
        };
        let sequence = param("SEQUENCE")?.parse::<u32>().ok()?;
        let stamp = param("DTSTAMP")
            .and_then(|text| NaiveDateTime::parse_from_str(text, "%Y%m%dT%H%M%SZ").ok())
            .map(ms_of);
        Some(Self {
            id: entry.values.first()?.as_text()?.to_owned(),
            range,
            version: (sequence, stamp),
            delegate: param("FROM").is_some_and(|from| from.eq_ignore_ascii_case("DELEGATE")),
        })
    }

    fn entry(&self) -> ICalendarEntry {
        let name = if self.range { ENDED[0] } else { CANCELLED[0] };
        let mut entry = ICalendarEntry::new(ICalendarProperty::Other(name.into()))
            .with_value(ICalendarValue::Text(self.id.clone()));
        let (sequence, stamp) = self.version;
        let stamp = stamp.and_then(utc_from_ms);
        let params = [
            ("SEQUENCE", Some(sequence.to_string())),
            (
                "DTSTAMP",
                stamp.map(|t| t.format("%Y%m%dT%H%M%SZ").to_string()),
            ),
            ("FROM", self.delegate.then(|| "DELEGATE".to_owned())),
        ];
        for (name, value) in params {
            if let Some(value) = value {
                entry.params.push(ICalendarParameter {
                    name: ICalendarParameterName::Other(name.into()),
                    value: ICalendarParameterValue::Text(value),
                });
            }
        }
        entry
    }
}

fn answer_stamp() -> ICalendarParameterName {
    ICalendarParameterName::Other("X-CALENDARSERVER-DTSTAMP".into())
}

/// One VEVENT: a single event, a series master (`recurrence`) or an override of one of its
/// occurrences (`recurrence_id`).
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub uid: String,
    /// The occurrence that this override replaces, as a key: `YYYYMMDD` for a date,
    /// `YYYYMMDDTHHMMSSZ` for a time. `None` for a single event or a series master.
    pub recurrence_id: Option<String>,
    pub title: String,
    /// Times in an IANA zone only (ADR 0016 D5).
    pub when: When,
    /// A series master's rules. `None` for a single event or an override.
    pub recurrence: Option<Recurrence>,
    pub status: Status,
    pub sequence: u32,
    pub organizer: Option<Person>,
    pub attendees: Vec<Attendee>,
    pub location: String,
    pub notes: String,
    pub url: String,
    written: Written,
    /// `RECURRENCE-ID;RANGE=THISANDFUTURE`: the override also changes the later occurrences.
    this_and_future: bool,
    /// The SEQUENCE line holds no INTEGER from 0 to [`MAX_SEQUENCE`]; `sequence` is the
    /// nearest one.
    sequence_unreadable: bool,
    /// The VEVENT's properties in their order, each with the field it gave. Empty for a new
    /// event.
    lines: Vec<Line>,
    /// The typed fields as parsed: a field equal to its parsed value keeps its line. `None`
    /// for a new event, which is written in full.
    parsed: Option<Box<Fields>>,
    children: Vec<Tree>,
}

/// A series' rules: RRULE values, and RDATE and EXDATE keys in the form of
/// [`Event::recurrence_id`]. An UNTIL is a date for a date series and UTC for a timed one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recurrence {
    pub rrule: Vec<String>,
    pub rdate: Vec<String>,
    pub exdate: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Confirmed,
    Tentative,
    Cancelled,
}

/// An organizer or an attendee. `email` is the calendar address without `mailto:`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub email: String,
    pub name: String,
    params: Vec<ICalendarParameter>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attendee {
    pub person: Person,
    pub status: PartStat,
}

/// An attendee's answer (RFC 5545 PARTSTAT for an event).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartStat {
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
    Delegated,
}

/// How the server wrote the start's zone, so that an unchanged zone is written back the same
/// way: a Windows or custom TZID keeps its name and its VTIMEZONE.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Written {
    Iana,
    Tzid { tzid: String, zone: String },
    Floating { zone: String },
}

/// The form of one time value in the output.
enum Form {
    Utc,
    Tzid(String),
    Floating,
}

/// One property of a parsed VEVENT.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    entry: ICalendarEntry,
    field: Field,
}

/// The typed field that a line gave.
#[derive(Clone, Debug, PartialEq)]
enum Field {
    /// A property Hyperbox does not read, or a second value of one it reads.
    Other,
    Uid,
    RecurrenceId,
    Start,
    End,
    Duration,
    Rule,
    /// The keys of one RDATE or EXDATE line.
    Rdate(Vec<String>),
    Exdate(Vec<String>),
    Title,
    Status,
    Sequence,
    Organizer,
    /// An ATTENDEE, by its address in lowercase.
    Attendee(String),
    Location,
    Notes,
    Url,
}

/// The typed fields of an event, as parsed.
#[derive(Clone, Debug, PartialEq)]
struct Fields {
    uid: String,
    recurrence_id: Option<String>,
    this_and_future: bool,
    title: String,
    when: When,
    recurrence: Option<Recurrence>,
    status: Status,
    sequence: u32,
    organizer: Option<Person>,
    attendees: Vec<Attendee>,
    location: String,
    notes: String,
    url: String,
}

/// One bound of a `When`, to tell a changed start from a changed end.
#[derive(PartialEq)]
enum Edge<'a> {
    Instant(i64, &'a str),
    Date(&'a str),
}

impl Person {
    pub fn new(email: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            email: email.into(),
            name: name.into(),
            params: Vec::new(),
        }
    }

    fn from_entry(entry: &ICalendarEntry) -> Option<(Self, PartStat)> {
        let email = entry.calendar_address()?.to_owned();
        let mut name = String::new();
        let mut status = PartStat::NeedsAction;
        let mut params = Vec::new();
        for param in &entry.params {
            match (&param.name, &param.value) {
                (ICalendarParameterName::Cn, value) => {
                    name = value.as_text().unwrap_or_default().to_owned()
                }
                (ICalendarParameterName::Partstat, ICalendarParameterValue::Partstat(value)) => {
                    status = match value {
                        ICalendarParticipationStatus::Accepted => PartStat::Accepted,
                        ICalendarParticipationStatus::Declined => PartStat::Declined,
                        ICalendarParticipationStatus::Tentative => PartStat::Tentative,
                        ICalendarParticipationStatus::Delegated => PartStat::Delegated,
                        _ => PartStat::NeedsAction,
                    }
                }
                (ICalendarParameterName::Partstat, _) => {}
                _ => params.push(param.clone()),
            }
        }
        Some((
            Self {
                email,
                name,
                params,
            },
            status,
        ))
    }

    /// The SENT-BY address: who may send for this person (RFC 5545 3.2.18).
    pub(crate) fn sent_by(&self) -> Option<&str> {
        self.params
            .iter()
            .find(|p| p.name == ICalendarParameterName::SentBy)
            .and_then(|p| p.value.as_text())
    }

    /// Sets the SENT-BY address, or removes it (`None`).
    pub(crate) fn set_sent_by(&mut self, address: Option<&str>) {
        self.params
            .retain(|p| p.name != ICalendarParameterName::SentBy);
        if let Some(address) = address {
            self.params.push(ICalendarParameter {
                name: ICalendarParameterName::SentBy,
                value: ICalendarParameterValue::Text(format!("mailto:{address}")),
            });
        }
    }

    /// The DTSTAMP of this attendee's last REPLY that the organizer took, as Apple's
    /// calendar server records it on the ATTENDEE.
    pub(crate) fn answered_at(&self) -> Option<i64> {
        let text = self
            .params
            .iter()
            .find(|p| p.name == answer_stamp())
            .and_then(|p| p.value.as_text())?;
        NaiveDateTime::parse_from_str(text, "%Y%m%dT%H%M%SZ")
            .ok()
            .map(ms_of)
    }

    pub(crate) fn set_answered_at(&mut self, ms: i64) {
        let Some(time) = utc_from_ms(ms) else {
            return;
        };
        self.params.retain(|p| p.name != answer_stamp());
        self.params.push(ICalendarParameter {
            name: answer_stamp(),
            value: ICalendarParameterValue::Text(time.format("%Y%m%dT%H%M%SZ").to_string()),
        });
    }

    /// Takes the answer time of `stored` (none when it has none): only this attendee's own
    /// REPLY sets it.
    pub(crate) fn keep_answered_at(&mut self, stored: Option<&Person>) {
        self.params.retain(|p| p.name != answer_stamp());
        let kept = stored.into_iter().flat_map(|s| &s.params);
        let kept = kept.filter(|p| p.name == answer_stamp()).cloned();
        self.params.extend(kept);
    }

    fn to_entry(&self, property: ICalendarProperty, status: Option<PartStat>) -> ICalendarEntry {
        let address = if self.email.contains(':') {
            self.email.clone()
        } else {
            format!("mailto:{}", self.email)
        };
        let mut entry = ICalendarEntry::new(property).with_value(Uri::Location(address));
        if !self.name.is_empty() {
            entry.add_param(ICalendarParameter::cn(self.name.clone()));
        }
        if let Some(status) = status {
            entry.add_param(ICalendarParameter::partstat(match status {
                PartStat::NeedsAction => ICalendarParticipationStatus::NeedsAction,
                PartStat::Accepted => ICalendarParticipationStatus::Accepted,
                PartStat::Declined => ICalendarParticipationStatus::Declined,
                PartStat::Tentative => ICalendarParticipationStatus::Tentative,
                PartStat::Delegated => ICalendarParticipationStatus::Delegated,
            }));
        }
        entry.params.extend(self.params.iter().cloned());
        entry
    }
}

impl Attendee {
    pub fn new(person: Person, status: PartStat) -> Self {
        Self { person, status }
    }
}

impl Event {
    pub fn new(uid: impl Into<String>, when: When) -> Self {
        Self {
            uid: uid.into(),
            recurrence_id: None,
            title: String::new(),
            when,
            recurrence: None,
            status: Status::Confirmed,
            sequence: 0,
            organizer: None,
            attendees: Vec::new(),
            location: String::new(),
            notes: String::new(),
            url: String::new(),
            written: Written::Iana,
            this_and_future: false,
            sequence_unreadable: false,
            lines: Vec::new(),
            parsed: None,
            children: Vec::new(),
        }
    }

    /// A video meeting link: RFC 7986 CONFERENCE, else the one Google or Microsoft writes.
    pub fn conference(&self) -> Option<&str> {
        let named = |name: &str| {
            self.lines
                .iter()
                .filter(|line| line.field == Field::Other)
                .find(|line| line.entry.name.as_str().eq_ignore_ascii_case(name))
                .and_then(|line| line.entry.values.first())
                .and_then(ICalendarValue::as_text)
        };
        named("CONFERENCE")
            .or_else(|| named("X-GOOGLE-CONFERENCE"))
            .or_else(|| named("X-MICROSOFT-SKYPETEAMSMEETINGURL"))
    }

    /// An override written with `RANGE=THISANDFUTURE`: its change of time and length also
    /// applies to every later occurrence.
    pub fn this_and_future(&self) -> bool {
        self.this_and_future
    }

    /// DTSTAMP in milliseconds, when the event has one in UTC.
    pub(crate) fn stamp(&self) -> Option<i64> {
        let line = self.lines.iter().find(|line| {
            line.field == Field::Other && line.entry.name == ICalendarProperty::Dtstamp
        })?;
        match stamp(&line.entry)? {
            Stamp::Utc(time) => Some(ms_of(time)),
            _ => None,
        }
    }

    /// The receiver's alarms on an incoming copy: the sender's VALARMs never come in (an
    /// EMAIL alarm could mail anyone), also not inside other sub-components; the receiver's
    /// own (`own`) stay. Other sub-components are the sender's.
    pub(crate) fn take_alarms(&mut self, own: Option<&Event>) {
        self.children.retain(|child| !child.is_alarm());
        for child in &mut self.children {
            child.drop_alarms();
        }
        let alarms = own.into_iter().flat_map(|own| &own.children);
        self.children
            .extend(alarms.filter(|child| child.is_alarm()).cloned());
    }

    /// The receiving client's own state on an incoming copy: the sender's client properties
    /// (`X-MOZ-…`, `X-EVOLUTION-…`, [`OWN_PREFIXES`], Apple's alarm and travel settings; names
    /// compare without case) never come in, and every one of `own` stays, except its
    /// [`Mark`]s and [`Cancelled`] records, which the receiving code sets. Other X- properties are the organizer's: they follow the organizer, also
    /// when the organizer removes one.
    pub(crate) fn keep_client_lines(&mut self, own: Option<&Event>) {
        const PREFIXES: [&str; 4] = ["X-MOZ-", "X-EVOLUTION-", OWN_PREFIXES[0], OWN_PREFIXES[1]];
        const NAMES: [&str; 2] = ["X-APPLE-DEFAULT-ALARM", "X-APPLE-TRAVEL-ADVISORY-BEHAVIOR"];
        let client = |line: &Line| {
            let name = line.entry.name.as_str().to_ascii_uppercase();
            line.field == Field::Other
                && (PREFIXES.iter().any(|p| name.starts_with(p)) || NAMES.contains(&name.as_str()))
        };
        self.lines.retain(|line| !client(line));
        let kept = own.into_iter().flat_map(|own| &own.lines);
        let kept = kept.filter(|line| client(line) && !is_mark(line));
        self.lines.extend(kept.cloned());
    }

    pub(crate) fn marked(&self, mark: Mark) -> bool {
        let names = mark.names();
        let found = |line: &Line| named(line.entry.name.as_str(), names);
        self.lines.iter().any(found)
    }

    pub(crate) fn mark(&mut self, mark: Mark, on: bool) {
        let names = mark.names();
        self.lines
            .retain(|line| !named(line.entry.name.as_str(), names));
        if on {
            let entry = ICalendarEntry::new(ICalendarProperty::Other(names[0].into()))
                .with_value(ICalendarValue::Text("TRUE".into()));
            self.lines.push(Line {
                entry,
                field: Field::Other,
            });
        }
    }

    /// The CANCELs that this copy took, on its master.
    pub(crate) fn cancelled(&self) -> Vec<Cancelled> {
        self.lines
            .iter()
            .filter_map(|line| Cancelled::read(&line.entry))
            .collect()
    }

    /// Keeps these CANCELs, the newest [`MAX_CANCELLED`], in place of the stored ones.
    pub(crate) fn set_cancelled(&mut self, mut records: Vec<Cancelled>) {
        self.lines
            .retain(|line| Cancelled::read(&line.entry).is_none());
        records.sort_by_key(|record| std::cmp::Reverse(record.version));
        records.truncate(MAX_CANCELLED);
        self.lines.extend(records.iter().map(|record| Line {
            entry: record.entry(),
            field: Field::Other,
        }));
    }

    /// Removes every property and parameter that `private` names, also on the organizer and
    /// the attendees and in the sub-components.
    pub(crate) fn strip(&mut self, private: &dyn Fn(&str) -> bool) {
        self.lines.retain(|line| !private(line.entry.name.as_str()));
        for line in &mut self.lines {
            line.entry.params.retain(|p| !private(p.name.as_str()));
        }
        let parsed = self.parsed.as_deref_mut();
        let people = parsed.into_iter().flat_map(|f| {
            f.organizer
                .iter_mut()
                .chain(f.attendees.iter_mut().map(|a| &mut a.person))
        });
        let own = self
            .organizer
            .iter_mut()
            .chain(self.attendees.iter_mut().map(|a| &mut a.person));
        for person in own.chain(people) {
            person.params.retain(|p| !private(p.name.as_str()));
        }
        for child in &mut self.children {
            child.strip(private);
        }
    }

    /// A THISANDFUTURE override that this calendar made from another one to keep its shift
    /// (`scope::own_occurrence`), and that the organizer may not have.
    pub(crate) fn is_local_carrier(&self) -> bool {
        self.this_and_future && self.marked(Mark::Carrier)
    }

    pub(crate) fn sequence_readable(&self) -> bool {
        !self.sequence_unreadable
    }

    pub(crate) fn has_stamp(&self) -> bool {
        self.lines
            .iter()
            .any(|line| line.entry.name == ICalendarProperty::Dtstamp)
    }

    pub(crate) fn set_this_and_future(&mut self, on: bool) {
        self.this_and_future = on;
    }

    /// Keeps the first DTSTAMP line only: an event has one (RFC 5545 3.6.1), and a server
    /// or another client could read a later one.
    pub(crate) fn keep_one_stamp(&mut self) {
        let mut first = true;
        self.lines
            .retain(|line| !is_stamp(line) || std::mem::take(&mut first));
    }

    /// Sets DTSTAMP: the time of an iTIP message, or of the last change of a stored event.
    /// Other DTSTAMP lines go.
    pub(crate) fn set_stamp(&mut self, ms: i64) -> Option<()> {
        let value = utc_value(utc_from_ms(ms)?);
        self.keep_one_stamp();
        let stamp = self.lines.iter_mut().find(|line| is_stamp(line));
        match stamp {
            Some(line) => line.entry.values = vec![value],
            None => self.lines.push(Line {
                entry: ICalendarEntry::new(ICalendarProperty::Dtstamp).with_value(value),
                field: Field::Other,
            }),
        }
        Some(())
    }

    /// Removes the sub-components (VALARM), which an iTIP REPLY does not carry.
    pub(crate) fn without_children(mut self) -> Self {
        self.children.clear();
        self
    }

    /// `None` when the VEVENT has no UID or no usable DTSTART. `master` is the anchor of the
    /// series that an override belongs to; without one, the event is its own anchor.
    pub(crate) fn from_component(
        component: &ICalendarComponent,
        children: Vec<Tree>,
        master: Option<&Anchor>,
        zones: &mut Zones,
    ) -> Option<Self> {
        let mut event = Self::new(
            String::new(),
            When::AllDay {
                start: String::new(),
                end: String::new(),
            },
        );
        event.children = children;
        let mut uid = None;
        let mut start = None;
        let mut end = None;
        let mut duration = None;
        let mut recurrence_id = None;
        let mut rules = Vec::new();
        // RDATE and EXDATE lines with their values; keys need the series' anchor.
        let mut dates: Vec<(usize, Vec<Stamp>)> = Vec::new();
        let mut seen = HashSet::new();
        for entry in &component.entries {
            // A second value of a single-value property stays as written.
            let first = seen.insert(entry.name.clone());
            let text = entry.values.first().and_then(ICalendarValue::as_text);
            let value = entry.values.first();
            let taken = |found: bool, field: Field| if found { field } else { Field::Other };
            let field = match (&entry.name, first) {
                (ICalendarProperty::Uid, true) => {
                    taken(set(&mut uid, text.map(str::to_owned)), Field::Uid)
                }
                (ICalendarProperty::Summary, true) => {
                    taken(set_text(&mut event.title, text), Field::Title)
                }
                (ICalendarProperty::Location, true) => {
                    taken(set_text(&mut event.location, text), Field::Location)
                }
                (ICalendarProperty::Description, true) => {
                    taken(set_text(&mut event.notes, text), Field::Notes)
                }
                (ICalendarProperty::Url, true) => taken(set_text(&mut event.url, text), Field::Url),
                (ICalendarProperty::Status, true) => {
                    let status = match value {
                        Some(ICalendarValue::Status(ICalendarStatus::Confirmed)) => {
                            Some(Status::Confirmed)
                        }
                        Some(ICalendarValue::Status(ICalendarStatus::Tentative)) => {
                            Some(Status::Tentative)
                        }
                        Some(ICalendarValue::Status(ICalendarStatus::Cancelled)) => {
                            Some(Status::Cancelled)
                        }
                        _ => None,
                    };
                    taken(status.map(|s| event.status = s).is_some(), Field::Status)
                }
                (ICalendarProperty::Sequence, true) => {
                    // An unreadable value is still the SEQUENCE: a raise writes one line.
                    (event.sequence, event.sequence_unreadable) = match value {
                        Some(ICalendarValue::Integer(n)) => match u32::try_from(*n) {
                            Ok(n) if n <= MAX_SEQUENCE => (n, false),
                            Ok(_) => (MAX_SEQUENCE, true),
                            Err(_) if *n > 0 => (MAX_SEQUENCE, true),
                            Err(_) => (0, true),
                        },
                        _ if text.is_some_and(|t| {
                            !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())
                        }) =>
                        {
                            (MAX_SEQUENCE, true)
                        }
                        _ => (0, true),
                    };
                    Field::Sequence
                }
                (ICalendarProperty::Dtstart, true) => {
                    taken(set(&mut start, stamp(entry)), Field::Start)
                }
                (ICalendarProperty::Dtend, true) => taken(set(&mut end, stamp(entry)), Field::End),
                (ICalendarProperty::Duration, true) => match value {
                    Some(ICalendarValue::Duration(d)) => {
                        taken(set(&mut duration, Some(d.clone())), Field::Duration)
                    }
                    _ => Field::Other,
                },
                (ICalendarProperty::RecurrenceId, true) => {
                    let found = set(&mut recurrence_id, stamp(entry));
                    event.this_and_future = found
                        && entry
                            .params
                            .iter()
                            .any(|p| p.name == ICalendarParameterName::Range);
                    taken(found, Field::RecurrenceId)
                }
                (ICalendarProperty::Rrule, _) => match value {
                    Some(ICalendarValue::RecurrenceRule(rule)) => {
                        rules.push(rule.as_ref().clone());
                        Field::Rule
                    }
                    _ => Field::Other,
                },
                (ICalendarProperty::Rdate, _) => {
                    dates.push((event.lines.len(), stamps(entry)));
                    Field::Rdate(Vec::new())
                }
                (ICalendarProperty::Exdate, _) => {
                    dates.push((event.lines.len(), stamps(entry)));
                    Field::Exdate(Vec::new())
                }
                (ICalendarProperty::Organizer, true) => {
                    let organizer = Person::from_entry(entry).map(|(p, _)| p);
                    taken(set(&mut event.organizer, organizer), Field::Organizer)
                }
                (ICalendarProperty::Attendee, _) => match Person::from_entry(entry) {
                    Some((person, status)) => {
                        let field = Field::Attendee(person.email.to_lowercase());
                        event.attendees.push(Attendee { person, status });
                        field
                    }
                    None => Field::Other,
                },
                _ => Field::Other,
            };
            event.lines.push(Line {
                entry: entry.clone(),
                field,
            });
        }
        event.uid = uid.filter(|uid| !uid.is_empty())?;
        let start = start?;
        event.when = event.when_from(&start, end.as_ref(), duration.as_ref(), zones)?;
        let own = Anchor::of(&event.when)?;
        let key = |anchor: &Anchor, stamp: &Stamp, zones: &mut Zones| {
            anchor.key(stamp, zones).map(|k| k.to_string())
        };
        event.recurrence_id = match &recurrence_id {
            Some(id) => Some(key(master.unwrap_or(&own), id, zones)?),
            None => None,
        };
        // An RDATE without a readable date adds no occurrence: it makes no series.
        let has_rdate = dates.iter().any(|(i, values)| {
            matches!(event.lines[*i].field, Field::Rdate(_)) && !values.is_empty()
        });
        if !rules.is_empty() || has_rdate {
            let mut recurrence = Recurrence::default();
            for mut rule in rules {
                let until = rule.until.as_ref().and_then(Stamp::from_until);
                if let Some(key) = until.and_then(|u| own.until(&u, zones)) {
                    rule.until = until_value(key);
                }
                recurrence.rrule.push(rule.to_string());
            }
            for (index, values) in dates {
                let keys: Vec<String> = values.iter().filter_map(|s| key(&own, s, zones)).collect();
                match &mut event.lines[index].field {
                    Field::Rdate(slot) => {
                        recurrence.rdate.extend(keys.iter().cloned());
                        *slot = keys;
                    }
                    Field::Exdate(slot) => {
                        recurrence.exdate.extend(keys.iter().cloned());
                        *slot = keys;
                    }
                    _ => {}
                }
            }
            event.recurrence = Some(recurrence);
        } else {
            // EXDATE without a rule removes nothing; keep it as written.
            for (index, _) in dates {
                event.lines[index].field = Field::Other;
            }
        }
        event.parsed = Some(Box::new(event.fields()));
        Some(event)
    }

    fn fields(&self) -> Fields {
        Fields {
            uid: self.uid.clone(),
            recurrence_id: self.recurrence_id.clone(),
            this_and_future: self.this_and_future,
            title: self.title.clone(),
            when: self.when.clone(),
            recurrence: self.recurrence.clone(),
            status: self.status,
            sequence: self.sequence,
            organizer: self.organizer.clone(),
            attendees: self.attendees.clone(),
            location: self.location.clone(),
            notes: self.notes.clone(),
            url: self.url.clone(),
        }
    }

    fn when_from(
        &mut self,
        start: &Stamp,
        end: Option<&Stamp>,
        duration: Option<&ICalendarDuration>,
        zones: &mut Zones,
    ) -> Option<When> {
        if let Stamp::Date(first) = start {
            let last = match (end, duration) {
                (Some(Stamp::Date(last)), _) => Some(*last),
                (_, Some(d)) if !d.neg => first.checked_add_days(chrono::Days::new(
                    u64::from(d.weeks) * 7 + u64::from(d.days),
                )),
                _ => None,
            };
            let last = last.filter(|last| last > first).or(first.succ_opt())?;
            return Some(When::AllDay {
                start: date_to_string(*first),
                end: date_to_string(last),
            });
        }
        let (zone_name, tz) = match start {
            Stamp::Utc(_) => ("UTC".to_owned(), TimeZone::UTC),
            Stamp::Local(_, Some(tzid)) => match zones.resolve(tzid) {
                Some(name) => {
                    self.written = Written::Tzid {
                        tzid: tzid.clone(),
                        zone: name.clone(),
                    };
                    let tz = zone(&name)?;
                    (name, tz)
                }
                None => zones.floating_zone(),
            },
            Stamp::Local(_, None) => {
                let (name, tz) = zones.floating_zone();
                self.written = Written::Floating { zone: name.clone() };
                (name, tz)
            }
            Stamp::Date(_) => return None,
        };
        let begin = instant(start, &tz, zones)?;
        let finish = match (end, duration) {
            (Some(end), _) => instant(end, &tz, zones),
            (None, Some(d)) => add_duration(begin, d, &tz),
            (None, None) => Some(begin),
        }
        .filter(|finish| *finish >= begin)
        .unwrap_or(begin);
        Some(When::Timed {
            start: begin,
            end: finish,
            timezone: zone_name,
        })
    }

    fn zone(&self) -> Option<TimeZone> {
        match &self.when {
            When::Timed { timezone, .. } => zone(timezone),
            When::AllDay { .. } => None,
        }
    }

    fn form(&self) -> Form {
        let When::Timed { timezone, .. } = &self.when else {
            return Form::Floating;
        };
        match &self.written {
            Written::Tzid { tzid, zone } if zone == timezone => Form::Tzid(tzid.clone()),
            Written::Floating { zone } if zone == timezone => Form::Floating,
            _ if timezone == "UTC" || timezone == "Etc/UTC" => Form::Utc,
            _ => Form::Tzid(timezone.clone()),
        }
    }

    /// A DATE or DATE-TIME property with `keys`, in the form of the event's start.
    fn times(&self, property: ICalendarProperty, keys: &[Key]) -> Option<ICalendarEntry> {
        let form = self.form();
        let tz = self.zone();
        let mut entry = ICalendarEntry::new(property);
        for key in keys {
            entry.values.push(match (key, &form, &tz) {
                (Key::Date(date), _, _) => date_value(*date),
                (Key::Instant(ms), Form::Utc, _) | (Key::Instant(ms), _, None) => {
                    utc_value(utc_from_ms(*ms)?)
                }
                (Key::Instant(ms), _, Some(tz)) => local_value(wall(*ms, tz)?),
            });
        }
        match (keys.first(), &form, &tz) {
            (Some(Key::Date(_)), _, _) => entry.add_param(ICalendarParameter::new(
                ICalendarParameterName::Value,
                ICalendarValueType::Date,
            )),
            (Some(Key::Instant(_)), Form::Tzid(tzid), Some(_)) => entry.add_param(
                ICalendarParameter::new(ICalendarParameterName::Tzid, tzid.clone()),
            ),
            _ => {}
        }
        Some(entry)
    }

    /// An RRULE. RFC 5545 3.3.10: the UNTIL of a floating series is a floating time.
    fn rule_entry(&self, text: &str) -> Option<ICalendarEntry> {
        let Some(ICalendarValue::RecurrenceRule(mut rule)) = parse_rule(text) else {
            return None;
        };
        if let (Form::Floating, Some(tz), Some(until)) = (self.form(), self.zone(), &mut rule.until)
            && let Some(Key::Instant(ms)) = until_key(until)
        {
            *until = local_time(wall(ms, &tz)?);
        }
        Some(
            ICalendarEntry::new(ICalendarProperty::Rrule)
                .with_value(ICalendarValue::RecurrenceRule(rule)),
        )
    }

    /// Every typed field as new entries, in the order of a new VEVENT. `None` when `when` or
    /// a key does not parse.
    fn fresh(&self) -> Option<Vec<(Field, ICalendarEntry)>> {
        let keys = |texts: &[String]| {
            texts
                .iter()
                .map(|t| Key::parse(t))
                .collect::<Option<Vec<_>>>()
        };
        let (start, end) = match &self.when {
            When::Timed { start, end, .. } => (Key::Instant(*start), Key::Instant(*end)),
            When::AllDay { start, end } => (
                Key::Date(date_from_string(start)?),
                Key::Date(date_from_string(end)?),
            ),
        };
        let text =
            |property, value: &str| ICalendarEntry::new(property).with_value(value.to_owned());
        let mut out = vec![(Field::Uid, text(ICalendarProperty::Uid, &self.uid))];
        if let Some(id) = &self.recurrence_id {
            let mut entry = self.times(ICalendarProperty::RecurrenceId, &[Key::parse(id)?])?;
            if self.this_and_future {
                entry.add_param(ICalendarParameter::new(
                    ICalendarParameterName::Range,
                    ICalendarParameterValue::Bool(true),
                ));
            }
            out.push((Field::RecurrenceId, entry));
        }
        out.push((
            Field::Start,
            self.times(ICalendarProperty::Dtstart, &[start])?,
        ));
        out.push((Field::End, self.times(ICalendarProperty::Dtend, &[end])?));
        if let Some(recurrence) = &self.recurrence {
            for rule in &recurrence.rrule {
                out.push((Field::Rule, self.rule_entry(rule)?));
            }
            if !recurrence.rdate.is_empty() {
                let entry = self.times(ICalendarProperty::Rdate, &keys(&recurrence.rdate)?)?;
                out.push((Field::Rdate(recurrence.rdate.clone()), entry));
            }
            if !recurrence.exdate.is_empty() {
                let entry = self.times(ICalendarProperty::Exdate, &keys(&recurrence.exdate)?)?;
                out.push((Field::Exdate(recurrence.exdate.clone()), entry));
            }
        }
        if !self.title.is_empty() {
            out.push((Field::Title, text(ICalendarProperty::Summary, &self.title)));
        }
        out.push((
            Field::Status,
            ICalendarEntry::new(ICalendarProperty::Status).with_value(match self.status {
                Status::Confirmed => ICalendarStatus::Confirmed,
                Status::Tentative => ICalendarStatus::Tentative,
                Status::Cancelled => ICalendarStatus::Cancelled,
            }),
        ));
        out.push((
            Field::Sequence,
            ICalendarEntry::new(ICalendarProperty::Sequence).with_value(i64::from(self.sequence)),
        ));
        if let Some(organizer) = &self.organizer {
            out.push((
                Field::Organizer,
                organizer.to_entry(ICalendarProperty::Organizer, None),
            ));
        }
        for attendee in &self.attendees {
            out.push((
                Field::Attendee(attendee.person.email.to_lowercase()),
                attendee
                    .person
                    .to_entry(ICalendarProperty::Attendee, Some(attendee.status)),
            ));
        }
        for (field, property, value) in [
            (Field::Location, ICalendarProperty::Location, &self.location),
            (Field::Notes, ICalendarProperty::Description, &self.notes),
            (Field::Url, ICalendarProperty::Url, &self.url),
        ] {
            if !value.is_empty() {
                out.push((field, text(property, value)));
            }
        }
        Some(out)
    }

    /// Whether a field differs from its parsed value. RDATE, EXDATE and DURATION lines are
    /// compared by their values in [`Event::to_component`].
    fn changed(&self, field: &Field, was: &Fields) -> bool {
        let rules = |r: &Option<Recurrence>| r.as_ref().map(|r| r.rrule.clone());
        let find = |list: &[Attendee], email: &str| {
            list.iter()
                .find(|a| a.person.email.eq_ignore_ascii_case(email))
                .cloned()
        };
        match field {
            Field::Other | Field::Duration | Field::Rdate(_) | Field::Exdate(_) => false,
            Field::Uid => self.uid != was.uid,
            Field::RecurrenceId => {
                self.recurrence_id != was.recurrence_id
                    || self.this_and_future != was.this_and_future
            }
            Field::Start => edge(&self.when, false) != edge(&was.when, false),
            Field::End => edge(&self.when, true) != edge(&was.when, true),
            Field::Rule => rules(&self.recurrence) != rules(&was.recurrence),
            Field::Title => self.title != was.title,
            Field::Status => self.status != was.status,
            Field::Sequence => self.sequence != was.sequence,
            Field::Organizer => self.organizer != was.organizer,
            Field::Attendee(email) => find(&self.attendees, email) != find(&was.attendees, email),
            Field::Location => self.location != was.location,
            Field::Notes => self.notes != was.notes,
            Field::Url => self.url != was.url,
        }
    }

    /// Whether a line names no TZID or the one its start was read in: a TZID that mapped to
    /// no zone (no VTIMEZONE, an unknown name) is written again in the event's zone.
    fn names_known_zone(&self, entry: &ICalendarEntry) -> bool {
        match (entry.tz_id(), &self.written) {
            (None, _) => true,
            (Some(named), Written::Tzid { tzid, .. }) => named == tzid,
            (Some(_), _) => false,
        }
    }

    /// The VEVENT entries and its sub-components. A parsed event keeps every line of an
    /// unchanged field as written; a new one is written in full. `None` when `when` or a key
    /// does not parse.
    pub(crate) fn to_component(&self) -> Option<(Vec<ICalendarEntry>, &[Tree])> {
        let fresh = self.fresh()?;
        let Some(was) = &self.parsed else {
            let mut entries: Vec<ICalendarEntry> = fresh.into_iter().map(|(_, e)| e).collect();
            if !self.has_stamp() {
                // RFC 5545 3.6.1: every VEVENT has a DTSTAMP.
                let now = utc_from_ms(chrono::Utc::now().timestamp_millis())?;
                entries.push(
                    ICalendarEntry::new(ICalendarProperty::Dtstamp).with_value(utc_value(now)),
                );
            }
            entries.extend(self.lines.iter().map(|line| line.entry.clone()));
            return Some((entries, &self.children));
        };
        let empty = Recurrence::default();
        let recurrence = self.recurrence.as_ref().unwrap_or(&empty);
        let mut out = Vec::new();
        // Fields whose lines are written; the others that changed are added at the end.
        let mut placed: Vec<Field> = Vec::new();
        // RDATE and EXDATE keys that a kept line holds.
        let mut held: Vec<&String> = Vec::new();
        for line in &self.lines {
            let named = self.names_known_zone(&line.entry);
            match &line.field {
                Field::Other => out.push(line.entry.clone()),
                Field::Rdate(keys) | Field::Exdate(keys) => {
                    let current = match line.field {
                        Field::Rdate(_) => &recurrence.rdate,
                        _ => &recurrence.exdate,
                    };
                    let kept: Vec<&String> = keys.iter().filter(|k| current.contains(k)).collect();
                    held.extend(kept.iter().copied());
                    if kept.len() == keys.len() && named {
                        out.push(line.entry.clone());
                    } else if !kept.is_empty() {
                        let keys: Vec<Key> = kept.iter().filter_map(|k| Key::parse(k)).collect();
                        let entry = self.times(line.entry.name.clone(), &keys)?;
                        out.push(merged(entry, &line.entry));
                    }
                }
                Field::Duration => {
                    placed.push(Field::End);
                    let unchanged =
                        !self.changed(&Field::Start, was) && !self.changed(&Field::End, was);
                    let fits = match line.entry.values.first() {
                        Some(ICalendarValue::Duration(d)) => fits(d, &self.when),
                        _ => false,
                    };
                    if unchanged || fits {
                        out.push(line.entry.clone());
                    } else {
                        let entry = ICalendarEntry::new(ICalendarProperty::Duration)
                            .with_value(ICalendarValue::Duration(duration_of(&self.when)?));
                        out.push(merged(entry, &line.entry));
                    }
                }
                field if named && !self.changed(field, was) => {
                    placed.push(field.clone());
                    out.push(line.entry.clone());
                }
                field if placed.contains(field) => {}
                field => {
                    placed.push(field.clone());
                    let person = matches!(field, Field::Organizer | Field::Attendee(_));
                    for (index, (_, entry)) in fresh.iter().filter(|(f, _)| f == field).enumerate()
                    {
                        let mut entry = match index == 0 && !person {
                            true => merged(entry.clone(), &line.entry),
                            false => entry.clone(),
                        };
                        // An override made from a THISANDFUTURE one changes itself only.
                        if *field == Field::RecurrenceId && !self.this_and_future {
                            entry
                                .params
                                .retain(|p| p.name != ICalendarParameterName::Range);
                        }
                        out.push(entry);
                    }
                }
            }
        }
        for (field, entry) in fresh {
            match &field {
                Field::Rdate(keys) | Field::Exdate(keys) => {
                    let new: Vec<Key> = keys
                        .iter()
                        .filter(|k| !held.contains(k))
                        .filter_map(|k| Key::parse(k))
                        .collect();
                    if !new.is_empty() {
                        out.push(self.times(entry.name.clone(), &new)?);
                    }
                }
                _ if placed.contains(&field) || !self.changed(&field, was) => {}
                _ => out.push(entry),
            }
        }
        Some((out, &self.children))
    }
}

/// A new entry with the parameters of the line it replaces that the writer does not set
/// (`LANGUAGE`, `ALTREP`, `RANGE`, `X-…`).
fn merged(mut entry: ICalendarEntry, original: &ICalendarEntry) -> ICalendarEntry {
    for param in &original.params {
        let own = matches!(
            param.name,
            ICalendarParameterName::Tzid | ICalendarParameterName::Value
        );
        if !own && !entry.params.iter().any(|p| p.name == param.name) {
            entry.params.push(param.clone());
        }
    }
    entry
}

fn edge(when: &When, end: bool) -> Edge<'_> {
    match when {
        When::Timed {
            start,
            end: finish,
            timezone,
        } => Edge::Instant(if end { *finish } else { *start }, timezone),
        When::AllDay { start, end: finish } => Edge::Date(if end { finish } else { start }),
    }
}

/// Whether a DURATION still gives the end of `when` from its start.
fn fits(d: &ICalendarDuration, when: &When) -> bool {
    match when {
        When::Timed {
            start,
            end,
            timezone,
        } => zone(timezone).and_then(|tz| add_duration(*start, d, &tz)) == Some(*end),
        When::AllDay { start, end } => {
            let days = i64::from(d.weeks) * 7 + i64::from(d.days);
            let whole = !d.neg && d.hours == 0 && d.minutes == 0 && d.seconds == 0;
            let length = date_from_string(start)
                .zip(date_from_string(end))
                .map(|(start, end)| (end - start).num_days());
            whole && length == Some(days)
        }
    }
}

/// The length of `when`: whole days for dates, exact hours, minutes and seconds for times.
fn duration_of(when: &When) -> Option<ICalendarDuration> {
    let mut duration = ICalendarDuration::default();
    match when {
        When::Timed { start, end, .. } => {
            let seconds = u32::try_from((end - start).max(0) / 1000).ok()?;
            duration.hours = seconds / 3600;
            duration.minutes = seconds % 3600 / 60;
            duration.seconds = seconds % 60;
        }
        When::AllDay { start, end } => {
            let days = (date_from_string(end)? - date_from_string(start)?).num_days();
            duration.days = u32::try_from(days).ok()?;
        }
    }
    Some(duration)
}

impl Stamp {
    fn from_until(until: &calcard::common::PartialDateTime) -> Option<Self> {
        let entry = ICalendarEntry::new(ICalendarProperty::Dtstart)
            .with_value(ICalendarValue::PartialDateTime(Box::new(until.clone())));
        stamp(&entry)
    }
}

/// What RECURRENCE-ID, RDATE, EXDATE and UNTIL values are read against: RFC 5545 gives them
/// the value type of the master's DTSTART. An override that moves a timed occurrence to a
/// whole day (or back) still names the occurrence in the master's terms.
pub(crate) struct Anchor {
    /// `None`: a date series.
    zone: Option<TimeZone>,
    /// The wall-clock time of the master's start: a date names the occurrence at that time.
    time: NaiveTime,
}

impl Anchor {
    pub(crate) fn of(when: &When) -> Option<Self> {
        match when {
            When::AllDay { .. } => Some(Self {
                zone: None,
                time: NaiveTime::MIN,
            }),
            When::Timed {
                start, timezone, ..
            } => {
                let tz = zone(timezone)?;
                Some(Self {
                    time: wall(*start, &tz)?.time(),
                    zone: Some(tz),
                })
            }
        }
    }

    /// A date for a date series (a time gives its own wall-clock date), an instant for a timed
    /// one (a date takes the master's start time, a floating time the master's zone).
    fn key(&self, stamp: &Stamp, zones: &mut Zones) -> Option<Key> {
        match (&self.zone, stamp) {
            (None, Stamp::Date(date)) => Some(Key::Date(*date)),
            (None, Stamp::Local(time, _)) => Some(Key::Date(time.date())),
            (None, Stamp::Utc(time)) => {
                let floating = zones.floating_zone().1;
                Some(Key::Date(wall(ms_of(*time), &floating)?.date()))
            }
            (Some(tz), Stamp::Date(date)) => {
                Some(Key::Instant(resolve(date.and_time(self.time), tz)?))
            }
            (Some(tz), stamp) => Some(Key::Instant(instant(stamp, tz, zones)?)),
        }
    }

    /// An UNTIL: as [`Anchor::key`], but a date in a timed series is the end of that day.
    fn until(&self, stamp: &Stamp, zones: &mut Zones) -> Option<Key> {
        match (&self.zone, stamp) {
            (Some(tz), Stamp::Date(date)) => {
                Some(Key::Instant(resolve(date.and_hms_opt(23, 59, 59)?, tz)?))
            }
            _ => self.key(stamp, zones),
        }
    }
}

fn instant(stamp: &Stamp, tz: &TimeZone, zones: &mut Zones) -> Option<i64> {
    match stamp {
        Stamp::Utc(time) => Some(ms_of(*time)),
        Stamp::Local(time, tzid) => {
            let named = tzid
                .as_deref()
                .and_then(|tzid| zones.resolve(tzid))
                .and_then(|name| zone(&name));
            resolve(*time, named.as_ref().unwrap_or(tz))
        }
        Stamp::Date(date) => resolve(midnight(*date), tz),
    }
}

/// RFC 5545 3.3.6: weeks and days are nominal (the wall clock), hours and less are exact.
fn add_duration(start: i64, d: &ICalendarDuration, tz: &TimeZone) -> Option<i64> {
    let days = i64::from(d.weeks) * 7 + i64::from(d.days);
    let exact = i64::from(d.hours) * 3600 + i64::from(d.minutes) * 60 + i64::from(d.seconds);
    let sign = if d.neg { -1 } else { 1 };
    let moved = match days {
        0 => start,
        _ => resolve(
            wall(start, tz)?.checked_add_signed(Duration::try_days(sign * days)?)?,
            tz,
        )?,
    };
    moved.checked_add(sign * exact * 1000)
}

pub(crate) fn until_value(key: Key) -> Option<calcard::common::PartialDateTime> {
    match key {
        Key::Date(date) => Some(date_time(date)),
        Key::Instant(ms) => Some(utc_time(utc_from_ms(ms)?)),
    }
}

/// Takes the first value of a single-value property; `false` keeps the entry as written.
fn set<T>(slot: &mut Option<T>, value: Option<T>) -> bool {
    let found = value.is_some();
    if found {
        *slot = value;
    }
    found
}

fn set_text(slot: &mut String, value: Option<&str>) -> bool {
    value.map(|text| *slot = text.to_owned()).is_some()
}
