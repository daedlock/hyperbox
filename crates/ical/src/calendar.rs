//! iCalendar documents: parse bytes into [`Object`]s (one per UID: a master and its
//! overrides) and build an object back into a VCALENDAR.

use crate::event::{Anchor, Event};
use crate::time::{date_from_string, local_value, utc_from_ms, zone};
use crate::tz::{self, Budget, VTimezone, to_iana};
use calcard::common::PartialDateTime;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarMethod,
    ICalendarParameter, ICalendarProperty, ICalendarValue, Uri,
};
use calcard::{Entry, Parser};
use chrono::Datelike;
use hyperbox_core::contract::calendar::When;
use jiff::tz::TimeZone;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Everything with one UID: the series master (or the single event) and the overrides of its
/// occurrences. A CalDAV resource is one object; an `.ics` export holds many.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub uid: String,
    /// `None` when the server sent only overrides (an invitation to one occurrence).
    pub master: Option<Event>,
    pub overrides: Vec<Event>,
    /// VCALENDAR properties other than VERSION, PRODID and METHOD (X-WR-CALNAME, CALSCALE…).
    calendar: Vec<ICalendarEntry>,
    /// The VTIMEZONEs of the source, written back for the TZIDs that the events still name.
    timezones: Vec<Tree>,
    /// Top-level components other than VEVENT and VTIMEZONE (VTODO, X-…), kept as written.
    components: Vec<Tree>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub objects: Vec<Object>,
    /// VEVENTs without a UID or a usable DTSTART, and second masters of one UID.
    pub skipped: usize,
    /// TZIDs read with a fixed offset in place of their VTIMEZONE's rules, so without daylight
    /// saving time: rules that match no zone, rules that are not matched (not YEARLY, too
    /// many), or more rule sets than one parse matches. The UI says "time zone approximated".
    pub approximated: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The bytes hold no VCALENDAR.
    NotCalendar,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The data is not an iCalendar object.")
    }
}

impl std::error::Error for ParseError {}

/// A component with its sub-components, outside the flat calcard list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tree {
    component: ICalendarComponent,
    children: Vec<Tree>,
}

const PRODID: &str = "-//Hyperbox//Hyperbox Calendar//EN";
/// iCalendar nests three levels (VCALENDAR > VEVENT > VALARM); deeper input is hostile.
const MAX_DEPTH: usize = 8;

/// Parses CRLF or LF line ends, folded lines and broken input; never panics. Floating times
/// (no TZID, no `Z`) are read in the calendar's X-WR-TIMEZONE, else in `floating` (an IANA
/// name: the calendar's own zone); an unknown TZID without a VTIMEZONE is read the same way.
pub fn parse(bytes: &[u8], floating: &str) -> Result<Parsed, ParseError> {
    let text = String::from_utf8_lossy(bytes);
    let documents = documents(&text);
    if documents.is_empty() {
        return Err(ParseError::NotCalendar);
    }
    let mut parsed = Parsed::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut budget = Budget::new(RULE_MATCHES);
    for document in &documents {
        let Some(root) = document.components.first() else {
            continue;
        };
        let calendar: Vec<ICalendarEntry> = root
            .entries
            .iter()
            .filter(|entry| {
                !matches!(
                    entry.name,
                    ICalendarProperty::Version
                        | ICalendarProperty::Prodid
                        | ICalendarProperty::Method
                )
            })
            .cloned()
            .collect();
        let wr_zone = root
            .entries
            .iter()
            .find(|e| e.name.as_str().eq_ignore_ascii_case("X-WR-TIMEZONE"))
            .and_then(|e| e.values.first())
            .and_then(ICalendarValue::as_text)
            .and_then(|name| to_iana(name, None));
        let mut zones = Zones::new(document, wr_zone.as_deref().unwrap_or(floating), budget);
        let timezones: Vec<Tree> = root
            .component_ids
            .iter()
            .filter(|id| {
                document
                    .components
                    .get(**id as usize)
                    .is_some_and(|c| c.component_type == ICalendarComponentType::VTimezone)
            })
            .filter_map(|id| tree(document, *id, 0))
            .collect();
        // VEVENTs by UID in their order, and the other top-level components (VTODO, X-…).
        // A map finds a UID's group: a list search made 50,000 UIDs take 7 s.
        let mut groups: Vec<(&str, Vec<u32>)> = Vec::new();
        let mut group_of: HashMap<&str, usize> = HashMap::new();
        let mut others = Vec::new();
        for id in &root.component_ids {
            let Some(component) = document.components.get(*id as usize) else {
                continue;
            };
            match (&component.component_type, component.uid()) {
                (ICalendarComponentType::VTimezone, _) => {}
                (ICalendarComponentType::VEvent, Some(uid)) if !uid.is_empty() => {
                    match group_of.get(uid) {
                        Some(slot) => groups[*slot].1.push(*id),
                        None => {
                            group_of.insert(uid, groups.len());
                            groups.push((uid, vec![*id]));
                        }
                    }
                }
                (ICalendarComponentType::VEvent, _) => parsed.skipped += 1,
                _ => others.push(*id),
            }
        }
        let mut here = Vec::new();
        let mut in_here = HashSet::new();
        for (uid, ids) in groups {
            let known = index.get(uid).map(|slot| &parsed.objects[*slot]);
            // The master first: its start anchors the RECURRENCE-IDs of the overrides.
            let (overrides, masters): (Vec<&ICalendarComponent>, Vec<&ICalendarComponent>) = ids
                .iter()
                .filter_map(|id| document.components.get(*id as usize))
                .partition(|component| component.is_recurrence_override());
            let mut master = None;
            for component in &masters {
                let free = master.is_none() && known.is_none_or(|o| o.master.is_none());
                let children = children(document, component);
                match Event::from_component(component, children, None, &mut zones) {
                    Some(event) if free => master = Some(event),
                    _ => parsed.skipped += 1,
                }
            }
            let anchor = master
                .as_ref()
                .or(known.and_then(|o| o.master.as_ref()))
                .and_then(|m| Anchor::of(&m.when));
            let mut changed = Vec::new();
            for component in &overrides {
                let children = children(document, component);
                match Event::from_component(component, children, anchor.as_ref(), &mut zones) {
                    Some(event) => changed.push(event),
                    None => parsed.skipped += 1,
                }
            }
            if master.is_none() && changed.is_empty() {
                continue;
            }
            let slot = *index.entry(uid.to_owned()).or_insert_with(|| {
                parsed.objects.push(Object {
                    uid: uid.to_owned(),
                    master: None,
                    overrides: Vec::new(),
                    calendar: calendar.clone(),
                    timezones: Vec::new(),
                    components: Vec::new(),
                });
                parsed.objects.len() - 1
            });
            if in_here.insert(slot) {
                here.push(slot);
            }
            let object = &mut parsed.objects[slot];
            for component in masters.iter().chain(&overrides) {
                object.keep_timezones(component, &timezones);
            }
            if master.is_some() {
                object.master = master;
            }
            object.overrides.extend(changed);
        }
        // Another component goes with the object of its UID; one without a UID (an X-
        // component) goes with every object of this document.
        for id in others {
            let (Some(component), Some(kept)) =
                (document.components.get(id as usize), tree(document, id, 0))
            else {
                continue;
            };
            let owners: Vec<usize> = match component.uid() {
                Some(uid) => index
                    .get(uid)
                    .copied()
                    .filter(|s| in_here.contains(s))
                    .into_iter()
                    .collect(),
                None => here.clone(),
            };
            for slot in owners {
                let object = &mut parsed.objects[slot];
                object.keep_timezones(component, &timezones);
                object.components.push(kept.clone());
            }
        }
        budget = zones.budget;
        for tzid in zones.approximated {
            if !parsed.approximated.contains(&tzid) {
                parsed.approximated.push(tzid);
            }
        }
    }
    Ok(parsed)
}

fn children(document: &ICalendar, component: &ICalendarComponent) -> Vec<Tree> {
    component
        .component_ids
        .iter()
        .filter_map(|child| tree(document, *child, 1))
        .collect()
}

impl Object {
    pub fn new(master: Event) -> Self {
        Self {
            uid: master.uid.clone(),
            master: Some(master),
            overrides: Vec::new(),
            calendar: Vec::new(),
            timezones: Vec::new(),
            components: Vec::new(),
        }
    }

    /// A new object with these events, the calendar properties and the VTIMEZONEs of this
    /// one, and none of its other components: the series that a split starts, or the events
    /// of an iTIP message.
    pub(crate) fn with_events(&self, master: Option<Event>, overrides: Vec<Event>) -> Self {
        let uid = master
            .iter()
            .chain(&overrides)
            .next()
            .map(|e| e.uid.clone());
        Self {
            uid: uid.unwrap_or_else(|| self.uid.clone()),
            master,
            overrides,
            calendar: self.calendar.clone(),
            timezones: self.timezones.clone(),
            components: Vec::new(),
        }
    }

    /// Keeps the receiver's own object data on an incoming copy: the calendar properties when
    /// it has none, the receiver's other components (never the sender's: a VTODO of the same
    /// UID can hold an EMAIL alarm), and the VTIMEZONEs of other TZIDs.
    pub(crate) fn keep_own(&mut self, stored: &Object) {
        if self.calendar.is_empty() {
            self.calendar = stored.calendar.clone();
        }
        self.components = stored.components.clone();
        for zone in &stored.timezones {
            let name = tzid(&zone.component);
            if !self.timezones.iter().any(|t| tzid(&t.component) == name) {
                self.timezones.push(zone.clone());
            }
        }
    }

    /// Removes every property and parameter that `private` names: in the events, the
    /// calendar properties and the other components.
    pub(crate) fn strip(&mut self, private: &dyn Fn(&str) -> bool) {
        for event in self.master.iter_mut().chain(&mut self.overrides) {
            event.strip(private);
        }
        strip_entries(&mut self.calendar, private);
        for tree in self.timezones.iter_mut().chain(&mut self.components) {
            tree.strip(private);
        }
    }

    /// Keeps the source VTIMEZONEs that a component names, each once.
    fn keep_timezones(&mut self, component: &ICalendarComponent, timezones: &[Tree]) {
        for named in component.entries.iter().filter_map(ICalendarEntry::tz_id) {
            let source = timezones.iter().find(|t| tzid(&t.component) == Some(named));
            let kept = self
                .timezones
                .iter()
                .any(|t| tzid(&t.component) == Some(named));
            if let (Some(source), false) = (source, kept) {
                self.timezones.push(source.clone());
            }
        }
    }

    /// The years a written VTIMEZONE covers: the events' years, and 20 more from now for a
    /// series (its end is in its rule).
    fn years(&self) -> (i32, i32) {
        let events = self.master.iter().chain(&self.overrides);
        let years: Vec<i32> = events
            .flat_map(|event| match &event.when {
                When::Timed { start, end, .. } => [*start, *end]
                    .iter()
                    .filter_map(|ms| utc_from_ms(*ms).map(|t| t.year()))
                    .collect::<Vec<_>>(),
                When::AllDay { start, end } => [start, end]
                    .iter()
                    .filter_map(|date| date_from_string(date).map(|d| d.year()))
                    .collect(),
            })
            .collect();
        let now = chrono::Utc::now().year();
        let first = years.iter().copied().min().unwrap_or(now);
        let last = years.iter().copied().max().unwrap_or(now);
        let series = self.master.as_ref().is_some_and(|m| m.recurrence.is_some());
        (
            first - 1,
            if series { last.max(now) + 20 } else { last + 1 },
        )
    }

    /// The object as one VCALENDAR with CRLF line ends and folded lines. Every TZID it names
    /// has a VTIMEZONE: the source's own, else one made from the IANA zone. `None` when an
    /// event holds a time or a rule that does not parse.
    pub fn to_ics(&self) -> Option<String> {
        self.write(None)
    }

    /// [`Object::to_ics`] with an iTIP METHOD (RFC 5546).
    pub(crate) fn write(&self, method: Option<ICalendarMethod>) -> Option<String> {
        let mut out = ICalendar {
            components: vec![ICalendarComponent {
                component_type: ICalendarComponentType::VCalendar,
                entries: vec![
                    ICalendarEntry::new(ICalendarProperty::Version).with_value("2.0"),
                    ICalendarEntry::new(ICalendarProperty::Prodid).with_value(PRODID),
                ],
                component_ids: Vec::new(),
            }],
        };
        if let Some(method) = method {
            out.components[0].entries.push(
                ICalendarEntry::new(ICalendarProperty::Method)
                    .with_value(ICalendarValue::Method(method)),
            );
        }
        out.components[0]
            .entries
            .extend(self.calendar.iter().cloned());
        let mut events = Vec::new();
        for event in self.master.iter().chain(&self.overrides) {
            events.push(event.to_component()?);
        }
        let mut named: Vec<&str> = Vec::new();
        let entries = events
            .iter()
            .flat_map(|(entries, _)| entries)
            .chain(self.components.iter().flat_map(|c| &c.component.entries));
        for tzid in entries.filter_map(ICalendarEntry::tz_id) {
            if !named.contains(&tzid) {
                named.push(tzid);
            }
        }
        let (first, last) = self.years();
        for name in named {
            match self
                .timezones
                .iter()
                .find(|t| tzid(&t.component) == Some(name))
            {
                Some(source) => push(&mut out, source, 0),
                None => {
                    let made =
                        to_iana(name, None).and_then(|zone| written(name, &zone, first, last));
                    if let Some(made) = made {
                        push(&mut out, &made, 0);
                    }
                }
            }
        }
        for (entries, children) in events {
            let event = Tree {
                component: ICalendarComponent {
                    component_type: ICalendarComponentType::VEvent,
                    entries,
                    component_ids: Vec::new(),
                },
                children: children.to_vec(),
            };
            push(&mut out, &event, 0);
        }
        for component in &self.components {
            push(&mut out, component, 0);
        }
        let mut text = String::new();
        write_component(&out, 0, &mut text);
        Some(printable(&text).into_owned())
    }
}

/// The text without control characters: RFC 5545 has none, XML 1.0 cannot carry them, and a
/// CalDAV server refuses the whole event for one. The vertical tab and the form feed, a soft
/// line break in a text from a word processor, become a space. Read this way too, so that each
/// check of a message sees the lines that Hyperbox then writes.
fn printable(text: &str) -> Cow<'_, str> {
    let refused = |c: char| {
        c.is_ascii_control() && !matches!(c, '\r' | '\n' | '\t')
            || matches!(c, '\u{fffe}' | '\u{ffff}')
    };
    if !text.contains(refused) {
        return Cow::Borrowed(text);
    }
    let kept = text.chars().filter_map(|c| match c {
        '\x0b' | '\x0c' => Some(' '),
        c => (!refused(c)).then_some(c),
    });
    Cow::Owned(kept.collect())
}

/// Removes the entries and the parameters that `private` names.
fn strip_entries(entries: &mut Vec<ICalendarEntry>, private: &dyn Fn(&str) -> bool) {
    entries.retain(|entry| !private(entry.name.as_str()));
    for entry in entries {
        entry.params.retain(|param| !private(param.name.as_str()));
    }
}

/// calcard's own writer escapes `,` and `;` in URI values, which RFC 5545 3.3.13 does not
/// allow: other clients then read `geo:40.7\,-74.0`. URI values are written as they are here.
fn write_component(document: &ICalendar, id: u32, out: &mut String) {
    let Some(component) = document.components.get(id as usize) else {
        return;
    };
    let name = component.component_type.as_str();
    out.push_str(&format!("BEGIN:{name}\r\n"));
    for entry in &component.entries {
        write_entry(entry, out);
    }
    for child in &component.component_ids {
        write_component(document, *child, out);
    }
    out.push_str(&format!("END:{name}\r\n"));
}

/// RFC 5545 3.1: a parameter name is letters, digits and `-`; `_` too, which other clients
/// write and calcard reads. A broken name from the source (a byte in place of `=`) would make
/// the written line unreadable: its quote takes the rest of the line. Such a parameter is not
/// written.
fn writable(param: &ICalendarParameter) -> bool {
    let name = param.name.as_str();
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    !name.is_empty() && name.bytes().all(allowed)
}

fn write_entry(entry: &ICalendarEntry, out: &mut String) {
    let cleaned;
    let entry = match entry.params.iter().all(writable) {
        true => entry,
        false => {
            let mut copy = entry.clone();
            copy.params.retain(writable);
            cleaned = copy;
            &cleaned
        }
    };
    let uris: Option<Vec<&str>> = entry
        .values
        .iter()
        .map(|value| match value {
            ICalendarValue::Uri(Uri::Location(uri)) => Some(uri.as_str()),
            _ => None,
        })
        .collect();
    let Some(uris) = uris.filter(|uris| !uris.is_empty()) else {
        // Writing to a String does not fail.
        let _ = entry.write_to(out);
        return;
    };
    let mut head = String::new();
    let _ = ICalendarEntry {
        values: Vec::new(),
        ..entry.clone()
    }
    .write_to(&mut head);
    let mut line = head.trim_end_matches("\r\n").replace("\r\n ", "");
    line.extend(uris.join(",").chars().filter(|c| !c.is_control()));
    fold(&line, out);
}

/// RFC 5545 3.1: at most 75 octets per line, continued after CRLF and a space.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for ch in line.chars() {
        if width + ch.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(ch);
        width += ch.len_utf8();
    }
    out.push_str("\r\n");
}

/// Every VCALENDAR in the text. calcard reads CRLF and LF line ends and unfolds lines.
pub(crate) fn documents(text: &str) -> Vec<ICalendar> {
    let text = &printable(text);
    let mut parser = Parser::new(text);
    let mut documents = Vec::new();
    // Each entry consumes input; the bound only guards against a parser that would not.
    for _ in 0..=text.len() {
        match parser.entry() {
            Entry::ICalendar(calendar)
                if calendar.components.first().is_some_and(|root| {
                    root.component_type == ICalendarComponentType::VCalendar
                }) =>
            {
                documents.push(calendar)
            }
            Entry::Eof => break,
            _ => {}
        }
    }
    documents
}

/// An RRULE value from its text, through calcard's parser.
pub(crate) fn parse_rule(text: &str) -> Option<ICalendarValue> {
    if text.contains(['\r', '\n']) {
        return None;
    }
    let document = format!(
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nRRULE:{text}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    documents(&document)
        .into_iter()
        .next()?
        .components
        .into_iter()
        .flat_map(|component| component.entries)
        .find(|entry| entry.name == ICalendarProperty::Rrule)?
        .values
        .into_iter()
        .find(|value| matches!(value, ICalendarValue::RecurrenceRule(_)))
}

fn tree(document: &ICalendar, id: u32, depth: usize) -> Option<Tree> {
    if depth > MAX_DEPTH {
        return None;
    }
    let component = document.components.get(id as usize)?;
    Some(Tree {
        component: ICalendarComponent {
            component_ids: Vec::new(),
            ..component.clone()
        },
        children: component
            .component_ids
            .iter()
            .filter(|child| **child != id)
            .filter_map(|child| tree(document, *child, depth + 1))
            .collect(),
    })
}

impl Tree {
    pub(crate) fn is_alarm(&self) -> bool {
        self.component.component_type == ICalendarComponentType::VAlarm
    }

    /// Removes the VALARMs at every depth below this component.
    /// Removes every property and parameter that `private` names, at every depth.
    pub(crate) fn strip(&mut self, private: &dyn Fn(&str) -> bool) {
        strip_entries(&mut self.component.entries, private);
        for child in &mut self.children {
            child.strip(private);
        }
    }

    pub(crate) fn drop_alarms(&mut self) {
        self.children.retain(|child| !child.is_alarm());
        for child in &mut self.children {
            child.drop_alarms();
        }
    }
}

/// Appends a tree under `parent`.
fn push(out: &mut ICalendar, tree: &Tree, parent: u32) {
    let id = out.components.len() as u32;
    out.components.push(tree.component.clone());
    out.components[parent as usize].component_ids.push(id);
    for child in &tree.children {
        push(out, child, id);
    }
}

fn tzid(component: &ICalendarComponent) -> Option<&str> {
    component
        .entries
        .iter()
        .find(|entry| entry.name == ICalendarProperty::Tzid)
        .and_then(|entry| entry.values.first())
        .and_then(ICalendarValue::as_text)
}

/// A VTIMEZONE for `tzid` with the rules of the IANA `zone` from the system zoneinfo: each
/// offset change of `first..=last` as an onset (DTSTART, then RDATE).
fn written(tzid: &str, zone: &str, first: i32, last: i32) -> Option<Tree> {
    let text = |property, value: &str| ICalendarEntry::new(property).with_value(value.to_owned());
    let offset = |property, seconds: i32| {
        let minutes = seconds.unsigned_abs() / 60;
        ICalendarEntry::new(property).with_value(ICalendarValue::PartialDateTime(Box::new(
            PartialDateTime {
                tz_hour: u8::try_from(minutes / 60).ok(),
                tz_minute: u8::try_from(minutes % 60).ok(),
                tz_minus: seconds < 0,
                ..Default::default()
            },
        )))
    };
    let children = tz::observances(zone, first, last)?
        .into_iter()
        .map(|observance| {
            let (first, rest) = observance.onsets.split_first()?;
            let mut entries = vec![
                ICalendarEntry::new(ICalendarProperty::Dtstart).with_value(local_value(*first)),
                offset(ICalendarProperty::Tzoffsetfrom, observance.from),
                offset(ICalendarProperty::Tzoffsetto, observance.to),
                text(ICalendarProperty::Tzname, &observance.name),
            ];
            if let Some(rule) = &observance.rule {
                entries.push(
                    ICalendarEntry::new(ICalendarProperty::Rrule).with_value(parse_rule(rule)?),
                );
            }
            if !rest.is_empty() {
                entries.push(
                    ICalendarEntry::new(ICalendarProperty::Rdate)
                        .with_values(rest.iter().map(|onset| local_value(*onset)).collect()),
                );
            }
            let kind = match observance.daylight {
                true => ICalendarComponentType::Daylight,
                false => ICalendarComponentType::Standard,
            };
            Some(Tree {
                component: ICalendarComponent {
                    component_type: kind,
                    entries,
                    component_ids: Vec::new(),
                },
                children: Vec::new(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Tree {
        component: ICalendarComponent {
            component_type: ICalendarComponentType::VTimezone,
            entries: vec![
                text(ICalendarProperty::Tzid, tzid),
                text(ICalendarProperty::Other("X-LIC-LOCATION".into()), zone),
            ],
            component_ids: Vec::new(),
        },
        children,
    })
}

/// At most this many rule sets per `parse` are matched to a zone (about 3 ms each, cached
/// across parses by rule set); the next ones get their fixed offset, cached or not.
const RULE_MATCHES: usize = 8;

/// TZID to IANA name for one document, each TZID mapped once.
pub(crate) struct Zones {
    vtimezones: Vec<VTimezone>,
    mapped: HashMap<String, Option<String>>,
    floating: (String, TimeZone),
    /// The rule matches this `parse` may still do.
    budget: Budget,
    /// TZIDs that got a fixed offset in place of their rules.
    approximated: Vec<String>,
}

impl Zones {
    fn new(document: &ICalendar, floating: &str, budget: Budget) -> Self {
        let vtimezones = document
            .components
            .iter()
            .filter(|c| c.component_type == ICalendarComponentType::VTimezone)
            .filter_map(|c| VTimezone::from_component(document, c))
            .collect();
        let floating = zone(floating).map_or(("UTC".to_owned(), TimeZone::UTC), |tz| {
            (floating.to_owned(), tz)
        });
        Self {
            vtimezones,
            mapped: HashMap::new(),
            floating,
            budget,
            approximated: Vec::new(),
        }
    }

    pub(crate) fn resolve(&mut self, tzid: &str) -> Option<String> {
        if let Some(mapped) = self.mapped.get(tzid) {
            return mapped.clone();
        }
        let vtimezone = self.vtimezones.iter().find(|v| v.tzid() == tzid);
        let mapped = tz::map(tzid, vtimezone, &mut self.budget);
        if mapped.as_ref().is_some_and(|m| m.approximated) {
            self.approximated.push(tzid.to_owned());
        }
        let zone = mapped.map(|m| m.zone);
        self.mapped.insert(tzid.to_owned(), zone.clone());
        zone
    }

    pub(crate) fn floating_zone(&self) -> (String, TimeZone) {
        self.floating.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attendee, PartStat, Person, Recurrence};
    use hyperbox_core::contract::calendar::{CalendarRange, When};

    fn calendar(events: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\n{events}END:VCALENDAR\r\n"
        )
    }

    #[test]
    fn a_new_event_in_an_iana_zone_is_written_with_its_vtimezone_and_reads_back() {
        let mut event = Event::new(
            "new-1@example.com",
            When::Timed {
                start: 1_795_082_400_000, // 2026-11-19T10:00:00Z, 11:00 in Berlin
                end: 1_795_086_000_000,
                timezone: "Europe/Berlin".into(),
            },
        );
        event.title = "Review, notes; and a long title that the writer has to fold".into();
        event.recurrence = Some(Recurrence {
            rrule: vec!["FREQ=WEEKLY;COUNT=3".into()],
            rdate: Vec::new(),
            exdate: vec!["20261126T100000Z".into()],
        });
        event.attendees = vec![Attendee::new(
            Person::new("kim@example.com", "Kim"),
            PartStat::Tentative,
        )];
        let text = Object::new(event.clone()).to_ics().unwrap();
        assert!(
            text.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n"),
            "{text}"
        );
        assert!(
            text.contains("DTSTART;TZID=Europe/Berlin:20261119T110000\r\n"),
            "{text}"
        );
        assert!(
            text.contains("EXDATE;TZID=Europe/Berlin:20261126T110000\r\n"),
            "{text}"
        );
        assert!(text.split("\r\n").all(|line| line.len() <= 75), "{text}");

        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        let back = parsed.objects[0].master.as_ref().unwrap();
        assert_eq!(back.title, event.title);
        assert_eq!(back.when, event.when);
        assert_eq!(back.recurrence, event.recurrence);
        assert_eq!(back.attendees, event.attendees);
        assert_eq!(parsed.objects[0].to_ics().unwrap(), text);
    }

    #[test]
    fn text_without_a_vcalendar_is_not_a_calendar() {
        assert_eq!(parse(b"", "UTC"), Err(ParseError::NotCalendar));
        assert_eq!(parse(b"hello\r\n", "UTC"), Err(ParseError::NotCalendar));
        let card = b"BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Kim\r\nEND:VCARD\r\n";
        assert_eq!(parse(card, "UTC"), Err(ParseError::NotCalendar));
        assert_eq!(parse(calendar("").as_bytes(), "UTC"), Ok(Parsed::default()));
    }

    #[test]
    fn events_without_uid_or_start_and_second_masters_are_skipped() {
        let text = calendar(
            "BEGIN:VEVENT\r\nDTSTART:20261201T100000Z\r\nSUMMARY:No UID\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:a@example.com\r\nSUMMARY:No start\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:b@example.com\r\nDTSTART:20261301T100000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:c@example.com\r\nDTSTART:20261201T100000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:c@example.com\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\n",
        );
        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        assert_eq!(parsed.skipped, 4);
        assert_eq!(parsed.objects.len(), 1);
        assert_eq!(parsed.objects[0].uid, "c@example.com");
    }

    #[test]
    fn an_unknown_tzid_without_a_vtimezone_is_read_in_the_calendar_zone() {
        let text = calendar(
            "BEGIN:VEVENT\r\nUID:z@example.com\r\nDTSTART;TZID=Our Office:20261201T090000\r\n\
             DURATION:PT30M\r\nEND:VEVENT\r\n",
        );
        let parsed = parse(text.as_bytes(), "Asia/Tokyo").unwrap();
        assert_eq!(
            parsed.objects[0].master.as_ref().unwrap().when,
            When::Timed {
                start: 1_796_083_200_000, // 2026-12-01T00:00:00Z
                end: 1_796_085_000_000,
                timezone: "Asia/Tokyo".into(),
            }
        );
        // Written back with the IANA name, which has a VTIMEZONE, not the unknown TZID.
        let out = parsed.objects[0].to_ics().unwrap();
        assert!(
            out.contains("DTSTART;TZID=Asia/Tokyo:20261201T090000"),
            "{out}"
        );
    }

    #[test]
    fn uri_values_are_written_unescaped() {
        let text = calendar(
            "BEGIN:VEVENT\r\nUID:u@example.com\r\nDTSTART:20261201T100000Z\r\n\
             CONFERENCE;VALUE=URI;FEATURE=VIDEO:https://meet.example.com/j?id=1,2;x=3\r\n\
             END:VEVENT\r\n",
        );
        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        let event = parsed.objects[0].master.as_ref().unwrap();
        assert_eq!(
            event.conference(),
            Some("https://meet.example.com/j?id=1,2;x=3")
        );
        let out = parsed.objects[0].to_ics().unwrap();
        assert!(
            out.contains(":https://meet.example.com/j?id=1,2;x=3\r\n"),
            "{out}"
        );
        assert_eq!(parse(out.as_bytes(), "UTC").unwrap(), parsed);
    }

    #[test]
    fn vancouver_times_follow_the_system_zoneinfo() {
        // tzdata 2026b: British Columbia keeps UTC−7 from 1 November 2026 (chrono-tz's bundled
        // 2025b said UTC−8). 10:00 on 20 November is 17:00 UTC.
        let at_ten = 1_795_194_000_000; // 2026-11-20T17:00:00Z
        for tzid in ["America/Vancouver", "British Columbia Standard Time"] {
            let text = calendar(&format!(
                "BEGIN:VEVENT\r\nUID:v@example.com\r\nDTSTART;TZID={tzid}:20261120T100000\r\n\
                 END:VEVENT\r\n"
            ));
            let parsed = parse(text.as_bytes(), "UTC").unwrap();
            let when = &parsed.objects[0].master.as_ref().unwrap().when;
            assert_eq!(
                *when,
                When::Timed {
                    start: at_ten,
                    end: at_ten,
                    timezone: "America/Vancouver".into()
                },
                "{tzid}"
            );
        }
        // A written VTIMEZONE carries the same rules, so a client that reads it agrees, and
        // the rules match the zone again under another TZID.
        let event = Event::new(
            "v@example.com",
            When::Timed {
                start: at_ten,
                end: at_ten + 3_600_000,
                timezone: "America/Vancouver".into(),
            },
        );
        let text = Object::new(event).to_ics().unwrap();
        assert!(
            text.contains("DTSTART;TZID=America/Vancouver:20261120T100000"),
            "{text}"
        );
        let custom = text.replace("America/Vancouver", "Pacific (custom)");
        let vtimezone = VTimezone::parse(&custom).unwrap();
        assert_eq!(
            tz::to_iana("Pacific (custom)", Some(&vtimezone)).as_deref(),
            Some("America/Vancouver")
        );
    }

    /// The VTIMEZONE of a written object, with its TZID renamed and without X-LIC-LOCATION, so
    /// that a reader has only its rules.
    fn rules_only(text: &str, zone: &str) -> String {
        text.replace(&format!("X-LIC-LOCATION:{zone}\r\n"), "")
            .replace(zone, "Custom Berlin")
    }

    #[test]
    fn a_written_vtimezone_states_a_yearly_pattern_as_a_rule_and_reads_back_the_same() {
        let series = |start: i64| {
            let mut event = Event::new(
                "w@example.com",
                When::Timed {
                    start,
                    end: start + 3_600_000,
                    timezone: "Europe/Berlin".into(),
                },
            );
            event.recurrence = Some(Recurrence {
                rrule: vec!["FREQ=WEEKLY".into()],
                ..Recurrence::default()
            });
            Object::new(event)
        };
        // 2026-11-19 10:00 in Berlin; the series runs on, so the VTIMEZONE covers 20 years.
        let object = series(1_795_078_800_000);
        let text = object.to_ics().unwrap();
        let zone =
            &text[text.find("BEGIN:VTIMEZONE").unwrap()..text.find("END:VTIMEZONE").unwrap()];
        assert!(
            zone.contains("RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\n"),
            "{zone}"
        );
        assert!(
            zone.contains("RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\n"),
            "{zone}"
        );
        assert!(!zone.contains("RDATE"), "{zone}");

        let back = parse(rules_only(&text, "Europe/Berlin").as_bytes(), "UTC").unwrap();
        let master = back.objects[0].master.as_ref().unwrap();
        assert!(back.approximated.is_empty());
        assert_eq!(master.when, object.master.as_ref().unwrap().when);
        let year = CalendarRange {
            start_ms: 1_798_761_600_000, // 2027-01-01
            end_ms: 1_830_297_600_000,   // 2028-01-01
            start_date: "2027-01-01".into(),
            end_date: "2028-01-01".into(),
        };
        let original = crate::expand(object.master.as_ref().unwrap(), &[], &year);
        assert_eq!(crate::expand(master, &[], &year), original);
        assert_eq!(original.occurrences.len(), 52);

        // Before 1996 the change to winter time was in September: those onsets stay dates,
        // and the October rule starts in 1996.
        let old = series(812_538_000_000); // 1995-10-01 10:00 in Berlin
        let text = old.to_ics().unwrap();
        assert!(
            text.contains("DTSTART:19961027T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100"),
            "{text}"
        );
        assert!(
            text.contains("RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10"),
            "{text}"
        );
        assert!(text.contains("DTSTART:19940925T030000"), "{text}");
        let back = parse(rules_only(&text, "Europe/Berlin").as_bytes(), "UTC").unwrap();
        assert_eq!(
            back.objects[0].master.as_ref().unwrap().when,
            old.master.as_ref().unwrap().when
        );

        // British Columbia stops changing in 2026: no rule says it goes on.
        let mut vancouver = Event::new(
            "v@example.com",
            When::Timed {
                start: 1_795_194_000_000,
                end: 1_795_197_600_000,
                timezone: "America/Vancouver".into(),
            },
        );
        vancouver.recurrence = Some(Recurrence {
            rrule: vec!["FREQ=WEEKLY".into()],
            ..Recurrence::default()
        });
        let text = Object::new(vancouver).to_ics().unwrap();
        assert!(!text.contains("FREQ=YEARLY"), "{text}");
    }

    /// Central European rules from `year`, under one TZID per zone, and an event in each.
    fn custom_zones(count: usize, year: impl Fn(usize) -> usize, tzid: &str) -> String {
        let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
        for zone in 0..count {
            let start = year(zone);
            text.push_str(&format!(
                "BEGIN:VTIMEZONE\r\nTZID:{tzid} {zone}\r\nBEGIN:STANDARD\r\n\
                 DTSTART:{start}1028T030000\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\n\
                 TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\n\
                 DTSTART:{start}0325T020000\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\n\
                 TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n"
            ));
        }
        for zone in 0..count {
            text.push_str(&format!(
                "BEGIN:VEVENT\r\nUID:{zone}@example.com\r\n\
                 DTSTART;TZID={tzid} {zone}:20260715T100000\r\nEND:VEVENT\r\n"
            ));
        }
        text + "END:VCALENDAR\r\n"
    }

    fn zones_of(parsed: &Parsed) -> Vec<&str> {
        parsed
            .objects
            .iter()
            .filter_map(|o| match &o.master.as_ref()?.when {
                When::Timed { timezone, .. } => Some(timezone.as_str()),
                When::AllDay { .. } => None,
            })
            .collect()
    }

    #[test]
    fn zones_with_one_rule_set_cost_one_match_and_all_keep_daylight_saving_time() {
        // A review case: Outlook writes one "Customized Time Zone" per event.
        let text = custom_zones(12, |_| 1612, "Customized Time Zone");
        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        assert_eq!(zones_of(&parsed), ["Europe/Budapest"; 12]);
        assert!(parsed.approximated.is_empty(), "{:?}", parsed.approximated);
    }

    #[test]
    fn rule_sets_over_the_budget_of_a_parse_are_reported_as_approximated() {
        // Ten different rule sets (other DTSTARTs): eight are matched, two get +01:00.
        let text = custom_zones(10, |zone| 1621 + zone, "Zone");
        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        let zones = zones_of(&parsed);
        assert_eq!(zones[..8], ["Europe/Budapest"; 8]);
        assert_eq!(zones[8..], ["Etc/GMT-1"; 2]);
        assert_eq!(parsed.approximated, ["Zone 8", "Zone 9"]);
    }

    #[test]
    fn a_parse_gives_the_same_zones_whether_or_not_an_earlier_parse_matched_them() {
        // Eight rule sets of their own, then the rule set of 1631: over the budget.
        let crowded = custom_zones(9, |zone| if zone < 8 { 1641 + zone } else { 1631 }, "Many");
        let first = parse(crowded.as_bytes(), "UTC").unwrap();
        assert_eq!(first.approximated, ["Many 8"]);
        // Another parse matches the 1631 rules, and the process caches the match.
        let alone = parse(custom_zones(1, |_| 1631, "Alone").as_bytes(), "UTC").unwrap();
        assert_eq!(zones_of(&alone), ["Europe/Budapest"]);
        // A stored When does not move between syncs.
        assert_eq!(parse(crowded.as_bytes(), "UTC").unwrap(), first);
    }

    #[test]
    fn unknown_top_level_components_survive_a_round_trip() {
        let text = calendar(
            "BEGIN:VEVENT\r\nUID:e@example.com\r\nDTSTART:20261201T100000Z\r\nEND:VEVENT\r\n\
             BEGIN:VTODO\r\nUID:e@example.com\r\nSUMMARY:Bring slides\r\nEND:VTODO\r\n\
             BEGIN:VTODO\r\nUID:other@example.com\r\nSUMMARY:Not this object\r\nEND:VTODO\r\n\
             BEGIN:X-ROOT\r\nX-NOTE:kept\r\nBEGIN:X-CHILD\r\nX-DEEP:1\r\nEND:X-CHILD\r\n\
             END:X-ROOT\r\n",
        );
        let parsed = parse(text.as_bytes(), "UTC").unwrap();
        let out = parsed.objects[0].to_ics().unwrap();
        for kept in [
            "BEGIN:VTODO\r\nUID:e@example.com\r\nSUMMARY:Bring slides",
            "X-NOTE:kept",
            "BEGIN:X-CHILD\r\nX-DEEP:1",
        ] {
            assert!(out.contains(kept), "{kept} is lost:\n{out}");
        }
        assert!(!out.contains("Not this object"), "{out}");
        assert_eq!(parse(out.as_bytes(), "UTC").unwrap(), parsed);
    }

    #[test]
    fn lf_only_and_crlf_line_ends_with_folded_lines_read_the_same() {
        let crlf = calendar(
            "BEGIN:VEVENT\r\nUID:f@example.com\r\nDTSTART;VALUE=DATE:20261201\r\n\
             SUMMARY:A title that a server folded at an odd \r\n place, twice\r\n\t over\r\n\
             X-CUSTOM;X-P=1:kept\r\nEND:VEVENT\r\n",
        );
        let lf = crlf.replace("\r\n", "\n");
        let a = parse(crlf.as_bytes(), "UTC").unwrap();
        let b = parse(lf.as_bytes(), "UTC").unwrap();
        assert_eq!(a, b);
        let event = a.objects[0].master.as_ref().unwrap();
        assert_eq!(
            event.title,
            "A title that a server folded at an odd place, twice over"
        );
        assert_eq!(
            event.when,
            When::AllDay {
                start: "2026-12-01".into(),
                end: "2026-12-02".into()
            }
        );
    }

    /// A text from a word processor or an Outlook invitation can hold a vertical tab. A server
    /// refuses a whole event for one control character.
    #[test]
    fn no_control_character_is_written() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261210T090000Z\r\n\
             DESCRIPTION:Agenda\x0bfirst\x07 item\u{ffff}\r\nX-NOTE:a\x0cb\tc\r\n\
             END:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut object = parse(text.as_bytes(), "UTC").unwrap().objects.remove(0);
        let event = object.master.as_ref().unwrap();
        assert_eq!(event.notes, "Agenda first item");
        object.master.as_mut().unwrap().title = "Plan\x0bB \u{1b}\u{11f}".into();
        let written = object.to_ics().unwrap();
        for line in [
            "DESCRIPTION:Agenda first item\r\n",
            "SUMMARY:Plan B \u{11f}\r\n",
            "X-NOTE:a b\tc\r\n",
        ] {
            assert!(written.contains(line), "{written:?}");
        }
    }
}
