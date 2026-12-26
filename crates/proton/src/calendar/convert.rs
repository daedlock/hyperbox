//! Convert a decrypted Proton VCALENDAR document into the engine's calendar items.

use hyperbox_core::contract::calendar::{
    CalendarItem, ConferenceKind, ConferenceState, Details, Event, Guest, GuestStatus, ItemKey,
    ItemKind, ObjectInfo, Occurrence, Recurrence, Role, RoomState, Rsvp,
};

/// The calendar objects and items of one decrypted Proton event. Usually one object with one
/// item; an event card that carries a master and an override yields both.
pub(crate) fn convert_event(
    ics: &str,
    floating: &str,
    handle: &str,
    revision: &str,
    me: &[&str],
    is_organizer: Option<i64>,
) -> Vec<(ObjectInfo, Vec<CalendarItem>)> {
    let Ok(parsed) = hyperbox_ical::parse(ics.as_bytes(), floating) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for object in parsed.objects {
        let mut items = Vec::new();
        if let Some(master) = &object.master {
            let kind = match &master.recurrence {
                Some(rules) => ItemKind::Master {
                    recurrence: Recurrence::Rule {
                        rrule: rules.rrule.clone(),
                        rdate: rules.rdate.clone(),
                        exdate: rules.exdate.clone(),
                    },
                },
                None => ItemKind::Single,
            };
            items.push(CalendarItem {
                key: ItemKey {
                    uid: object.uid.clone(),
                    recurrence_id: None,
                },
                kind,
                instance: Some(handle.to_owned()).filter(|h| !h.is_empty()),
                event: event(master, revision, None, me, is_organizer),
            });
        }
        for exception in &object.overrides {
            let Some(rid) = &exception.recurrence_id else {
                continue;
            };
            items.push(CalendarItem {
                key: ItemKey {
                    uid: object.uid.clone(),
                    recurrence_id: Some(rid.clone()),
                },
                kind: ItemKind::Exception,
                instance: Some(handle.to_owned()).filter(|h| !h.is_empty()),
                event: event(exception, revision, Some(rid), me, is_organizer),
            });
        }
        if items.is_empty() {
            continue;
        }
        let info = ObjectInfo {
            uid: object.uid,
            revision: Some(revision.to_owned()).filter(|r| !r.is_empty()),
            handle: if handle.is_empty() {
                String::new()
            } else {
                handle.to_owned()
            },
            raw: Some(ics.to_owned()),
        };
        out.push((info, items));
    }
    out
}

fn event(
    e: &hyperbox_ical::Event,
    etag: &str,
    rid: Option<&str>,
    me: &[&str],
    is_organizer: Option<i64>,
) -> Event {
    let is_me = |email: &str| (me.iter()).any(|m| email.trim().eq_ignore_ascii_case(m.trim()));
    let organizer = e.organizer.as_ref();
    let is_organizer_email =
        |email: &str| organizer.is_some_and(|o| o.email.eq_ignore_ascii_case(email));
    let own = (e.attendees.iter())
        .find(|a| !is_organizer_email(&a.person.email) && is_me(&a.person.email));
    let role = if is_organizer == Some(1) {
        Role::Organizer
    } else {
        match organizer {
            None => {
                if is_organizer == Some(0) && own.is_some() {
                    Role::Guest
                } else if is_organizer == Some(0) {
                    Role::Viewer
                } else {
                    Role::Organizer
                }
            }
            Some(o) if is_me(&o.email) => Role::Organizer,
            Some(_) if own.is_some() => Role::Guest,
            Some(_) => Role::Viewer,
        }
    };
    let guest = role == Role::Guest;
    let guests = organizer
        .map(|o| Guest {
            email: o.email.clone(),
            name: o.name.clone(),
            status: GuestStatus::Organizer,
            is_self: false,
        })
        .into_iter()
        .chain(
            e.attendees
                .iter()
                .filter(|a| !is_organizer_email(&a.person.email))
                .map(|a| Guest {
                    email: a.person.email.clone(),
                    name: a.person.name.clone(),
                    status: status(a.status),
                    is_self: guest && is_me(&a.person.email),
                }),
        )
        .collect();
    let response = own.filter(|_| guest).map(|a| match status(a.status) {
        GuestStatus::Yes => Rsvp::Yes,
        GuestStatus::Maybe => Rsvp::Maybe,
        GuestStatus::No => Rsvp::No,
        GuestStatus::Unanswered | GuestStatus::Organizer => Rsvp::Unanswered,
    });
    Event {
        title: e.title.clone(),
        when: e.when.clone(),
        details: Details {
            occurrence: if rid.is_some() {
                Occurrence::Instance
            } else {
                Occurrence::Single
            },
            series_id: rid.map(|_| e.uid.clone()).unwrap_or_default(),
            original_start_ms: rid.and_then(original_start),
            own_guest_copy: guest,
            web_url: e.url.clone(),
            etag: etag.to_owned(),
            conference: e.conference().map(|url| ConferenceState {
                kind: ConferenceKind::Other,
                state: RoomState::Ready(url.to_owned()),
            }),
            location: e.location.clone(),
            notes: e.notes.clone(),
            role,
            response,
            cancelled: e.status == hyperbox_ical::Status::Cancelled,
            pending: false,
            guests,
        },
    }
}

fn status(partstat: hyperbox_ical::PartStat) -> GuestStatus {
    match partstat {
        hyperbox_ical::PartStat::Accepted => GuestStatus::Yes,
        hyperbox_ical::PartStat::Tentative => GuestStatus::Maybe,
        hyperbox_ical::PartStat::Declined => GuestStatus::No,
        hyperbox_ical::PartStat::NeedsAction | hyperbox_ical::PartStat::Delegated => {
            GuestStatus::Unanswered
        }
    }
}

fn original_start(rid: &str) -> Option<i64> {
    let at = match rid.len() {
        8 => jiff::civil::Date::strptime("%Y%m%d", rid)
            .ok()?
            .at(0, 0, 0, 0),
        16 => jiff::civil::DateTime::strptime("%Y%m%dT%H%M%SZ", rid).ok()?,
        _ => return None,
    };
    Some(
        at.to_zoned(jiff::tz::TimeZone::UTC)
            .ok()?
            .timestamp()
            .as_millisecond(),
    )
}
