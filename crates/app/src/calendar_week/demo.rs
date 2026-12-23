//! The calendar fixture uses the same SQLite queries as a real profile. It is populated only
//! when a user opens Calendar and lives entirely in this process.
use hyperbox_core::contract::{
    Result,
    calendar::{
        CalendarInfo, ConferenceKind, ConferenceState, GuestStatus, Occurrence, Role, RoomState,
        Rsvp,
    },
    model::Account,
    store::Store,
};
use hyperbox_store::{
    SqliteStore,
    calendar::{CalendarEvent, Details, Guest, When},
};
use jiff::{ToSpan, civil::date, tz::TimeZone};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

pub(super) fn fixture(accounts: &[Account]) -> Result<SqliteStore> {
    let mut store = SqliteStore::in_memory()?;
    let mut by_name = HashMap::new();
    let mut ordered = accounts.to_vec();
    ordered.sort_by_key(|a| a.id);
    for account in &ordered {
        let id = store.add_account(account)?;
        // The server colors of the CalendarWeek artboard: Google, Fastmail and a
        // Nextcloud blue near Personal; On call has none.
        let names: &[(&str, Option<&str>)] = match account.tone {
            1 => &[
                ("Personal", Some("#4986e7")),
                ("Family", Some("#fad165")),
                ("Birthdays", Some("#16a765")),
            ],
            2 => &[
                ("Team", Some("#8e6bbf")),
                ("Interviews", Some("#d0566a")),
                ("Releases", Some("#36a3a9")),
            ],
            3 => &[("Projects", Some("#0082c9")), ("On call", None)],
            _ => &[],
        };
        for (index, &(name, color)) in names.iter().enumerate() {
            let info = CalendarInfo {
                remote_id: name.into(),
                name: name.into(),
                primary: index == 0,
                // Birthdays and a shared Releases calendar are read-only, as on the servers.
                writable: !matches!(name, "Birthdays" | "Releases"),
                color: color.map(Into::into),
                ..Default::default()
            };
            let calendar = store.save_calendar(id, &info, index as u8 + 1)?;
            by_name.insert(name, calendar);
        }
    }
    let mut events = Vec::new();
    let monday = date(2026, 11, 9);
    let zone = TimeZone::system();
    for &(day, from, to, title, cal, place) in TIMED {
        let Some(&calendar) = by_name.get(cal) else {
            continue;
        };
        let date = monday
            .checked_add(day.days())
            .map_err(super::range::invalid)?;
        let millis = |minutes: i16| {
            zone.to_timestamp(date.at((minutes / 60) as i8, (minutes % 60) as i8, 0, 0))
                .map(|t| t.as_millisecond())
                .map_err(super::range::invalid)
        };
        let mut details = Details {
            occurrence: if title == "Standup" {
                Occurrence::Instance
            } else {
                Occurrence::Single
            },
            series_id: if title == "Standup" {
                "demo-standup".into()
            } else {
                String::new()
            },
            original_start_ms: Some(millis(from)?),
            role: Role::Organizer,
            location: place.into(),
            ..Default::default()
        };
        let response = match title {
            "Product sync" => Some(Rsvp::Yes),
            "Sprint planning" => Some(Rsvp::Unanswered),
            "Research interviews" => Some(Rsvp::Maybe),
            "Calendar sync" => Some(Rsvp::No),
            "Release review" => {
                details.cancelled = true;
                Some(Rsvp::Yes)
            }
            _ => None,
        };
        if let Some(response) = response {
            details.role = Role::Guest;
            details.own_guest_copy = true;
            details.response = Some(response);
            details.guests = [
                ("Lina Haddad", GuestStatus::Organizer, false),
                ("Omar Ali", response.into(), true),
                ("Dalia Mansour", GuestStatus::Maybe, false),
            ]
            .map(|(name, status, is_self)| Guest {
                name: name.into(),
                email: format!(
                    "{}@example.com",
                    name.split_whitespace()
                        .next()
                        .unwrap_or("guest")
                        .to_lowercase()
                ),
                status,
                is_self,
            })
            .into();
        }
        if title == "Product sync" && conflict_case().is_some() {
            // The conflict demo: the person organizes it, so both choices are theirs.
            details.role = Role::Organizer;
            details.own_guest_copy = false;
            details.response = None;
            for guest in &mut details.guests {
                guest.is_self = guest.status == GuestStatus::Organizer;
                if guest.is_self {
                    guest.name = "Lina Haddad".into();
                }
            }
        }
        if title == "Product sync" {
            details.conference = Some(ConferenceState {
                kind: ConferenceKind::Meet,
                state: RoomState::Ready("https://meet.example.com/product-sync".into()),
            });
            details.notes =
                "Review the release checklist and agree on owners for the remaining issues.".into();
        }
        details.pending = title == "Ship notes";
        events.push(CalendarEvent {
            calendar,
            uid: format!("{day}-{from}"),
            title: title.into(),
            when: When::Timed {
                start: millis(from)?,
                end: millis(to)?,
                timezone: zone.iana_name().unwrap_or("local").into(),
            },
            details,
        });
    }
    for (day, span, title, cal) in [
        (0, 2, "On call", "On call"),
        (2, 3, "Ferrous Days", "Projects"),
        (3, 1, "Dalia’s birthday", "Birthdays"),
        (4, 4, "Trip to Alexandria", "Personal"),
    ] {
        let Some(&calendar) = by_name.get(cal) else {
            continue;
        };
        let from = monday
            .checked_add(day.days())
            .map_err(super::range::invalid)?;
        let to = from
            .checked_add(span.days())
            .map_err(super::range::invalid)?;
        events.push(CalendarEvent {
            calendar,
            uid: format!("day-{day}"),
            title: title.into(),
            when: When::AllDay {
                start: from.to_string(),
                end: to.to_string(),
            },
            details: Details {
                occurrence: Occurrence::Single,
                role: Role::Organizer,
                ..Default::default()
            },
        });
    }
    // The events the demo booking service wrote (hyperbox_booking::DemoService): the calendar
    // shows them with the booking mark.
    if let Some(&calendar) = by_name.get("Personal") {
        for (uid, title, start, end, name, email) in [
            (
                "booking-b4",
                "Omar Ali · 30 min meeting",
                "2026-11-12T10:30:00Z",
                "2026-11-12T11:00:00Z",
                "Omar Ali",
                "omar@example.com",
            ),
            (
                "booking-b1",
                "Lena Fischer · Intro call",
                "2026-11-13T14:00:00Z",
                "2026-11-13T14:20:00Z",
                "Lena Fischer",
                "lena@example.com",
            ),
        ] {
            let ms = |at: &str| {
                at.parse::<jiff::Timestamp>()
                    .map(|t| t.as_millisecond())
                    .map_err(super::range::invalid)
            };
            events.push(CalendarEvent {
                calendar,
                uid: uid.into(),
                title: title.into(),
                when: When::Timed {
                    start: ms(start)?,
                    end: ms(end)?,
                    timezone: zone.iana_name().unwrap_or("local").into(),
                },
                details: Details {
                    occurrence: Occurrence::Single,
                    role: Role::Organizer,
                    location: "Google Meet".into(),
                    guests: vec![Guest {
                        name: name.into(),
                        email: email.into(),
                        status: GuestStatus::Yes,
                        is_self: false,
                    }],
                    ..Default::default()
                },
            });
        }
    }
    store.save_calendar_events(&events)?;
    if let (Some(case), Some(&calendar)) = (conflict_case(), by_name.get("Team")) {
        conflict(&mut store, calendar, &case)?;
    }
    Ok(store)
}

/// `HYPERBOX_DEMO_CONFLICT`: "edit", "deleted" (gone on the server) or "deletedHere" (deleted
/// here, changed on the server). The QML tests and the conflict captures use it.
fn conflict_case() -> Option<String> {
    std::env::var("HYPERBOX_DEMO_CONFLICT").ok()
}

/// A conflict on Product sync as the engine makes one: a queued change, then a newer
/// server copy as the Google adapter reads it, so the store keeps both.
fn conflict(store: &mut SqliteStore, calendar: i64, case: &str) -> Result<()> {
    use hyperbox_core::contract::calendar::{
        ActionEnd, CalendarObject, Change, EventAction, EventEdit, LocalChange, NextAction, Scope,
    };
    use hyperbox_core::contract::store::ObjectCopy;
    let uid = "3-810";
    let Some((info, items)) = store.calendar_object(calendar, uid, ObjectCopy::Local)? else {
        return Ok(());
    };
    let mut theirs = CalendarObject {
        uid: info.uid,
        revision: Some("\"v2\"".into()),
        handle: info.handle,
        raw: None,
        master: items.into_iter().next(),
        overrides: Vec::new(),
    };
    if let Some(master) = &mut theirs.master {
        if let When::Timed { start, end, .. } = &mut master.event.when {
            *start += 30 * 60_000;
            *end += 30 * 60_000;
        }
        master.event.details.location = "Room 4".into();
        master.event.details.guests.push(Guest {
            name: "Sara Kamel".into(),
            email: "sara@example.com".into(),
            status: GuestStatus::Unanswered,
            is_self: false,
        });
    }
    let account = store
        .calendars()?
        .into_iter()
        .find(|c| c.id == calendar)
        .map(|c| c.account);
    let action = EventAction {
        request: "6f1d2c3b4a5968778695a4b3c2d1e0f0".into(),
        calendar: "Team".into(),
        uid: uid.into(),
        etag: String::new(),
        series: None,
        scope: Scope::This,
        change: match case {
            "deletedHere" => Change::Delete,
            _ => Change::Edit(EventEdit {
                title: None,
                when: None,
                guests: Vec::new(),
                removed_guests: Vec::new(),
                add_meet: false,
            }),
        },
    };
    let mine = store
        .calendar_events(0, i64::MAX, "0000-01-01", "9999-12-31")?
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.uid == uid)
        .collect::<Vec<_>>();
    let change = match case {
        "deletedHere" => LocalChange::Series {
            uid,
            series: None,
            following: None,
            answer: None,
        },
        _ => LocalChange::Save(&mine),
    };
    store.queue_calendar_action(calendar, &action, change)?;
    let Some(account) = account else {
        return Ok(());
    };
    if let NextAction::Due(queued) = store.next_calendar_action(account, i64::MAX)? {
        let remote = (case != "deleted").then(|| Box::new(theirs));
        store.finish_calendar_action(queued.id, ActionEnd::Conflict(remote))?;
    }
    Ok(())
}

fn sync_accounts(store: &mut SqliteStore, accounts: &[Account]) -> Result<bool> {
    let existing: HashMap<_, _> = store.accounts()?.into_iter().map(|a| (a.id, a)).collect();
    let updates: Vec<Account> = accounts
        .iter()
        .filter(|a| existing.get(&a.id).is_some_and(|current| current != *a))
        .cloned()
        .collect();
    if updates.is_empty() {
        return Ok(false);
    }
    store.update_accounts(&updates)?;
    Ok(true)
}

pub(crate) fn read<R>(
    accounts: &[Account],
    f: impl FnOnce(&mut SqliteStore) -> Result<R>,
) -> Result<R> {
    static CACHE: OnceLock<Mutex<Option<SqliteStore>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if cache.is_none() {
        *cache = Some(fixture(accounts)?);
    }
    let store = cache.as_mut().expect("calendar fixture initialized");
    // Keep account metadata (names, colors, sort order) in sync with the live demo Service
    // without rewriting SQLite when nothing changed.
    sync_accounts(store, accounts)?;
    f(store)
}

// Monday first, local minutes from midnight. Matches the approved CalendarWeek artboard.
const TIMED: &[(i32, i16, i16, &str, &str, &str)] = &[
    (0, 570, 600, "Weekly planning", "Team", ""),
    (0, 660, 720, "Design review: calendar", "Projects", "Room 4"),
    (0, 780, 840, "Lunch with Lina", "Personal", "Kazoku"),
    (0, 1110, 1170, "Gym: legs", "Personal", ""),
    (1, 570, 585, "Standup", "Team", ""),
    (1, 600, 690, "Focus: sync engine", "Projects", ""),
    (
        1,
        840,
        900,
        "Interview: Rust engineer",
        "Interviews",
        "Room 2",
    ),
    (1, 1140, 1260, "Dinner at Nour’s", "Family", "Zamalek"),
    (2, 570, 585, "Standup", "Team", ""),
    (2, 660, 705, "1:1 with Omar", "Team", ""),
    (2, 750, 810, "Dentist", "Personal", "Dr. Aziz clinic"),
    (2, 960, 1020, "Release 0.9 go/no-go", "Projects", ""),
    (3, 570, 585, "Standup", "Team", ""),
    (3, 600, 660, "Q4 offsite planning", "Team", "Garden room"),
    (3, 810, 870, "Product sync", "Team", "Garden room"),
    (3, 900, 960, "Call with the landlord", "Personal", ""),
    (3, 1050, 1110, "Deploy window", "On call", ""),
    (4, 570, 585, "Standup", "Team", ""),
    (
        4,
        600,
        720,
        "Offsite venue visit",
        "Team",
        "The print works",
    ),
    (4, 840, 870, "Interview debrief", "Interviews", ""),
    (4, 1200, 1320, "Cinema with Dalia", "Personal", ""),
    (
        5,
        660,
        780,
        "Brunch with the family",
        "Family",
        "Maison Thomas",
    ),
    (5, 960, 1020, "Fix the balcony door", "Family", ""),
    (6, 600, 690, "Long run", "Personal", "Corniche"),
    (6, 1080, 1140, "Call Mum", "Family", ""),
    // The next week exercises the invitation, cancellation and offline grid states.
    (7, 600, 660, "Sprint planning", "Team", "Garden room"),
    (8, 600, 660, "Research interviews", "Interviews", ""),
    (9, 600, 660, "Calendar sync", "Team", ""),
    (10, 600, 660, "Release review", "Releases", ""),
    (11, 600, 660, "Ship notes", "Projects", ""),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_sync_skips_unchanged_accounts_and_writes_changes() {
        let mut first = crate::service::gmail_api_account("first@example.com", "First", 1);
        first.id = hyperbox_core::contract::model::AccountId(1);
        let mut second = crate::service::gmail_api_account("second@example.com", "Second", 2);
        second.id = hyperbox_core::contract::model::AccountId(2);
        let mut accounts = vec![first, second];
        let mut store = fixture(&accounts).unwrap();

        assert!(
            !sync_accounts(&mut store, &accounts).unwrap(),
            "unchanged demo accounts skip update_accounts"
        );

        accounts[0].settings = crate::account_order::with_position(&accounts[0].settings, 1);
        accounts[1].settings = crate::account_order::with_position(&accounts[1].settings, 0);
        assert!(
            sync_accounts(&mut store, &accounts).unwrap(),
            "changed demo accounts sync into the fixture"
        );
        assert!(
            !sync_accounts(&mut store, &accounts).unwrap(),
            "subsequent reads with the same order skip update_accounts"
        );

        let mut stored = store.accounts().unwrap();
        crate::account_order::sort(&mut stored);
        assert_eq!(stored[0].id, accounts[1].id);
        assert_eq!(stored[1].id, accounts[0].id);
    }
}
