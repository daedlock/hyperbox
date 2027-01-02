//! The conflict state of the Event card (contract v16c): what differs between the
//! person's copy and the provider's, in the card's words. The store keeps both copies; this
//! picks the item the card shows, lists only the fields that differ, and names the case.
use hyperbox_core::contract::calendar::{
    CalendarItem, CalendarObject, Conflict, Guest, GuestStatus, ItemKind, When,
};
use hyperbox_store::calendar_conflicts::StoredConflict;
use jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

/// One open conflict as the card and the week show it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    /// The local calendar ("c:N") and the object: what "Keep mine" and "Use …'s" name.
    pub calendar: String,
    pub uid: String,
    /// "edit", "series", "occurrence", "deleted" (gone there) or "deletedHere".
    pub kind: &'static str,
    pub provider: String,
    pub title: String,
    pub head: String,
    pub body: String,
    pub rows: Vec<Row>,
    /// The guests that "Keep mine" invites again when the provider deleted the event.
    pub guests: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Row {
    pub label: String,
    pub mine: String,
    pub theirs: String,
    pub mine_note: String,
    pub theirs_note: String,
    /// Notes: cut after three lines.
    pub long: bool,
}

/// The shown conflicts by calendar and uid, and the ones whose "Keep mine" waits to be sent.
pub(super) type OpenConflicts = (HashMap<(i64, String), Conflict>, Vec<(i64, String)>);

/// The open conflicts by local calendar and object uid. A conflict whose "Keep mine" waits to
/// be sent is not shown: the event shows the sync mark instead.
pub(super) fn open(conflicts: Vec<StoredConflict>) -> OpenConflicts {
    let mut shown = HashMap::new();
    let mut keeping = Vec::new();
    for c in conflicts {
        if c.keeping {
            keeping.push((c.calendar, c.uid));
        } else {
            shown.insert((c.calendar, c.uid), c.copies);
        }
    }
    (shown, keeping)
}

fn items(object: &CalendarObject) -> impl Iterator<Item = &CalendarItem> {
    object.master.iter().chain(&object.overrides)
}

/// Everyone on the event, as the card's guest list counts them.
fn guests(item: &CalendarItem) -> BTreeSet<(String, String)> {
    (item.event.details.guests.iter())
        .map(|g| (g.email.trim().to_lowercase(), g.name.clone()))
        .collect()
}

/// The guests an invitation goes to: not the organizer, not the person.
fn invited(item: &CalendarItem) -> Vec<&Guest> {
    (item.event.details.guests.iter())
        .filter(|g| g.status != GuestStatus::Organizer && !g.is_self)
        .collect()
}

/// "Omar and Dalia", "Omar, Dalia and Sara"; more than three: "the 5 guests".
fn first_names(guests: &[&Guest]) -> String {
    let names: Vec<&str> = (guests.iter())
        .map(|g| match g.name.trim() {
            "" => g.email.trim(),
            name => crate::view::first_name_in(name),
        })
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] if names.len() <= 3 => format!("{} and {last}", rest.join(", ")),
        _ => format!("the {} guests", names.len()),
    }
}

/// The fields of an item that the person sees in the card.
fn same(a: &CalendarItem, b: &CalendarItem) -> bool {
    let (x, y) = (&a.event, &b.event);
    x.title == y.title
        && x.when == y.when
        && x.details.location == y.details.location
        && x.details.notes == y.details.notes
        && guests(a)
            .iter()
            .map(|g| &g.0)
            .eq(guests(b).iter().map(|g| &g.0))
        && x.details.cancelled == y.details.cancelled
}

/// The card's view of the conflict on the object `uid`, for the occurrence `rid` it shows.
pub(super) fn view(
    calendar: i64,
    uid: &str,
    copies: &Conflict,
    provider: &str,
    rid: Option<&str>,
    tz: &TimeZone,
) -> View {
    let provider = if provider.is_empty() {
        "The server"
    } else {
        provider
    };
    let mut view = View {
        calendar: format!("c:{calendar}"),
        uid: uid.to_owned(),
        kind: "edit",
        provider: provider.to_owned(),
        title: String::new(),
        head: format!("{provider} has a newer version"),
        body: format!(
            "It also changed in {provider} after your change. You see your version until you choose."
        ),
        rows: Vec::new(),
        guests: 0,
    };
    let master = |o: &CalendarObject| o.master.clone();
    match (&copies.local, &copies.remote) {
        (Some(local), None) => {
            let Some(mine) = master(local) else {
                return view;
            };
            view.kind = "deleted";
            view.title.clone_from(&mine.event.title);
            let invited = invited(&mine);
            view.guests = invited.len();
            view.head = format!("Deleted in {provider}");
            view.body = match view.guests {
                0 => format!(
                    "You changed this event here, and it was deleted in {provider}. Keep mine adds it again."
                ),
                _ => format!(
                    "You changed this event here, and it was deleted in {provider}. Keep mine adds it again and invites {} again.",
                    first_names(&invited)
                ),
            };
            view.rows.push(Row {
                label: "Event".into(),
                mine: "Changed".into(),
                mine_note: time(&mine.event.when, tz),
                theirs: "Deleted".into(),
                ..Row::default()
            });
        }
        (None, Some(remote)) => {
            let Some(theirs) = master(remote) else {
                return view;
            };
            view.kind = "deletedHere";
            view.title.clone_from(&theirs.event.title);
            view.body = format!("You deleted this event here, and it changed in {provider}.");
            for (label, value) in [
                ("Time", time(&theirs.event.when, tz)),
                ("Place", theirs.event.details.location.clone()),
            ] {
                if !value.is_empty() {
                    view.rows.push(Row {
                        label: label.into(),
                        mine: "Deleted".into(),
                        theirs: value,
                        ..Row::default()
                    });
                }
            }
        }
        (Some(local), Some(remote)) => {
            let find = |o: &CalendarObject, rid: Option<&str>| {
                items(o)
                    .find(|i| i.key.recurrence_id.as_deref() == rid)
                    .cloned()
            };
            let differs = |rid: Option<&str>| match (find(local, rid), find(remote, rid)) {
                (Some(a), Some(b)) => !same(&a, &b),
                (None, None) => false,
                _ => true,
            };
            let overrides: BTreeSet<Option<&str>> = (local.overrides.iter())
                .chain(&remote.overrides)
                .map(|o| o.key.recurrence_id.as_deref())
                .filter(|rid| differs(*rid))
                .collect();
            let whole = differs(None)
                || (local.master.as_ref())
                    .zip(remote.master.as_ref())
                    .is_some_and(|(a, b)| a.kind != b.kind);
            let pick = if whole || overrides.is_empty() {
                None
            } else if overrides.contains(&rid) {
                rid
            } else {
                overrides.first().copied().flatten()
            };
            let mine = find(local, pick).or_else(|| master(local));
            let theirs = find(remote, pick).or_else(|| master(remote));
            let (Some(mine), Some(theirs)) = (mine, theirs) else {
                return view;
            };
            view.title.clone_from(&mine.event.title);
            if pick.is_some() {
                view.kind = "occurrence";
                view.body = format!(
                    "This occurrence only: {}. The other events in the series do not change.",
                    day(&mine.event.when, tz)
                );
            } else if matches!(mine.kind, ItemKind::Master { .. }) {
                view.kind = "series";
                view.head = format!("{provider} has a newer version of the series");
                view.body =
                    "All events in the series. You see your version until you choose.".into();
            }
            view.rows = rows(&mine, &theirs, tz);
        }
        (None, None) => {}
    }
    view
}

/// The fields that differ, in the card's order.
fn rows(mine: &CalendarItem, theirs: &CalendarItem, tz: &TimeZone) -> Vec<Row> {
    let (a, b) = (&mine.event, &theirs.event);
    let text = |label: &str, x: String, y: String, long: bool| {
        (x != y).then(|| Row {
            label: label.into(),
            mine: x,
            theirs: y,
            long,
            ..Row::default()
        })
    };
    let mut rows: Vec<Row> = [
        text("Title", a.title.clone(), b.title.clone(), false),
        text("Time", time(&a.when, tz), time(&b.when, tz), false),
        text(
            "Place",
            a.details.location.clone(),
            b.details.location.clone(),
            false,
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    let (x, y) = (guests(mine), guests(theirs));
    let emails =
        |s: &BTreeSet<(String, String)>| s.iter().map(|g| g.0.clone()).collect::<BTreeSet<_>>();
    if emails(&x) != emails(&y) {
        let named = |only: &BTreeSet<(String, String)>, other: &BTreeSet<(String, String)>| {
            let theirs = emails(other);
            let names: Vec<_> = (only.iter())
                .filter(|g| !theirs.contains(&g.0))
                .map(|g| {
                    if g.1.is_empty() {
                        g.0.clone()
                    } else {
                        g.1.clone()
                    }
                })
                .collect();
            names.join(", ")
        };
        let count = |n: usize| match n {
            1 => "1 guest".to_owned(),
            n => format!("{n} guests"),
        };
        let (added, dropped) = (named(&y, &x), named(&x, &y));
        rows.push(Row {
            label: "Guests".into(),
            mine: count(x.len()),
            theirs: count(y.len()),
            theirs_note: [
                (!added.is_empty()).then(|| format!("Adds {added}")),
                (!dropped.is_empty()).then(|| format!("Removes {dropped}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(". "),
            ..Row::default()
        });
    }
    let state = |c: bool| if c { "Cancelled" } else { "Planned" }.to_owned();
    rows.extend(text(
        "Notes",
        a.details.notes.clone(),
        b.details.notes.clone(),
        true,
    ));
    rows.extend(text(
        "Status",
        state(a.details.cancelled),
        state(b.details.cancelled),
        false,
    ));
    rows
}

fn zoned(ms: i64, tz: &TimeZone) -> Option<jiff::Zoned> {
    Timestamp::from_millisecond(ms)
        .ok()
        .map(|t| t.to_zoned(tz.clone()))
}

/// "1:30 PM", "2 PM".
fn clock(at: &jiff::Zoned) -> String {
    match at.minute() {
        0 => at.strftime("%-I %p").to_string(),
        _ => at.strftime("%-I:%M %p").to_string(),
    }
}

/// "Thursday, November 12".
fn day(when: &When, tz: &TimeZone) -> String {
    match when {
        When::Timed { start, .. } => zoned(*start, tz)
            .map(|z| z.strftime("%A, %B %-d").to_string())
            .unwrap_or_default(),
        When::AllDay { start, .. } => (start.parse::<jiff::civil::Date>().ok())
            .map(|d| d.strftime("%A, %B %-d").to_string())
            .unwrap_or_default(),
    }
}

/// "1:30–2:30 PM", "11 AM–12:30 PM", "Nov 12, 9 PM – Nov 13, 1 AM", "All day".
fn time(when: &When, tz: &TimeZone) -> String {
    let When::Timed { start, end, .. } = when else {
        return "All day".into();
    };
    let (Some(from), Some(to)) = (zoned(*start, tz), zoned(*end, tz)) else {
        return String::new();
    };
    if from.date() != to.date() {
        let at = |z: &jiff::Zoned| format!("{}, {}", z.strftime("%b %-d"), clock(z));
        return format!("{} – {}", at(&from), at(&to));
    }
    let (first, last) = (clock(&from), clock(&to));
    // One AM or PM for both ends: "1:30–2:30 PM".
    match (first.rsplit_once(' '), last.rsplit_once(' ')) {
        (Some((short, x)), Some((_, y))) if x == y => format!("{short}–{last}"),
        _ => format!("{first}–{last}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::calendar::{Details, Event, ItemKey};

    fn single(title: &str, start: i64, place: &str, guests: &[&str]) -> CalendarObject {
        let item = CalendarItem {
            key: ItemKey {
                uid: "sync".into(),
                recurrence_id: None,
            },
            kind: ItemKind::Single,
            instance: Some("sync".into()),
            event: Event {
                title: title.into(),
                when: When::Timed {
                    start,
                    end: start + 3_600_000,
                    timezone: "UTC".into(),
                },
                details: Details {
                    location: place.into(),
                    // The person organizes it: counted as a guest, never invited.
                    guests: (["lina"].iter().chain(guests))
                        .map(|g| Guest {
                            email: format!("{g}@example.com"),
                            name: (*g).into(),
                            status: match *g {
                                "lina" => GuestStatus::Organizer,
                                _ => GuestStatus::Unanswered,
                            },
                            is_self: *g == "lina",
                        })
                        .collect(),
                    ..Details::default()
                },
            },
        };
        CalendarObject {
            uid: "sync".into(),
            revision: Some("r".into()),
            handle: "sync".into(),
            raw: None,
            master: Some(item),
            overrides: Vec::new(),
        }
    }

    /// 12 November 2026, 13:30 UTC.
    const AT: i64 = 1_794_490_200_000;

    #[test]
    fn the_card_lists_only_the_fields_that_differ_and_names_the_case() {
        let utc = TimeZone::UTC;
        let mine = single("Product sync", AT, "Garden room", &["omar", "dalia"]);
        let theirs = single(
            "Product sync",
            AT + 1_800_000,
            "Room 4",
            &["omar", "dalia", "sara"],
        );
        let copies = Conflict {
            local: Some(mine.clone()),
            remote: Some(theirs),
        };
        let edit = view(3, "sync", &copies, "Fastmail", None, &utc);
        assert_eq!(
            (edit.kind, edit.head.as_str()),
            ("edit", "Fastmail has a newer version")
        );
        let rows: Vec<_> = (edit.rows.iter())
            .map(|r| {
                (
                    r.label.as_str(),
                    r.mine.as_str(),
                    r.theirs.as_str(),
                    r.theirs_note.as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Time", "1:30–2:30 PM", "2–3 PM", ""),
                ("Place", "Garden room", "Room 4", ""),
                ("Guests", "3 guests", "4 guests", "Adds sara"),
            ]
        );
        let gone = view(
            3,
            "sync",
            &Conflict {
                local: Some(mine.clone()),
                remote: None,
            },
            "Google",
            None,
            &utc,
        );
        assert_eq!(
            (gone.kind, gone.guests, gone.head.as_str()),
            ("deleted", 2, "Deleted in Google")
        );
        assert!(
            gone.body.ends_with("invites omar and dalia again."),
            "{}",
            gone.body
        );
        let here = view(
            3,
            "sync",
            &Conflict {
                local: None,
                remote: Some(mine),
            },
            "Google",
            None,
            &utc,
        );
        assert_eq!(here.kind, "deletedHere");
        assert_eq!(here.rows[0].mine, "Deleted");
    }
}
