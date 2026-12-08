//! ICS export (RFC 5545): one VCALENDAR per calendar. A CalDAV event keeps its stored
//! iCalendar text; an event that has no text (Google, Microsoft) is written from its stored
//! fields with `hyperbox-ical`, which adds the VTIMEZONEs its times name.

use crate::vcard::line;
use hyperbox_core::contract::calendar::{
    CalendarItem, GuestStatus, ItemKind, Recurrence as StoredRecurrence,
};
use hyperbox_ical as ical;

/// One calendar file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    pub text: String,
    /// Objects that were not well-formed iCalendar and were left out.
    pub skipped: usize,
}

/// Joins stored iCalendar objects into one VCALENDAR: their components in order, each
/// VTIMEZONE once (by TZID), and the calendar's name when it has one.
pub fn join<S: AsRef<str>>(name: Option<&str>, objects: &[S]) -> Joined {
    let mut zones: Vec<(String, Vec<String>)> = Vec::new();
    let mut components: Vec<Vec<String>> = Vec::new();
    let mut skipped = 0;
    for object in objects {
        let Some(found) = parts(object.as_ref()) else {
            skipped += 1;
            continue;
        };
        for component in found {
            if component[0].eq_ignore_ascii_case("BEGIN:VTIMEZONE") {
                let tzid = component
                    .iter()
                    .find_map(|l| property(l, "TZID"))
                    .unwrap_or_default();
                if !zones.iter().any(|(id, _)| *id == tzid) {
                    zones.push((tzid, component));
                }
            } else {
                components.push(component);
            }
        }
    }
    let mut text = String::new();
    line(&mut text, "BEGIN:VCALENDAR");
    line(&mut text, "VERSION:2.0");
    line(&mut text, "PRODID:-//Hyperbox//Hyperbox//EN");
    line(&mut text, "CALSCALE:GREGORIAN");
    if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
        line(&mut text, &format!("X-WR-CALNAME:{}", escape_text(name)));
    }
    for component in zones.iter().map(|(_, c)| c).chain(&components) {
        for content in component {
            line(&mut text, content);
        }
    }
    line(&mut text, "END:VCALENDAR");
    Joined { text, skipped }
}

/// The value of a property line `NAME;params:value`, when the line is that property.
fn property(content: &str, name: &str) -> Option<String> {
    let (head, value) = content.split_once(':')?;
    let prop = head.split(';').next()?;
    prop.eq_ignore_ascii_case(name).then(|| value.to_owned())
}

/// The top components of an object (inside its VCALENDAR, or at the top when it has none),
/// each as unfolded lines. `None` when the BEGIN and END lines do not match.
fn parts(text: &str) -> Option<Vec<Vec<String>>> {
    let mut stack: Vec<String> = Vec::new();
    let mut found: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut wrapped = false;
    for content in unfold(text) {
        let upper = content.to_ascii_uppercase();
        let begin = upper.strip_prefix("BEGIN:").map(str::trim);
        let end = upper.strip_prefix("END:").map(str::trim);
        if let Some(kind) = begin {
            if stack.is_empty() && kind == "VCALENDAR" && !wrapped {
                wrapped = true;
                stack.push(kind.to_owned());
                continue;
            }
            stack.push(kind.to_owned());
        }
        // The depth of a top component: 2 inside a VCALENDAR, 1 without one.
        let top = if wrapped { 2 } else { 1 };
        if stack.len() >= top {
            current.push(content.clone());
        } else if !content.trim().is_empty() && begin.is_none() && end.is_none() && !wrapped {
            // A property outside every component of an object with no VCALENDAR.
            return None;
        }
        if let Some(kind) = end {
            if stack.pop()? != kind {
                return None;
            }
            if stack.len() + 1 == top {
                found.push(std::mem::take(&mut current));
            }
        }
        if stack.len() > 64 {
            return None;
        }
    }
    (stack.is_empty() && current.is_empty() && !found.is_empty()).then_some(found)
}

/// The content lines: a line that starts with a space or a tab goes on the one before.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for physical in text.split('\n') {
        let physical = physical.strip_suffix('\r').unwrap_or(physical);
        match physical.chars().next() {
            Some(' ' | '\t') if !out.is_empty() => {
                if let Some(last) = out.last_mut() {
                    last.push_str(&physical[1..]);
                }
            }
            _ if physical.is_empty() => {}
            _ => out.push(physical.to_owned()),
        }
    }
    out
}

fn escape_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

/// The stored items of a calendar with no iCalendar text, as one VCALENDAR per event (its
/// series and overrides together). Also gives how many items did not write (a time or a rule
/// that does not parse).
pub fn from_items(items: &[CalendarItem]) -> (Vec<String>, usize) {
    let mut groups: Vec<(&str, Vec<&CalendarItem>)> = Vec::new();
    for item in items {
        match groups.iter_mut().find(|(uid, _)| *uid == item.key.uid) {
            Some((_, group)) => group.push(item),
            None => groups.push((&item.key.uid, vec![item])),
        }
    }
    let mut out = Vec::new();
    let mut failed = 0;
    for (_, group) in groups {
        let master = group
            .iter()
            .find(|i| matches!(i.kind, ItemKind::Single | ItemKind::Master { .. }));
        let overrides = group
            .iter()
            .filter(|i| !matches!(i.kind, ItemKind::Single | ItemKind::Master { .. }));
        let mut object = match master {
            Some(master) => ical::Object::new(event(master)),
            None => {
                let mut object = ical::Object::new(event(group[0]));
                object.master = None;
                object
            }
        };
        object.overrides = overrides.map(|i| event(i)).collect();
        match object.to_ics() {
            Some(text) => out.push(text),
            None => failed += group.len(),
        }
    }
    (out, failed)
}

fn event(item: &CalendarItem) -> ical::Event {
    let details = &item.event.details;
    let mut event = ical::Event::new(item.key.uid.clone(), item.event.when.clone());
    event.recurrence_id = item.key.recurrence_id.clone();
    event.title = item.event.title.clone();
    event.location = details.location.clone();
    event.notes = details.notes.clone();
    if details.cancelled {
        event.status = ical::Status::Cancelled;
    }
    if let ItemKind::Master {
        recurrence:
            StoredRecurrence::Rule {
                rrule,
                rdate,
                exdate,
            },
    } = &item.kind
    {
        event.recurrence = Some(ical::Recurrence {
            rrule: rrule.clone(),
            rdate: rdate.clone(),
            exdate: exdate.clone(),
        });
    }
    for guest in details.guests.iter().filter(|g| !g.email.trim().is_empty()) {
        let person = ical::Person::new(guest.email.trim(), guest.name.clone());
        let status = match guest.status {
            GuestStatus::Organizer => {
                event.organizer = Some(person);
                continue;
            }
            GuestStatus::Yes => ical::PartStat::Accepted,
            GuestStatus::No => ical::PartStat::Declined,
            GuestStatus::Maybe => ical::PartStat::Tentative,
            GuestStatus::Unanswered => ical::PartStat::NeedsAction,
        };
        event.attendees.push(ical::Attendee::new(person, status));
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::calendar::{Details, Event, Guest, ItemKey, When};

    const ZONE: &str = "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";

    fn object(uid: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\n{ZONE}BEGIN:VEVENT\r\nUID:{uid}\r\n\
DTSTAMP:20261101T080000Z\r\nDTSTART;TZID=Europe/Berlin:20261202T090000\r\nSUMMARY:A long \r\n summary\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[test]
    fn joins_with_one_zone_each() {
        let joined = join(
            Some("Work, home"),
            &[
                object("a"),
                object("b"),
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n".into(),
            ],
        );
        assert_eq!(joined.skipped, 1);
        let text = joined.text;
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1);
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 2);
        assert_eq!(text.matches("BEGIN:VALARM").count(), 2);
        assert!(text.contains("SUMMARY:A long summary\r\n"));
        assert!(text.contains("X-WR-CALNAME:Work\\, home\r\n"));
        assert!(text.starts_with("BEGIN:VCALENDAR\r\n") && text.ends_with("END:VCALENDAR\r\n"));
        assert_eq!(text.matches("BEGIN:VCALENDAR").count(), 1);
    }

    #[test]
    fn writes_stored_items() {
        let item = |uid: &str, kind, rid: Option<&str>| CalendarItem {
            key: ItemKey {
                uid: uid.into(),
                recurrence_id: rid.map(String::from),
            },
            kind,
            instance: None,
            event: Event {
                title: "Review".into(),
                when: When::Timed {
                    start: 1_796_202_000_000,
                    end: 1_796_205_600_000,
                    timezone: "Europe/Berlin".into(),
                },
                details: Details {
                    location: "Room 1".into(),
                    guests: vec![
                        Guest {
                            email: "boss@example.com".into(),
                            name: "Boss".into(),
                            status: GuestStatus::Organizer,
                            is_self: false,
                        },
                        Guest {
                            email: "dalia@example.com".into(),
                            name: "Dalia".into(),
                            status: GuestStatus::Yes,
                            is_self: true,
                        },
                    ],
                    ..Details::default()
                },
            },
        };
        let series = ItemKind::Master {
            recurrence: StoredRecurrence::Rule {
                rrule: vec!["FREQ=WEEKLY;COUNT=4".into()],
                rdate: vec![],
                exdate: vec![],
            },
        };
        let (texts, failed) = from_items(&[
            item("s", series, None),
            item("one", ItemKind::Single, None),
            item("s", ItemKind::Exception, Some("20261209T080000Z")),
        ]);
        assert_eq!(failed, 0);
        assert_eq!(texts.len(), 2);
        let unfolded = texts[0].replace("\r\n ", "");
        assert!(unfolded.contains("RRULE:FREQ=WEEKLY;COUNT=4"), "{unfolded}");
        assert!(unfolded.contains("RECURRENCE-ID"), "{unfolded}");
        assert!(unfolded.contains("TZID=Europe/Berlin"), "{unfolded}");
        assert!(unfolded.contains("BEGIN:VTIMEZONE"), "{unfolded}");
        assert!(unfolded.contains("ORGANIZER"), "{unfolded}");
        assert!(unfolded.contains("PARTSTAT=ACCEPTED"), "{unfolded}");
        assert!(unfolded.contains("LOCATION:Room 1"), "{unfolded}");
        let joined = join(None, &texts);
        assert_eq!(joined.skipped, 0);
        assert_eq!(joined.text.matches("BEGIN:VEVENT").count(), 3);
    }
}
