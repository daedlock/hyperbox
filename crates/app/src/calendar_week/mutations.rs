//! Event changes go to the local action queue first (docs/adr/0011): checked here, stored with
//! their local change in one transaction, and sent by the account's engine loop.
use crate::service::{calendar::valid_guests, service};
use hyperbox_core::contract::{
    Error, Result,
    calendar::{
        CalendarRange, Change, ConferenceKind, ConferenceState, EventAction, EventEdit,
        GuestStatus, NewEvent, Occurrence, RepeatRule, Role, RoomState, Rsvp, Scope,
    },
};
use hyperbox_store::{
    calendar::{Calendar, CalendarEvent, Details, Guest, When},
    calendar_queue::LocalChange,
};
use jiff::civil::Date;
use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex},
};

pub(crate) struct Draft {
    pub recurrence: String,
    pub title: String,
    pub span: Span,
    pub request: String,
    pub guests: String,
    pub meet: bool,
}

/// When a new event happens: from one instant to another, or over whole days (the end date is
/// the day after the last one).
pub(crate) enum Span {
    Times { start: i64, end: i64 },
    Days { start: String, end: String },
}

fn id(key: &str, prefix: &str) -> Result<i64> {
    key.strip_prefix(prefix)
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| Error::Invalid("Select a calendar event or calendar.".into()))
}

async fn destination(id: i64) -> Result<Calendar> {
    service()
        .calendar_read(move |store| {
            store
                .calendars()?
                .into_iter()
                .find(|c| c.id == id && c.writable)
                .ok_or_else(|| Error::Invalid("Choose a calendar that you can edit.".into()))
        })
        .await
}

/// The uids of the events that the person changed in Hyperbox since it started: the calendar
/// notifications never tell the person about their own changes made on this PC (calendar.md CR2).
#[derive(Clone, Debug, Default)]
pub(crate) struct OwnChanges {
    /// Events the person organizes: each change is theirs, also in the copy of another of their
    /// accounts that is a guest.
    pub organized: HashSet<String>,
    /// Invitations the person removed or declined: one that then goes away was not cancelled.
    pub left: HashSet<String>,
}

impl OwnChanges {
    fn note(&mut self, uid: &str, change: &Change) {
        match change {
            // The organizer can still move or cancel an event that the person answered.
            Change::Answer(Rsvp::Yes | Rsvp::Maybe | Rsvp::Unanswered) => {
                self.left.remove(uid);
            }
            Change::Answer(Rsvp::No) | Change::Remove => {
                self.left.insert(uid.to_owned());
            }
            _ => {
                self.organized.insert(uid.to_owned());
            }
        }
    }
}

static OWN: LazyLock<Mutex<OwnChanges>> = LazyLock::new(Mutex::default);

pub(crate) fn own_changes() -> OwnChanges {
    OWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

async fn enqueue(calendar: i64, action: EventAction, change: Queued) -> Result<()> {
    OWN.lock()
        .unwrap_or_else(|e| e.into_inner())
        .note(&action.uid, &action.change);
    let svc = service();
    let account = svc
        .calendar_write(move |store| {
            let change = match &change {
                Queued::Save(rows) => LocalChange::Save(rows),
                Queued::Series {
                    uid,
                    series,
                    following,
                    answer,
                } => LocalChange::Series {
                    uid,
                    series: series.as_deref(),
                    following: *following,
                    answer: *answer,
                },
            };
            store.queue_calendar_action(calendar, &action, change)?;
            account_of(store, calendar)
        })
        .await?;
    if let Some(account) = account {
        svc.engine.send_calendar_actions(account);
    }
    Ok(())
}

/// An owned [`LocalChange`] that can move to the store thread.
enum Queued {
    Save(Vec<CalendarEvent>),
    Series {
        uid: String,
        series: Option<String>,
        following: Option<i64>,
        answer: Option<Rsvp>,
    },
}

/// A Meet room the provider makes when it saves the event.
fn pending_meet() -> ConferenceState {
    ConferenceState {
        kind: ConferenceKind::Meet,
        state: RoomState::Pending,
    }
}

fn invited(email: String) -> Guest {
    Guest {
        name: email.clone(),
        email,
        status: GuestStatus::Unanswered,
        is_self: false,
    }
}

/// The occurrences a new series shows until the provider reports it: five years of its rule,
/// at most Google's 730.
fn occurrences(uid: &str, when: &When, rule: &str) -> Vec<When> {
    let range = match when {
        When::Timed { start, .. } => CalendarRange {
            start_ms: *start,
            end_ms: start.saturating_add(5 * 366 * 86_400_000),
            start_date: String::new(),
            end_date: String::new(),
        },
        When::AllDay { start, .. } => {
            let Ok(first) = start.parse::<Date>() else {
                return Vec::new();
            };
            CalendarRange {
                start_ms: 0,
                end_ms: 0,
                start_date: start.clone(),
                end_date: first.saturating_add(jiff::Span::new().years(5)).to_string(),
            }
        }
    };
    let mut master = hyperbox_ical::Event::new(uid, when.clone());
    master.recurrence = Some(hyperbox_ical::Recurrence {
        rrule: vec![rule.to_owned()],
        ..hyperbox_ical::Recurrence::default()
    });
    let expansion = hyperbox_ical::expand(&master, &[], &range);
    (expansion.occurrences.into_iter())
        .take(730)
        .map(|o| o.when)
        .collect()
}

pub(crate) async fn create(calendar_key: String, draft: Draft) -> Result<()> {
    let calendar = destination(id(&calendar_key, "c:")?).await?;
    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        return Err(Error::Invalid("Enter a title for the event.".into()));
    }
    let span_ok = match &draft.span {
        Span::Times { start, end } => start < end,
        Span::Days { start, end } => match (start.parse::<Date>(), end.parse::<Date>()) {
            (Ok(start), Ok(end)) => start < end,
            _ => false,
        },
    };
    if !span_ok {
        return Err(Error::Invalid("Choose an end after the start.".into()));
    }
    let guests: Vec<String> = serde_json::from_str(&draft.guests)
        .map_err(|_| Error::Invalid("Enter valid guest addresses.".into()))?;
    valid_guests(&guests)?;
    // Google keeps the client id without dashes; the local row uses the same id.
    let uid = draft.request.replace('-', "");
    // A timed series repeats in the system's zone; an all-day one repeats by date in any zone.
    let zone = jiff::tz::TimeZone::system();
    let repeat_zone = if draft.recurrence.is_empty() {
        None
    } else {
        match (zone.iana_name(), &draft.span) {
            (Some(name), _) => Some(name.to_owned()),
            (None, Span::Days { .. }) => Some("UTC".to_owned()),
            (None, Span::Times { .. }) => {
                return Err(Error::Invalid(
                    "A named time zone is needed for repeating events.".into(),
                ));
            }
        }
    };
    let when = match draft.span {
        Span::Times { start, end } => When::Timed {
            start,
            end,
            timezone: repeat_zone.clone().unwrap_or_else(|| "UTC".to_owned()),
        },
        Span::Days { start, end } => When::AllDay { start, end },
    };
    let repeat = match repeat_zone {
        Some(timezone) => Some((
            hyperbox_ical::repeat::rule(&draft.recurrence, &when)?,
            RepeatRule {
                draft: draft.recurrence.clone(),
                timezone,
            },
        )),
        None => None,
    };
    let event = CalendarEvent {
        calendar: calendar.id,
        uid: uid.clone(),
        title: title.clone(),
        when: when.clone(),
        details: Details {
            occurrence: Occurrence::Single,
            role: Role::Organizer,
            conference: draft.meet.then(pending_meet),
            guests: guests.iter().cloned().map(invited).collect(),
            ..Default::default()
        },
    };
    // Until Google expands the series, the week shows the occurrences the rule gives.
    let rows = match &repeat {
        Some((rule, _)) => occurrences(&uid, &event.when, rule)
            .into_iter()
            .map(|when| {
                let mut occurrence = event.clone();
                // An all-day occurrence starts at its date's UTC midnight, as a RECURRENCE-ID
                // of a date does.
                let start = match &when {
                    When::Timed { start, .. } => *start,
                    When::AllDay { start, .. } => start
                        .parse::<Date>()
                        .ok()
                        .and_then(|d| d.to_zoned(jiff::tz::TimeZone::UTC).ok())
                        .map_or(0, |d| d.timestamp().as_millisecond()),
                };
                occurrence.uid = format!("{uid}_{start}");
                occurrence.details.series_id.clone_from(&uid);
                occurrence.details.occurrence = Occurrence::Instance;
                occurrence.details.original_start_ms = Some(start);
                occurrence.when = when;
                occurrence
            })
            .collect(),
        None => vec![event],
    };
    let action = EventAction {
        request: draft.request,
        calendar: calendar.remote_id,
        uid: uid.clone(),
        etag: String::new(),
        series: None,
        scope: Scope::This,
        change: Change::Create(NewEvent {
            id: uid,
            title,
            when,
            guests,
            add_meet: draft.meet,
            repeat: repeat.map(|(_, rule)| rule),
        }),
    };
    enqueue(calendar.id, action, Queued::Save(rows)).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Edit {
    key: String,
    title: String,
    etag: String,
    guests: Vec<String>,
    #[serde(default)]
    removed_guests: Vec<String>,
    add_meet: bool,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
}

pub(crate) async fn update(draft: Edit, request: String) -> Result<()> {
    let svc = service();
    let id = id(&draft.key, "e:")?;
    let mut event = svc
        .calendar_read(move |store| store.calendar_event(id))
        .await?;
    let cal = destination(event.calendar).await?;
    if event.details.role != Role::Organizer
        || event.details.cancelled
        || draft.etag != event.details.etag
    {
        return Err(Error::Invalid(
            "This event changed. Reopen it before editing.".into(),
        ));
    }
    let when = match (
        &event.when,
        draft.start_ms,
        draft.end_ms,
        draft.start_date,
        draft.end_date,
    ) {
        (_, None, None, None, None) => None,
        (When::Timed { timezone, .. }, Some(start), Some(end), None, None) if start < end => {
            Some(When::Timed {
                start,
                end,
                timezone: timezone.clone(),
            })
        }
        (When::AllDay { .. }, None, None, Some(start), Some(end)) if start < end => {
            Some(When::AllDay { start, end })
        }
        _ => return Err(Error::Invalid("Choose an end after the start.".into())),
    };
    let mut addresses = Vec::new();
    for email in draft.guests {
        let email = email.trim();
        if email.is_empty()
            || email.chars().any(char::is_whitespace)
            || !email
                .split_once('@')
                .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@'))
        {
            return Err(Error::Invalid(
                "Enter a valid email address for each guest.".into(),
            ));
        }
        if !addresses
            .iter()
            .any(|a: &String| a.eq_ignore_ascii_case(email))
        {
            addresses.push(email.to_owned());
        }
    }
    valid_guests(&addresses)?;
    let title = draft.title.trim();
    if title.is_empty() {
        return Err(Error::Invalid("Enter an event title.".into()));
    }
    let edit = EventEdit {
        title: (title != event.title.trim()).then(|| title.to_owned()),
        when,
        guests: addresses,
        removed_guests: draft.removed_guests,
        add_meet: draft.add_meet,
    };
    if let Some(title) = &edit.title {
        event.title.clone_from(title);
    }
    if let Some(when) = &edit.when {
        event.when = when.clone();
    }
    event.details.guests.retain(|g| {
        g.status == GuestStatus::Organizer
            || !edit
                .removed_guests
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&g.email))
    });
    for email in &edit.guests {
        if !event
            .details
            .guests
            .iter()
            .any(|g| g.email.eq_ignore_ascii_case(email))
        {
            event.details.guests.push(invited(email.clone()));
        }
    }
    if edit.add_meet && event.details.conference.is_none() {
        event.details.conference = Some(pending_meet());
    }
    let action = EventAction {
        request,
        calendar: cal.remote_id,
        uid: event.uid.clone(),
        etag: event.details.etag.clone(),
        series: None,
        scope: Scope::This,
        change: Change::Edit(edit),
    };
    enqueue(cal.id, action, Queued::Save(vec![event])).await
}

pub(crate) async fn act(
    key: String,
    etag: String,
    action: String,
    scope: String,
    request: String,
) -> Result<()> {
    let svc = service();
    let local_id = id(&key, "e:")?;
    let event = svc
        .calendar_read(move |store| store.calendar_event(local_id))
        .await?;
    let calendar = destination(event.calendar).await?;
    if event.details.cancelled || event.details.etag != etag {
        return Err(Error::Invalid(
            "This event changed. Reopen it before continuing.".into(),
        ));
    }
    let role = event.details.role;
    if role == Role::Guest && !event.details.own_guest_copy {
        return Err(Error::Invalid(
            "Open the invitation on your own calendar.".into(),
        ));
    }
    let change = match (role, action.as_str()) {
        (Role::Guest, "remove") if scope == "this" => Change::Remove,
        (Role::Organizer, "delete") => Change::Delete,
        (Role::Guest, "accepted") => Change::Answer(Rsvp::Yes),
        (Role::Guest, "tentative") => Change::Answer(Rsvp::Maybe),
        (Role::Guest, "declined") => Change::Answer(Rsvp::No),
        _ => {
            return Err(Error::Invalid(
                "This action is unavailable for this event.".into(),
            ));
        }
    };
    let scope = match scope.as_str() {
        "this" => Scope::This,
        "all" => Scope::All,
        "following" => Scope::Following,
        _ => return Err(Error::Invalid("Choose a valid event scope.".into())),
    };
    let series = (!event.details.series_id.is_empty()).then(|| event.details.series_id.clone());
    if scope != Scope::This && series.is_none() {
        return Err(Error::Invalid(
            "Refresh this calendar before changing a series.".into(),
        ));
    }
    let following = if scope == Scope::Following {
        Some(event.details.original_start_ms.ok_or_else(|| {
            Error::Invalid("Refresh this occurrence before changing the series.".into())
        })?)
    } else {
        None
    };
    let answer = match change {
        Change::Answer(answer) => Some(answer),
        _ => None,
    };
    let local = Queued::Series {
        uid: event.uid.clone(),
        series: series.clone().filter(|_| scope != Scope::This),
        following,
        answer,
    };
    let action = EventAction {
        request,
        calendar: calendar.remote_id,
        uid: event.uid,
        etag,
        series,
        scope,
        change,
    };
    enqueue(calendar.id, action, local).await
}

/// The account of the local calendar `calendar`, after a write: its engine sends the change.
fn account_of(
    store: &hyperbox_store::SqliteStore,
    calendar: i64,
) -> Result<Option<hyperbox_core::contract::model::AccountId>> {
    Ok(store
        .calendars()?
        .into_iter()
        .find(|c| c.id == calendar)
        .map(|c| c.account))
}

/// "Keep mine" on the conflict of the object `uid`: queued, then sent by the engine.
pub(super) async fn keep(
    calendar_key: String,
    uid: String,
    request: String,
) -> Result<Option<hyperbox_core::contract::model::AccountId>> {
    let calendar = id(&calendar_key, "c:")?;
    let svc = service();
    let account = svc
        .calendar_write(move |store| {
            store.keep_calendar_version(calendar, &uid, &request)?;
            account_of(store, calendar)
        })
        .await?;
    if let Some(account) = account {
        svc.engine.send_calendar_actions(account);
    }
    Ok(account)
}

/// "Use <Provider>'s": the provider's copy becomes the rows at once. The two copies come back
/// for an undo.
pub(super) async fn use_provider(
    calendar_key: String,
    uid: String,
) -> Result<(i64, String, hyperbox_core::contract::calendar::Conflict)> {
    let calendar = id(&calendar_key, "c:")?;
    let range = hyperbox_sync::calendar_window(jiff::Timestamp::now().as_millisecond())?;
    let copies = service()
        .calendar_write({
            let uid = uid.clone();
            move |store| store.use_provider_version(calendar, &uid, &range)
        })
        .await?;
    Ok((calendar, uid, copies))
}

/// The undo of "Use <Provider>'s", which works as "Keep mine" (`request` names it).
pub(super) async fn reopen(
    calendar: i64,
    uid: String,
    copies: hyperbox_core::contract::calendar::Conflict,
    request: String,
) -> Result<()> {
    let range = hyperbox_sync::calendar_window(jiff::Timestamp::now().as_millisecond())?;
    let svc = service();
    let account = svc
        .calendar_write(move |store| {
            store.reopen_calendar_conflict(calendar, &uid, &copies, &request, &range)?;
            account_of(store, calendar)
        })
        .await?;
    if let Some(account) = account {
        svc.engine.send_calendar_actions(account);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_not_a_change_of_the_event() {
        let mut own = OwnChanges::default();
        own.note("review", &Change::Answer(Rsvp::Yes));
        assert!(own.organized.is_empty() && own.left.is_empty());
        own.note("review", &Change::Answer(Rsvp::No));
        assert!(own.organized.is_empty());
        assert!(own.left.contains("review"));
        // The person goes after all: a cancel is news again.
        own.note("review", &Change::Answer(Rsvp::Maybe));
        assert!(own.left.is_empty());
        own.note("review", &Change::Remove);
        assert!(own.left.contains("review"));
        own.note("standup", &Change::Delete);
        assert!(own.organized.contains("standup"));
    }
}
