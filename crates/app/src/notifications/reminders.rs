//! Calendar reminders (HB-160, calendar.md "Notifications" C1, C1a, C1b, C2, C2b): which
//! reminder is due now, its words, and when the next one is. No IO: the delivery loop reads
//! the events and the fired marks from the store and shows the result.
use std::collections::HashSet;

use hyperbox_core::contract::calendar::{CalendarEvent, Rsvp, When};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

const MINUTE: i64 = 60_000;
/// The reminder before a timed event, when the event names none (CN4).
const BEFORE: i64 = 10 * MINUTE;
/// A reminder found later than this fired while the PC slept or Hyperbox was closed (CR6).
const LATE: i64 = MINUTE;
/// An all-day event's reminder: 9:00 on its first day.
const ALL_DAY_AT: Time = Time::constant(9, 0, 0, 0);

/// One event occurrence the reminders look at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Upcoming {
    /// The store's stable id of the occurrence (`e:<id>` in the calendar view).
    pub id: i64,
    pub calendar: i64,
    pub title: String,
    pub all_day: bool,
    pub start_ms: i64,
    pub end_ms: i64,
    /// The local date it starts on, as the calendar view opens it.
    pub date: String,
    pub place: String,
    pub join: Option<String>,
}

impl Upcoming {
    /// `None` for an event that gets no reminders: cancelled, or declined.
    pub fn of(id: i64, event: &CalendarEvent, tz: &TimeZone) -> Option<Self> {
        let details = &event.details;
        if details.cancelled || details.response == Some(Rsvp::No) {
            return None;
        }
        let (all_day, start_ms, end_ms, date) = match &event.when {
            When::Timed { start, end, .. } => {
                let local = jiff::Timestamp::from_millisecond(*start)
                    .ok()?
                    .to_zoned(tz.clone());
                (false, *start, *end, local.date())
            }
            When::AllDay { start, end } => {
                let (start, end) = (start.parse::<Date>().ok()?, end.parse::<Date>().ok()?);
                let at = |d: Date| -> Option<i64> {
                    Some(d.to_zoned(tz.clone()).ok()?.timestamp().as_millisecond())
                };
                (true, at(start)?, at(end)?, start)
            }
        };
        Some(Self {
            id,
            calendar: event.calendar,
            title: event.title.trim().to_owned(),
            all_day,
            start_ms,
            end_ms,
            date: date.to_string(),
            place: details
                .location
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            join: details
                .conference
                .as_ref()
                .and_then(|c| c.url())
                .map(str::to_owned),
        })
    }

    /// Its reminders as (mark, time), in time order. The mark names the occurrence and its
    /// start, so a moved event reminds again.
    fn reminders(&self, tz: &TimeZone) -> Vec<(String, i64)> {
        let mark = |kind: &str| format!("{}:{}:{kind}", self.id, self.start_ms);
        if self.all_day {
            let at = self
                .date
                .parse::<Date>()
                .ok()
                .and_then(|d| d.to_datetime(ALL_DAY_AT).to_zoned(tz.clone()).ok())
                .map_or(self.start_ms, |z| z.timestamp().as_millisecond());
            vec![(mark("day"), at)]
        } else {
            vec![
                (mark("before"), self.start_ms - BEFORE),
                (mark("start"), self.start_ms),
            ]
        }
    }
}

/// A reminder to show now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Due {
    pub event: Upcoming,
    /// Every reminder of the event up to now: all are fired once this one shows.
    pub marks: Vec<String>,
    /// Found after its time (CR6): a missed reminder.
    pub late: bool,
}

/// The reminders due at `now_ms` that have not fired, one per event (the latest that applies),
/// and the time of the next reminder after now.
pub(super) fn due(
    events: &[Upcoming],
    fired: &HashSet<String>,
    now_ms: i64,
    tz: &TimeZone,
) -> (Vec<Due>, Option<i64>) {
    let mut found = Vec::new();
    let mut next: Option<i64> = None;
    for event in events.iter().filter(|e| e.end_ms > now_ms) {
        let reminders = event.reminders(tz);
        let passed: Vec<_> = reminders.iter().filter(|(_, at)| *at <= now_ms).collect();
        if let Some((mark, at)) = passed.last()
            && !fired.contains(mark)
        {
            found.push(Due {
                event: event.clone(),
                marks: passed.iter().map(|(m, _)| m.clone()).collect(),
                late: now_ms - at > LATE,
            });
        }
        if let Some((_, at)) = reminders.iter().find(|(_, at)| *at > now_ms) {
            next = Some(next.map_or(*at, |n| n.min(*at)));
        }
    }
    (found, next)
}

/// Every mark that `due` could ask about, to read them from the store in one query.
pub(super) fn marks(events: &[Upcoming], tz: &TimeZone) -> Vec<String> {
    events
        .iter()
        .flat_map(|e| e.reminders(tz).into_iter().map(|(m, _)| m))
        .collect()
}

/// The body: "In 10 minutes", "Now", "Started 5 minutes ago" or "Today", then the place and,
/// with 2+ accounts, the account.
pub(super) fn words(event: &Upcoming, account: Option<&str>, now_ms: i64) -> String {
    let when = if event.all_day {
        "Today".to_owned()
    } else if now_ms < event.start_ms {
        match (event.start_ms - now_ms + MINUTE - 1) / MINUTE {
            1 => "In 1 minute".to_owned(),
            n => format!("In {n} minutes"),
        }
    } else {
        match (now_ms - event.start_ms) / MINUTE {
            0 => "Now".to_owned(),
            1 => "Started 1 minute ago".to_owned(),
            n if n < 60 => format!("Started {n} minutes ago"),
            n if n < 120 => "Started 1 hour ago".to_owned(),
            n => format!("Started {} hours ago", n / 60),
        }
    };
    [Some(when.as_str()), Some(event.place.as_str()), account]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// C2b: 2+ missed reminders at once. Title "3 events started"; one line per event, at most 3,
/// "Design review · 14:00", then "and 1 more".
pub(super) fn missed_summary(missed: &[Due], tz: &TimeZone, twelve_hour: bool) -> (String, String) {
    let clock = if twelve_hour { "%-I:%M %p" } else { "%H:%M" };
    let mut lines: Vec<_> = missed
        .iter()
        .take(3)
        .map(|d| {
            let at = if d.event.all_day {
                "today".to_owned()
            } else {
                jiff::Timestamp::from_millisecond(d.event.start_ms)
                    .map(|t| t.to_zoned(tz.clone()).strftime(clock).to_string())
                    .unwrap_or_default()
            };
            format!("{} · {at}", title_or(&d.event.title))
        })
        .collect();
    if missed.len() > lines.len() {
        lines.push(format!("and {} more", missed.len() - lines.len()));
    }
    (format!("{} events started", missed.len()), lines.join("\n"))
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

    fn tz() -> TimeZone {
        TimeZone::get("Europe/Berlin").unwrap()
    }

    fn timed(id: i64, start_ms: i64) -> Upcoming {
        Upcoming {
            id,
            calendar: 1,
            title: "Design review".into(),
            all_day: false,
            start_ms,
            end_ms: start_ms + 60 * MINUTE,
            date: "2026-11-21".into(),
            place: "Room 4".into(),
            join: Some("https://meet.example.com/abc".into()),
        }
    }

    #[test]
    fn ten_minutes_before_then_at_the_start_each_once() {
        let event = timed(7, 100 * MINUTE);
        let events = [event.clone()];
        let mut fired = HashSet::new();
        let (none, next) = due(&events, &fired, 80 * MINUTE, &tz());
        assert!(none.is_empty());
        assert_eq!(next, Some(90 * MINUTE));

        let (before, next) = due(&events, &fired, 90 * MINUTE, &tz());
        assert_eq!(before.len(), 1);
        assert!(!before[0].late);
        assert_eq!(words(&event, None, 90 * MINUTE), "In 10 minutes · Room 4");
        assert_eq!(next, Some(100 * MINUTE));
        fired.extend(before[0].marks.clone());
        assert!(
            due(&events, &fired, 95 * MINUTE, &tz()).0.is_empty(),
            "fires once"
        );

        let (start, next) = due(&events, &fired, 100 * MINUTE, &tz());
        assert_eq!(start.len(), 1);
        assert_eq!(
            words(&event, Some("Work"), 100 * MINUTE),
            "Now · Room 4 · Work"
        );
        assert_eq!(next, None);
        fired.extend(start[0].marks.clone());
        assert!(due(&events, &fired, 120 * MINUTE, &tz()).0.is_empty());
    }

    #[test]
    fn a_missed_reminder_shows_the_latest_once_and_nothing_after_the_end() {
        let event = timed(7, 100 * MINUTE);
        let events = [event.clone()];
        // Asleep over both reminders: one notification, the start one, marked late.
        let (missed, _) = due(&events, &HashSet::new(), 105 * MINUTE, &tz());
        assert_eq!(missed.len(), 1);
        assert!(missed[0].late);
        assert_eq!(missed[0].marks.len(), 2, "the reminder before is spent too");
        assert_eq!(
            words(&event, None, 105 * MINUTE),
            "Started 5 minutes ago · Room 4"
        );
        // Asleep over the one before only.
        let (soon, _) = due(&events, &HashSet::new(), 97 * MINUTE, &tz());
        assert!(soon[0].late);
        assert_eq!(words(&event, None, 97 * MINUTE), "In 3 minutes · Room 4");
        // An event that ended gives nothing.
        assert!(
            due(&events, &HashSet::new(), 161 * MINUTE, &tz())
                .0
                .is_empty()
        );
    }

    #[test]
    fn a_moved_event_reminds_again() {
        let event = timed(7, 100 * MINUTE);
        let (first, _) = due(
            std::slice::from_ref(&event),
            &HashSet::new(),
            90 * MINUTE,
            &tz(),
        );
        let fired: HashSet<_> = first[0].marks.iter().cloned().collect();
        let moved = timed(7, 120 * MINUTE);
        let (again, _) = due(&[moved], &fired, 110 * MINUTE, &tz());
        assert_eq!(again.len(), 1);
    }

    #[test]
    fn an_all_day_event_reminds_at_nine_on_its_first_day() {
        let tz = tz();
        let event = CalendarEvent {
            calendar: 1,
            uid: "u".into(),
            title: " Lina's birthday ".into(),
            when: When::AllDay {
                start: "2026-11-21".into(),
                end: "2026-11-22".into(),
            },
            details: Default::default(),
        };
        let day = Upcoming::of(3, &event, &tz).unwrap();
        assert_eq!(day.title, "Lina's birthday");
        let nine = jiff::civil::date(2026, 11, 21)
            .at(9, 0, 0, 0)
            .to_zoned(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        let (early, next) = due(
            std::slice::from_ref(&day),
            &HashSet::new(),
            nine - MINUTE,
            &tz,
        );
        assert!(early.is_empty());
        assert_eq!(next, Some(nine));
        let (at, _) = due(std::slice::from_ref(&day), &HashSet::new(), nine, &tz);
        assert_eq!(at.len(), 1);
        assert_eq!(words(&day, None, nine), "Today");
    }

    #[test]
    fn cancelled_and_declined_events_get_no_reminders() {
        let mut event = CalendarEvent {
            calendar: 1,
            uid: "u".into(),
            title: "Standup".into(),
            when: When::Timed {
                start: 100 * MINUTE,
                end: 130 * MINUTE,
                timezone: "UTC".into(),
            },
            details: Default::default(),
        };
        assert!(Upcoming::of(1, &event, &tz()).is_some());
        event.details.response = Some(Rsvp::No);
        assert!(Upcoming::of(1, &event, &tz()).is_none());
        event.details.response = Some(Rsvp::Maybe);
        event.details.cancelled = true;
        assert!(Upcoming::of(1, &event, &tz()).is_none());
    }

    #[test]
    fn two_or_more_missed_reminders_give_one_summary() {
        let tz = TimeZone::UTC;
        let missed: Vec<_> = (1..=4)
            .map(|n| Due {
                event: Upcoming {
                    title: format!("Event {n}"),
                    ..timed(n, n * 60 * MINUTE)
                },
                marks: vec![],
                late: true,
            })
            .collect();
        let (title, body) = missed_summary(&missed, &tz, false);
        assert_eq!(title, "4 events started");
        assert_eq!(
            body,
            "Event 1 · 01:00\nEvent 2 · 02:00\nEvent 3 · 03:00\nand 1 more"
        );
        let (_, twelve) = missed_summary(&missed[3..], &tz, true);
        assert_eq!(twelve, "Event 4 · 4:00 AM");
    }
}
