//! Calendar changes by someone else (calendar.md "Notifications" C4, C5, C6, C8, CR2,
//! CR3): each pass compares the events of the next 60 days with the copy seen at the last pass
//! (the store keeps it, so changes made while Hyperbox was closed are found too). No IO here.
use std::collections::HashMap;

use crate::calendar_week::mutations::OwnChanges;
use hyperbox_core::contract::calendar::{CalendarEvent, GuestStatus, Role, Rsvp, When};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

/// How far ahead changes notify. Within the sync window (`hyperbox_sync::calendar_window`).
pub(super) const HORIZON_MS: i64 = 60 * 86_400_000;

/// One occurrence as the last pass saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Seen {
    pub calendar: i64,
    pub uid: String,
    pub title: String,
    pub all_day: bool,
    pub start_ms: i64,
    pub end_ms: i64,
    /// The local date it starts on.
    pub date: String,
    pub place: String,
    pub join: Option<String>,
    pub cancelled: bool,
    /// The account is invited, so a change is someone else's.
    pub guest: bool,
    /// The account's copy, which can answer.
    pub own_copy: bool,
    pub answer: Option<Rsvp>,
    /// Who changes it: the organizer's name, else address (CN2).
    pub organizer: String,
    pub series: bool,
    pub etag: String,
}

impl Seen {
    /// `None` while a change made here waits to be sent: it is not someone else's.
    pub fn of(event: &CalendarEvent, tz: &TimeZone) -> Option<Self> {
        let d = &event.details;
        if d.pending {
            return None;
        }
        let (all_day, start_ms, end_ms, date) = match &event.when {
            When::Timed { start, end, .. } => {
                let day = jiff::Timestamp::from_millisecond(*start)
                    .ok()?
                    .to_zoned(tz.clone());
                (false, *start, *end, day.date().to_string())
            }
            When::AllDay { start, end } => {
                let ms = |d: &str| -> Option<i64> {
                    let day = d.parse::<jiff::civil::Date>().ok()?;
                    Some(day.to_zoned(tz.clone()).ok()?.timestamp().as_millisecond())
                };
                (true, ms(start)?, ms(end)?, start.clone())
            }
        };
        let organizer = d
            .guests
            .iter()
            .find(|g| g.status == GuestStatus::Organizer)
            .map(|g| {
                if g.name.trim().is_empty() {
                    &g.email
                } else {
                    &g.name
                }
            })
            .map(|who| who.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        Some(Self {
            calendar: event.calendar,
            uid: event.uid.clone(),
            title: event.title.split_whitespace().collect::<Vec<_>>().join(" "),
            all_day,
            start_ms,
            end_ms,
            date,
            place: d.location.split_whitespace().collect::<Vec<_>>().join(" "),
            join: d
                .conference
                .as_ref()
                .and_then(|c| c.url())
                .map(str::to_owned),
            cancelled: d.cancelled,
            guest: d.role == Role::Guest,
            own_copy: d.own_guest_copy,
            answer: d.response,
            organizer,
            series: !d.series_id.is_empty(),
            etag: d.etag.clone(),
        })
    }

    pub fn unanswered(&self) -> bool {
        matches!(self.answer, None | Some(Rsvp::Unanswered))
    }

    fn who(&self) -> &str {
        if self.organizer.is_empty() {
            "The organizer"
        } else {
            &self.organizer
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    Time,
    Place,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Invited,
    Changed(Vec<What>),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub id: i64,
    pub kind: Kind,
    /// As it is now; for an event that went away, as it was.
    pub event: Seen,
    pub before: Option<Seen>,
}

/// What changed between the last pass and now. `horizons` is each calendar's horizon at the last
/// pass: a calendar without one was never seen (its first sync, CR2), and an event after the old
/// horizon came in with the window, not from someone. `own` holds what the person changed in
/// Hyperbox since it started: those changes are this PC's (CR2).
pub(super) fn compare(
    before: &HashMap<i64, Seen>,
    horizons: &HashMap<i64, i64>,
    now: &HashMap<i64, Seen>,
    own: &OwnChanges,
    now_ms: i64,
) -> Vec<Found> {
    let mut found = Vec::new();
    for (&id, event) in now {
        let Some(&horizon) = horizons.get(&event.calendar) else {
            continue;
        };
        if own.organized.contains(&event.uid) || !event.guest || event.end_ms <= now_ms {
            continue;
        }
        let kind = match before.get(&id) {
            None if event.start_ms >= horizon || event.start_ms < now_ms => None,
            None => {
                (event.own_copy && event.unanswered() && !event.cancelled).then_some(Kind::Invited)
            }
            Some(old) if event.cancelled && !old.cancelled => Some(Kind::Cancelled),
            Some(_) if event.cancelled => None,
            Some(old) => {
                let what: Vec<_> = [
                    (
                        What::Time,
                        (old.start_ms, old.end_ms) != (event.start_ms, event.end_ms),
                    ),
                    (What::Place, old.place != event.place),
                    (What::Link, old.join != event.join),
                ]
                .into_iter()
                .filter_map(|(what, changed)| changed.then_some(what))
                .collect();
                (!what.is_empty()).then_some(Kind::Changed(what))
            }
        };
        if let Some(kind) = kind {
            found.push(Found {
                id,
                kind,
                event: event.clone(),
                before: before.get(&id).cloned(),
            });
        }
    }
    // An invitation that went away: the organizer cancelled it.
    for (&id, old) in before {
        if !now.contains_key(&id)
            && horizons.contains_key(&old.calendar)
            && old.guest
            && !old.cancelled
            && old.answer != Some(Rsvp::No)
            && old.end_ms > now_ms
            && !own.organized.contains(&old.uid)
            && !own.left.contains(&old.uid)
        {
            found.push(Found {
                id,
                kind: Kind::Cancelled,
                event: old.clone(),
                before: Some(old.clone()),
            });
        }
    }
    found.sort_by_key(|f| (f.event.start_ms, f.id));
    found
}

/// Dates and clock times in the PC's time zone and 12/24 h choice.
pub(super) struct Clock {
    pub tz: TimeZone,
    pub twelve_hour: bool,
}

impl Clock {
    fn time(&self, ms: i64) -> String {
        let format = if self.twelve_hour {
            "%-I:%M %p"
        } else {
            "%H:%M"
        };
        self.zoned(ms)
            .map_or_else(String::new, |z| z.strftime(format).to_string())
    }

    fn day(&self, event: &Seen) -> String {
        match event.date.parse::<jiff::civil::Date>() {
            Ok(date) => date.strftime("%a %-d %b").to_string(),
            Err(_) => event.date.clone(),
        }
    }

    fn zoned(&self, ms: i64) -> Option<jiff::Zoned> {
        Some(
            jiff::Timestamp::from_millisecond(ms)
                .ok()?
                .to_zoned(self.tz.clone()),
        )
    }

    /// "Fri 21 Nov, 14:00–15:00", or "Fri 21 Nov" for an all-day event.
    fn span(&self, event: &Seen) -> String {
        if event.all_day {
            self.day(event)
        } else {
            format!(
                "{}, {}–{}",
                self.day(event),
                self.time(event.start_ms),
                self.time(event.end_ms)
            )
        }
    }

    /// "Fri 21 Nov, 14:00", or "Fri 21 Nov" for an all-day event.
    fn start(&self, event: &Seen) -> String {
        if event.all_day {
            self.day(event)
        } else {
            format!("{}, {}", self.day(event), self.time(event.start_ms))
        }
    }
}

/// C4: "Lina Haddad invited you · Fri 21 Nov, 14:00–15:00", and with a conflict a second line
/// "Same time as “Standup”".
pub(super) fn invited(event: &Seen, conflict: Option<&str>, clock: &Clock) -> String {
    let mut body = format!("{} invited you · {}", event.who(), clock.span(event));
    if let Some(other) = conflict {
        body.push_str(&format!("\nSame time as “{other}”"));
    }
    body
}

/// The title of the first other timed event that overlaps `event`, that the account goes to.
pub(super) fn conflict<'a>(
    event: &Seen,
    id: i64,
    others: &'a HashMap<i64, Seen>,
) -> Option<&'a str> {
    if event.all_day {
        return None;
    }
    let mut overlapping: Vec<_> = others
        .iter()
        .filter(|(other, e)| {
            **other != id
                && !e.all_day
                && !e.cancelled
                && e.answer != Some(Rsvp::No)
                && e.start_ms < event.end_ms
                && event.start_ms < e.end_ms
        })
        .map(|(_, e)| e)
        .collect();
    overlapping.sort_by_key(|e| e.start_ms);
    overlapping.first().map(|e| e.title.as_str())
}

/// C5–C5c.
pub(super) fn changed(event: &Seen, before: &Seen, what: &[What], clock: &Clock) -> String {
    let who = event.who();
    match what {
        [What::Time] => {
            let was = if before.date == event.date {
                format!("It was at {}.", clock.time(before.start_ms))
            } else {
                format!("It was on {}.", clock.start(before))
            };
            let was = if before.all_day {
                format!("It was on {}.", clock.day(before))
            } else {
                was
            };
            format!("{who} moved it to {}.\n{was}", clock.span(event))
        }
        [What::Place] if event.place.is_empty() => format!("{who} removed the place."),
        [What::Place] if before.place.is_empty() => {
            format!("{who} changed the place to {}.", event.place)
        }
        [What::Place] => format!(
            "{who} changed the place to {}.\nIt was {}.",
            event.place, before.place
        ),
        [What::Link] => format!("{who} changed the video link."),
        _ => {
            let names: Vec<_> = what
                .iter()
                .map(|w| match w {
                    What::Time => "time",
                    What::Place => "place",
                    What::Link => "video link",
                })
                .collect();
            let list = match names.as_slice() {
                [a, b] => format!("{a} and {b}"),
                [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
                [] => String::new(),
            };
            let place = if event.place.is_empty() {
                String::new()
            } else {
                format!(" · {}", event.place)
            };
            format!("{who} changed the {list}:\n{}{place}.", clock.start(event))
        }
    }
}

/// C6, C6a: title "Design review cancelled".
pub(super) fn cancelled(event: &Seen, clock: &Clock) -> (String, String) {
    let body = if event.series {
        format!(
            "{} cancelled {}. The other dates stay.",
            event.who(),
            clock.day(event)
        )
    } else {
        format!("{} cancelled {}.", event.who(), clock.start(event))
    };
    (format!("{} cancelled", title_or(&event.title)), body)
}

/// C8: "4 calendar updates" with "1 invitation, 2 changed, 1 cancelled.", after time away
/// prefixed "While you were away: ".
pub(super) fn summary(found: &[&Found], away: bool) -> (String, String) {
    let count = |pick: fn(&Kind) -> bool| found.iter().filter(|f| pick(&f.kind)).count();
    let invited = count(|k| *k == Kind::Invited);
    let changed = count(|k| matches!(k, Kind::Changed(_)));
    let cancelled = count(|k| *k == Kind::Cancelled);
    let parts: Vec<_> = [
        (
            invited,
            if invited == 1 {
                "1 invitation".into()
            } else {
                format!("{invited} invitations")
            },
        ),
        (changed, format!("{changed} changed")),
        (cancelled, format!("{cancelled} cancelled")),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(_, text)| text)
    .collect();
    let body = format!("{}.", parts.join(", "));
    let body = if away {
        format!("While you were away: {body}")
    } else {
        body
    };
    (format!("{} calendar updates", found.len()), body)
}

pub(super) fn title_or(title: &str) -> &str {
    if title.is_empty() {
        "Untitled event"
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn seen(start_ms: i64) -> Seen {
        Seen {
            calendar: 1,
            uid: "design".into(),
            title: "Design review".into(),
            all_day: false,
            start_ms,
            end_ms: start_ms + 60 * MIN,
            date: "2026-11-21".into(),
            place: "Room 4".into(),
            join: None,
            cancelled: false,
            guest: true,
            own_copy: true,
            answer: Some(Rsvp::Unanswered),
            organizer: "Lina Haddad".into(),
            series: false,
            etag: "1".into(),
        }
    }

    fn clock() -> Clock {
        Clock {
            tz: TimeZone::UTC,
            twelve_hour: false,
        }
    }

    // 2026-11-21 14:00 UTC.
    const AT_14: i64 = 1_795_269_600_000;

    fn horizons() -> HashMap<i64, i64> {
        [(1, AT_14 + HORIZON_MS)].into()
    }

    #[test]
    fn a_new_invitation_notifies_but_not_a_first_sync_the_window_or_the_past() {
        let now: HashMap<_, _> = [(7, seen(AT_14))].into();
        let found = compare(
            &HashMap::new(),
            &horizons(),
            &now,
            &OwnChanges::default(),
            AT_14 - 60 * MIN,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Invited);
        assert_eq!(
            invited(&found[0].event, Some("Standup"), &clock()),
            "Lina Haddad invited you · Sat 21 Nov, 14:00–15:00\nSame time as “Standup”"
        );
        // The calendar's first sync.
        assert!(
            compare(
                &HashMap::new(),
                &HashMap::new(),
                &now,
                &OwnChanges::default(),
                0
            )
            .is_empty()
        );
        // Beyond the old horizon: the window grew over it.
        let near: HashMap<_, _> = [(1, AT_14 - MIN)].into();
        assert!(compare(&HashMap::new(), &near, &now, &OwnChanges::default(), 0).is_empty());
        // Already answered, or organized by the account.
        let mut answered = seen(AT_14);
        answered.answer = Some(Rsvp::Yes);
        let mut mine = seen(AT_14);
        mine.guest = false;
        for event in [answered, mine] {
            let now: HashMap<_, _> = [(7, event)].into();
            assert!(
                compare(
                    &HashMap::new(),
                    &horizons(),
                    &now,
                    &OwnChanges::default(),
                    0
                )
                .is_empty()
            );
        }
    }

    #[test]
    fn time_place_and_link_changes_by_the_organizer() {
        let before: HashMap<_, _> = [(7, seen(AT_14))].into();
        let mut moved = seen(AT_14 + 60 * MIN);
        moved.etag = "2".into();
        let now: HashMap<_, _> = [(7, moved.clone())].into();
        let found = compare(&before, &horizons(), &now, &OwnChanges::default(), 0);
        assert_eq!(found[0].kind, Kind::Changed(vec![What::Time]));
        assert_eq!(
            changed(&moved, &before[&7], &[What::Time], &clock()),
            "Lina Haddad moved it to Sat 21 Nov, 15:00–16:00.\nIt was at 14:00."
        );
        let mut room = seen(AT_14);
        room.place = "Room 6".into();
        assert_eq!(
            changed(&room, &before[&7], &[What::Place], &clock()),
            "Lina Haddad changed the place to Room 6.\nIt was Room 4."
        );
        let mut both = moved.clone();
        both.place = "Room 6".into();
        both.join = Some("https://meet.example.com/x".into());
        let now: HashMap<_, _> = [(7, both.clone())].into();
        let found = compare(&before, &horizons(), &now, &OwnChanges::default(), 0);
        let Kind::Changed(what) = &found[0].kind else {
            panic!()
        };
        assert_eq!(
            changed(&both, &before[&7], what, &clock()),
            "Lina Haddad changed the time, place and video link:\nSat 21 Nov, 15:00 · Room 6."
        );
        // The title alone is not one of the default changes (CN3).
        let mut renamed = seen(AT_14);
        renamed.title = "Design sync".into();
        let now: HashMap<_, _> = [(7, renamed)].into();
        assert!(compare(&before, &horizons(), &now, &OwnChanges::default(), 0).is_empty());
    }

    #[test]
    fn a_change_made_in_hyperbox_or_after_the_end_is_quiet() {
        let before: HashMap<_, _> = [(7, seen(AT_14))].into();
        let now: HashMap<_, _> = [(7, seen(AT_14 + 60 * MIN))].into();
        let own = OwnChanges {
            organized: ["design".to_owned()].into(),
            ..OwnChanges::default()
        };
        assert!(compare(&before, &horizons(), &now, &own, 0).is_empty());
        assert!(
            compare(
                &before,
                &horizons(),
                &now,
                &OwnChanges::default(),
                AT_14 + 3 * 60 * MIN
            )
            .is_empty()
        );
    }

    #[test]
    fn an_invitation_the_person_left_is_not_cancelled_but_its_changes_show() {
        let own = OwnChanges {
            left: ["design".to_owned()].into(),
            ..OwnChanges::default()
        };
        let before: HashMap<_, _> = [(7, seen(AT_14))].into();
        assert!(compare(&before, &horizons(), &HashMap::new(), &own, 0).is_empty());
        let now: HashMap<_, _> = [(7, seen(AT_14 + 60 * MIN))].into();
        let found = compare(&before, &horizons(), &now, &own, 0);
        assert_eq!(found[0].kind, Kind::Changed(vec![What::Time]));
    }

    #[test]
    fn cancelled_by_flag_or_gone_but_not_a_declined_one() {
        let before: HashMap<_, _> = [(7, seen(AT_14))].into();
        let mut off = seen(AT_14);
        off.cancelled = true;
        let now: HashMap<_, _> = [(7, off)].into();
        assert_eq!(
            compare(&before, &horizons(), &now, &OwnChanges::default(), 0)[0].kind,
            Kind::Cancelled
        );
        let gone = compare(
            &before,
            &horizons(),
            &HashMap::new(),
            &OwnChanges::default(),
            0,
        );
        assert_eq!(gone[0].kind, Kind::Cancelled);
        assert_eq!(
            cancelled(&gone[0].event, &clock()),
            (
                "Design review cancelled".into(),
                "Lina Haddad cancelled Sat 21 Nov, 14:00.".into()
            )
        );
        let mut declined = seen(AT_14);
        declined.answer = Some(Rsvp::No);
        let before: HashMap<_, _> = [(7, declined)].into();
        assert!(
            compare(
                &before,
                &horizons(),
                &HashMap::new(),
                &OwnChanges::default(),
                0
            )
            .is_empty()
        );
        let mut weekly = seen(AT_14);
        weekly.series = true;
        assert_eq!(
            cancelled(&weekly, &clock()).1,
            "Lina Haddad cancelled Sat 21 Nov. The other dates stay."
        );
    }

    #[test]
    fn a_summary_counts_each_kind() {
        let f = |kind| Found {
            id: 1,
            kind,
            event: seen(AT_14),
            before: None,
        };
        let found = [
            f(Kind::Invited),
            f(Kind::Changed(vec![What::Time])),
            f(Kind::Changed(vec![What::Place])),
            f(Kind::Cancelled),
        ];
        let refs: Vec<_> = found.iter().collect();
        assert_eq!(
            summary(&refs, true),
            (
                "4 calendar updates".into(),
                "While you were away: 1 invitation, 2 changed, 1 cancelled.".into()
            )
        );
        assert_eq!(summary(&refs[1..3], false).1, "2 changed.");
    }

    #[test]
    fn a_conflict_is_a_timed_event_that_overlaps() {
        let mut standup = seen(AT_14 + 30 * MIN);
        standup.title = "Standup".into();
        let mut later = seen(AT_14 + 60 * MIN);
        later.title = "Later".into();
        let others: HashMap<_, _> = [(7, seen(AT_14)), (8, standup), (9, later)].into();
        assert_eq!(conflict(&others[&7], 7, &others), Some("Standup"));
    }
}
