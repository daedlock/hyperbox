//! The object builder (P-16a): an object from its item rows, and scope edits through
//! `hyperbox_ical::scope` that give what `gmail/calendar/actions/series.rs` sends today. The
//! fixtures in `fixtures/objects` are shared with P-16b and P-16c.
use hyperbox_conformance::engine::gmail_account;
use hyperbox_core::contract::Error;
use hyperbox_core::contract::calendar::*;
use hyperbox_core::contract::store::{ObjectCopy, Store};
use hyperbox_ical::scope::Action;
use hyperbox_store::SqliteStore;
use hyperbox_sync::calendar::{CalendarObject, Write, build, edit, object};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    object: ObjectInfo,
    items: Vec<CalendarItem>,
}

fn fixture(name: &str) -> (ObjectInfo, Vec<CalendarItem>) {
    let path = format!(
        "{}/tests/fixtures/objects/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Fixture = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    (fixture.object, fixture.items)
}

/// The weekly series: a master, the moved 2026-11-09, the 2026-11-23 without z@.
fn weekly() -> CalendarObject {
    let (info, items) = fixture("weekly");
    build(info, items).unwrap()
}

fn action(occurrence: Option<&str>, scope: Scope, change: Change) -> Action {
    Action {
        occurrence: occurrence.map(str::to_owned),
        scope,
        change,
        request: "split-1".into(),
        account: "me@example.com".into(),
    }
}

/// A new title, with the guest list that the editor shows.
fn rename(title: &str, guests: &[&str]) -> Change {
    Change::Edit(EventEdit {
        title: Some(title.into()),
        when: None,
        guests: guests.iter().map(|g| g.to_string()).collect(),
        removed_guests: Vec::new(),
        add_meet: false,
    })
}

const EVERYONE: [&str; 3] = ["me@example.com", "a@example.com", "z@example.com"];

fn put(writes: Vec<Write>) -> CalendarObject {
    match <[Write; 1]>::try_from(writes) {
        Ok([Write::Put(object)]) => object,
        other => panic!("{other:?}"),
    }
}

fn rule(object: &CalendarObject) -> (Vec<String>, Vec<String>) {
    let master = object.master.as_ref().unwrap();
    let ItemKind::Master {
        recurrence: Recurrence::Rule { rrule, exdate, .. },
    } = &master.kind
    else {
        panic!("{:?}", master.kind)
    };
    let [rrule] = rrule.as_slice() else {
        panic!("{rrule:?}")
    };
    let mut parts: Vec<String> = rrule.split(';').map(str::to_owned).collect();
    parts.sort();
    (parts, exdate.clone())
}

fn rids(object: &CalendarObject) -> Vec<&str> {
    let rids = object.overrides.iter();
    rids.map(|o| o.key.recurrence_id.as_deref().unwrap())
        .collect()
}

fn emails(item: &CalendarItem) -> Vec<&str> {
    let guests = item.event.details.guests.iter();
    guests.map(|g| g.email.as_str()).collect()
}

fn ms(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn november() -> CalendarRange {
    CalendarRange {
        start_ms: ms("2026-11-01T00:00:00Z"),
        end_ms: ms("2026-12-01T00:00:00Z"),
        start_date: "2026-11-01".into(),
        end_date: "2026-12-01".into(),
    }
}

/// A store with the weekly series as a Google window read gives it: the master with no
/// EXDATE and the 2026-11-16 in `removed`, and a server instance of an older read.
fn stored(path: &std::path::Path) -> (SqliteStore, i64) {
    let (info, mut items) = fixture("weekly");
    let ItemKind::Master {
        recurrence: Recurrence::Rule { exdate, .. },
    } = &mut items[0].kind
    else {
        panic!()
    };
    let removed = std::mem::take(exdate)
        .into_iter()
        .map(|rid| ItemKey {
            uid: "weekly".into(),
            recurrence_id: Some(rid),
        })
        .collect();
    let mut old = items[2].clone();
    old.kind = ItemKind::ServerInstance;
    old.key.recurrence_id = Some("20261130T080000Z".into());
    old.instance = Some("weekly_20261130T080000Z".into());
    old.event.title = "Standup (old read)".into();
    items.push(old);
    let mut store = SqliteStore::open(path).unwrap();
    let account = store.add_account(&gmail_account()).unwrap();
    let mut update = CalendarUpdate::new(
        CalendarInfo {
            remote_id: "primary".into(),
            name: "Work".into(),
            primary: true,
            writable: true,
            ..Default::default()
        },
        1,
    );
    update.coverage = Some(Coverage::Window);
    update.objects = vec![info];
    update.items = items;
    update.removed = removed;
    update.cursor = Some(CalendarCursor("c1".into()));
    let mut sync = store.begin_calendar_sync(account, november()).unwrap();
    sync.window = true;
    assert!(store.apply_calendar_sync(&sync, &[update]).unwrap());
    let calendar = store.calendars().unwrap()[0].id;
    (store, calendar)
}

#[test]
fn the_object_comes_from_the_rows_with_removed_occurrences_as_exdates() {
    let dir = tempfile::tempdir().unwrap();
    let (store, calendar) = stored(&dir.path().join("mail.sqlite3"));
    let read = object(&store, calendar, "weekly", ObjectCopy::Local).unwrap();
    // The server instance of the older read is left out (D5).
    assert_eq!(read, weekly());
    assert!(matches!(
        object(&store, calendar, "nope", ObjectCopy::Local),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn a_damaged_row_is_a_storage_error_and_never_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.sqlite3");
    let (store, calendar) = stored(&path);
    let db = rusqlite::Connection::open(&path).unwrap();
    let master =
        r#"{"title":"Standup","when":{"timed":{"start":1,"end":2,"timezone":"UTC"}},"details":{}}"#;
    for damaged in [
        "",
        "{",
        "null",
        "[]",
        "\"text\"",
        r#"{"title":1}"#,
        r#"{"title":"x","when":{"timed":{"start":"a"}},"details":{}}"#,
        &"[".repeat(10_000),
        // A master without its rules.
        master,
    ] {
        db.execute(
            "UPDATE calendar_items SET event = ? WHERE uid = 'weekly' AND kind = 'master'",
            [damaged],
        )
        .unwrap();
        let read = object(&store, calendar, "weekly", ObjectCopy::Local);
        assert!(
            matches!(read, Err(Error::Storage(_))),
            "{damaged:.40}: {read:?}"
        );
    }
}

/// series.rs: `This` patches the instance alone (`<master>_<RECURRENCE-ID>`).
#[test]
fn this_changes_one_override_and_leaves_the_master_and_the_other_exceptions() {
    let series = weekly();
    let before = &series.overrides;

    // An exception: its own guest list (without z@) stays (HB-192).
    let change = rename("Planning", &["me@example.com", "a@example.com"]);
    let edited = put(edit(
        &series,
        &action(Some("20261123T080000Z"), Scope::This, change),
    )
    .unwrap());
    assert_eq!(edited.master, series.master);
    assert_eq!(
        (edited.revision.as_deref(), &*edited.handle),
        (Some("\"m1\""), "weekly")
    );
    assert_eq!(edited.overrides[0], before[0]);
    let planning = &edited.overrides[1];
    assert_eq!(planning.event.title, "Planning");
    assert_eq!(
        planning.instance.as_deref(),
        Some("weekly_20261123T080000Z")
    );
    assert_eq!(planning.event.details.etag, "\"e2\"");
    assert_eq!(
        planning.event.details.guests,
        before[1].event.details.guests
    );
    assert_eq!(planning.event.when, before[1].event.when);

    // An occurrence without a row: a new override, as its master showed it.
    let change = rename("Planning", &EVERYONE);
    let edited = put(edit(
        &series,
        &action(Some("20261130T080000Z"), Scope::This, change),
    )
    .unwrap());
    assert_eq!(edited.master, series.master);
    assert_eq!(&edited.overrides[..2], &before[..]);
    let made = &edited.overrides[2];
    let master = series.master.as_ref().unwrap();
    assert_eq!(made.key.recurrence_id.as_deref(), Some("20261130T080000Z"));
    assert_eq!(
        (made.kind.clone(), made.instance.clone()),
        (ItemKind::Exception, None)
    );
    assert_eq!(made.event.title, "Planning");
    let at = ms("2026-11-30T08:00:00Z");
    assert_eq!(
        made.event.when,
        When::Timed {
            start: at,
            end: at + 900_000,
            timezone: "Europe/Berlin".into()
        }
    );
    let details = &made.event.details;
    assert_eq!(details.guests, master.event.details.guests);
    assert_eq!(
        (details.series_id.as_str(), details.original_start_ms),
        ("weekly", Some(at))
    );
    assert_eq!(
        (details.occurrence, details.etag.as_str()),
        (Occurrence::Instance, "\"m1\"")
    );

    // A delete: an EXDATE (series.rs deletes the instance).
    let edited = put(edit(
        &series,
        &action(Some("20261102T080000Z"), Scope::This, Change::Delete),
    )
    .unwrap());
    assert_eq!(rule(&edited).1, ["20261116T080000Z", "20261102T080000Z"]);
    assert_eq!(edited.overrides, series.overrides);
}

/// series.rs `trim_series`: COUNT and UNTIL go, `UNTIL=` one second before the occurrence's
/// original start, the EXDATEs stay.
#[test]
fn deleting_following_ends_the_series_a_second_before_the_occurrence() {
    let series = weekly();
    let edited = put(edit(
        &series,
        &action(Some("20261123T080000Z"), Scope::Following, Change::Delete),
    )
    .unwrap());
    let (parts, exdate) = rule(&edited);
    assert_eq!(parts, ["BYDAY=MO", "FREQ=WEEKLY", "UNTIL=20261123T075959Z"]);
    assert_eq!(exdate, ["20261116T080000Z"]);
    // The exception before the cut stays; the one at the cut goes with the series.
    assert_eq!(edited.overrides, series.overrides[..1]);
    let master = edited.master.as_ref().unwrap();
    assert_eq!(master.instance.as_deref(), Some("weekly"));
    assert_eq!(
        master.event.details.guests,
        series.master.as_ref().unwrap().event.details.guests
    );

    // At the series' first occurrence the whole series goes (series.rs: `None`, a delete).
    let writes = edit(
        &series,
        &action(Some("20260105T080000Z"), Scope::Following, Change::Delete),
    )
    .unwrap();
    assert_eq!(
        writes,
        [Write::Delete {
            uid: "weekly".into(),
            handle: "weekly".into(),
            revision: Some("\"m1\"".into())
        }]
    );
}

/// HB-192: a split keeps every exception after the split point, where it was, with its own
/// guest list.
#[test]
fn a_following_split_moves_the_later_exceptions_to_the_new_series() {
    let series = weekly();
    let change = rename("Planning", &EVERYONE);
    let writes = edit(
        &series,
        &action(Some("20261102T080000Z"), Scope::Following, change),
    )
    .unwrap();
    let [Write::Create(new), Write::Put(old)] = writes.as_slice() else {
        panic!("{writes:?}")
    };
    let (parts, _) = rule(old);
    assert_eq!(parts, ["BYDAY=MO", "FREQ=WEEKLY", "UNTIL=20261102T075959Z"]);
    assert!(old.overrides.is_empty());
    assert_eq!(old.master.as_ref().unwrap().event.title, "Standup");

    assert_eq!(
        (new.uid.as_str(), new.revision.clone(), new.handle.as_str()),
        ("split-1", None, "")
    );
    let master = new.master.as_ref().unwrap();
    assert_eq!(
        (master.event.title.as_str(), master.instance.clone()),
        ("Planning", None)
    );
    assert_eq!(master.event.details.etag, "");
    assert_eq!(
        rule(new),
        (
            vec!["BYDAY=MO".into(), "FREQ=WEEKLY".into()],
            vec!["20261116T080000Z".into()]
        )
    );
    assert_eq!(rids(new), ["20261109T080000Z", "20261123T080000Z"]);
    let [moved, fewer] = new.overrides.as_slice() else {
        panic!()
    };
    assert_eq!(moved.event.title, "Standup (moved)");
    assert_eq!(moved.event.when, series.overrides[0].event.when);
    assert_eq!(fewer.event.title, "Planning");
    // The editor sent the master's list with z@: the occurrence without z@ stays without.
    assert_eq!(emails(fewer), ["me@example.com", "a@example.com"]);
    assert_eq!(emails(master), EVERYONE);
    for item in [moved, fewer] {
        assert_eq!(item.key.uid, "split-1");
        assert_eq!(
            (item.instance.clone(), item.event.details.series_id.as_str()),
            (None, "split-1")
        );
    }
}

/// series.rs: `All` patches or deletes the master.
#[test]
fn all_edits_the_master_and_keeps_each_exception_in_place() {
    let series = weekly();
    let change = rename("Planning", &EVERYONE);
    let edited = put(edit(
        &series,
        &action(Some("20261130T080000Z"), Scope::All, change),
    )
    .unwrap());
    let master = edited.master.as_ref().unwrap();
    assert_eq!(master.event.title, "Planning");
    assert_eq!(
        master.event.details.guests,
        series.master.as_ref().unwrap().event.details.guests
    );
    assert_eq!(rule(&edited), rule(&series));
    assert_eq!(rids(&edited), rids(&series));
    let [moved, fewer] = edited.overrides.as_slice() else {
        panic!()
    };
    assert_eq!(moved, &series.overrides[0]);
    assert_eq!(fewer.event.title, "Planning");
    assert_eq!(fewer.instance.as_deref(), Some("weekly_20261123T080000Z"));
    assert_eq!(
        fewer.event.details.guests,
        series.overrides[1].event.details.guests
    );

    let writes = edit(
        &series,
        &action(Some("20261130T080000Z"), Scope::All, Change::Delete),
    )
    .unwrap();
    assert!(matches!(writes.as_slice(), [Write::Delete { uid, .. }] if uid == "weekly"));
}

/// A change of one occurrence (or of the following ones) whose key names the whole series is
/// refused: it would change every occurrence (P-18a). The whole series by its key is the
/// object's change.
#[test]
fn an_occurrence_change_with_the_series_key_is_never_written() {
    let series = weekly();
    for scope in [Scope::This, Scope::Following] {
        for change in [rename("Planning", &EVERYONE), Change::Delete] {
            let refused = edit(&series, &action(None, scope, change));
            assert!(
                matches!(&refused, Err(Error::Rejected(m)) if m.contains("whole series")),
                "{scope:?}: {refused:?}"
            );
        }
    }
    let writes = edit(&series, &action(None, Scope::All, Change::Delete)).unwrap();
    assert!(matches!(writes.as_slice(), [Write::Delete { uid, .. }] if uid == "weekly"));
}

/// D6: without a master, `This` goes by `instance`, `All` by `handle`, `Following` is refused.
#[test]
fn a_series_of_server_instances_edits_by_instance_and_by_handle() {
    let (info, items) = fixture("instances");
    let series = build(info, items).unwrap();
    assert_eq!(series.master, None);
    let second = Some("20261110T150000Z");

    let edited = put(edit(
        &series,
        &action(second, Scope::This, rename("Sync call", &[])),
    )
    .unwrap());
    assert_eq!(edited.master, None);
    assert_eq!(edited.overrides[0], series.overrides[0]);
    let changed = &edited.overrides[1];
    assert_eq!(changed.instance.as_deref(), Some("sync_20261110T150000Z"));
    assert_eq!(
        (changed.kind.clone(), changed.event.title.as_str()),
        (ItemKind::ServerInstance, "Sync call")
    );
    assert_eq!(changed.event.details, series.overrides[1].event.details);

    let edited = put(edit(&series, &action(second, Scope::This, Change::Delete)).unwrap());
    assert_eq!(edited.overrides, series.overrides[..1]);
    // The last known instance goes alone, not the series.
    let first = put(edit(
        &edited,
        &action(Some("20261103T150000Z"), Scope::This, Change::Delete),
    )
    .unwrap());
    assert!(first.overrides.is_empty());

    let change = rename("Sync call", &[]);
    let writes = edit(&series, &action(second, Scope::All, change.clone())).unwrap();
    assert_eq!(
        writes,
        [Write::Series {
            handle: "sync".into(),
            change
        }]
    );
    let writes = edit(&series, &action(second, Scope::All, Change::Delete)).unwrap();
    assert!(matches!(writes.as_slice(), [Write::Delete { handle, .. }] if handle == "sync"));
    let writes = edit(&series, &action(second, Scope::Following, Change::Delete));
    assert!(matches!(writes, Err(Error::Rejected(_))), "{writes:?}");
}

/// A CalDAV object (`instance: None`, keyed by uid): the stored text is edited, so its other
/// lines stay.
#[test]
fn a_caldav_object_keeps_the_lines_that_the_rows_do_not_hold() {
    let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\n\
UID:dav-1\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=Europe/Berlin:20261102T090000\r\n\
DTEND;TZID=Europe/Berlin:20261102T091500\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY;LANGUAGE=en:Review\r\n\
X-EXAMPLE-KEEP:yes\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Soon\r\n\
TRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let start = ms("2026-11-02T08:00:00Z");
    let master = CalendarItem {
        key: ItemKey {
            uid: "dav-1".into(),
            recurrence_id: None,
        },
        kind: ItemKind::Master {
            recurrence: Recurrence::Rule {
                rrule: vec!["FREQ=WEEKLY".into()],
                rdate: vec![],
                exdate: vec![],
            },
        },
        instance: None,
        event: Event {
            title: "Review".into(),
            when: When::Timed {
                start,
                end: start + 900_000,
                timezone: "Europe/Berlin".into(),
            },
            details: Details {
                etag: "\"d1\"".into(),
                ..Details::default()
            },
        },
    };
    let info = ObjectInfo {
        uid: "dav-1".into(),
        revision: Some("\"d1\"".into()),
        handle: "/dav/work/dav-1.ics".into(),
        raw: Some(raw.into()),
    };
    let series = build(info, vec![master]).unwrap();
    let change = rename("Review (short)", &[]);
    let edited = put(edit(
        &series,
        &action(Some("20261109T080000Z"), Scope::This, change),
    )
    .unwrap());
    assert_eq!(edited.handle, "/dav/work/dav-1.ics");
    assert_eq!(edited.overrides[0].instance, None);
    let text = edited.raw.unwrap();
    for line in [
        "X-EXAMPLE-KEEP:yes",
        "SUMMARY;LANGUAGE=en:Review",
        "RRULE:FREQ=WEEKLY",
        "TRIGGER:-PT5M",
        "RECURRENCE-ID;TZID=Europe/Berlin:20261109T090000",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    assert!(text.contains("Review (short)"), "{text}");
}

/// Hostile rows (bad times, rules, keys, guests, text) and actions never panic.
#[test]
fn untrusted_rows_and_actions_never_panic() {
    let mut rng = fastrand::Rng::with_seed(16);
    let pick =
        |rng: &mut fastrand::Rng, values: &[&str]| values[rng.usize(..values.len())].to_owned();
    let rids = [
        "20261109T080000Z",
        "20261123T080000Z",
        "20260105T080000Z",
        "20261109",
        "",
        "garbage",
        "99999999T999999Z",
        "2026110",
    ];
    let rules = [
        "FREQ=WEEKLY;BYDAY=MO",
        "FREQ=DAILY;COUNT=3",
        "FREQ=SECONDLY",
        "FREQ=YEARLY;UNTIL=99991231T000000Z",
        "FREQ=MONTHLY;BYMONTHDAY=31;BYSETPOS=-1",
        "FREQ=WEEKLY;INTERVAL=0",
        "FREQ=DAILY;UNTIL=nope",
        "",
        "COUNT=2",
    ];
    let zones = [
        "Europe/Berlin",
        "",
        "UTC",
        "Nope/Nowhere",
        "America/New_York",
    ];
    let raws = [
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:weekly\r\nDTSTART:20261102T080000Z\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        "BEGIN:VCALENDAR\r\nEND:VCALENDAR",
        "not a calendar",
        "",
    ];
    let (_, base) = fixture("weekly");
    let (mut built, mut written) = (0, 0);
    for _ in 0..3000 {
        let mut items = Vec::new();
        for _ in 0..rng.usize(0..5) {
            let mut item = base[rng.usize(..base.len())].clone();
            item.key.uid = pick(&mut rng, &["weekly", "other", ""]);
            item.key.recurrence_id = rng.bool().then(|| pick(&mut rng, &rids));
            item.kind = match rng.u8(..4) {
                0 => ItemKind::Single,
                1 => ItemKind::Exception,
                2 => ItemKind::ServerInstance,
                _ => ItemKind::Master {
                    recurrence: Recurrence::Rule {
                        rrule: (0..rng.usize(0..3))
                            .map(|_| pick(&mut rng, &rules))
                            .collect(),
                        rdate: (0..rng.usize(0..2))
                            .map(|_| pick(&mut rng, &rids))
                            .collect(),
                        exdate: (0..rng.usize(0..2))
                            .map(|_| pick(&mut rng, &rids))
                            .collect(),
                    },
                },
            };
            item.event.when = if rng.bool() {
                let start = [i64::MIN, -1, 0, ms("2026-11-02T08:00:00Z"), i64::MAX][rng.usize(..5)];
                When::Timed {
                    start,
                    end: start.saturating_add(rng.i64(-1..2) * 900_000),
                    timezone: pick(&mut rng, &zones),
                }
            } else {
                When::AllDay {
                    start: pick(&mut rng, &["2026-11-02", "", "2026-13-40", "9999-12-31"]),
                    end: pick(&mut rng, &["2026-11-03", "2026-11-02", "x"]),
                }
            };
            item.event.title = pick(&mut rng, &["", "Standup", "\u{0}\r\nBEGIN:VEVENT", "é"]);
            if rng.bool() {
                let guests = &mut item.event.details.guests;
                guests.push(Guest {
                    email: pick(
                        &mut rng,
                        &["", " A@EXAMPLE.COM ", "me@example.com", "x\r\ny"],
                    ),
                    name: String::new(),
                    status: [GuestStatus::Organizer, GuestStatus::No][rng.usize(..2)],
                    is_self: rng.bool(),
                });
            }
            items.push(item);
        }
        let info = ObjectInfo {
            uid: "weekly".into(),
            revision: None,
            handle: "weekly".into(),
            raw: rng.bool().then(|| pick(&mut rng, &raws)),
        };
        let Ok(object) = build(info, items) else {
            continue;
        };
        built += 1;
        for _ in 0..3 {
            let scope = [Scope::This, Scope::Following, Scope::All][rng.usize(..3)];
            let change = match rng.u8(..5) {
                0 => Change::Delete,
                1 => Change::Remove,
                2 => Change::Answer(Rsvp::No),
                3 => rename("", &[]),
                _ => Change::Edit(EventEdit {
                    title: Some("Moved".into()),
                    when: Some(When::Timed {
                        start: ms("2026-11-04T10:00:00Z"),
                        end: ms("2026-11-04T11:00:00Z"),
                        timezone: pick(&mut rng, &zones),
                    }),
                    guests: vec![pick(&mut rng, &["b@example.com", "", "me@example.com"])],
                    removed_guests: vec!["a@example.com".into()],
                    add_meet: false,
                }),
            };
            let occurrence = rng.bool().then(|| pick(&mut rng, &rids));
            written +=
                usize::from(edit(&object, &action(occurrence.as_deref(), scope, change)).is_ok());
        }
    }
    // The cases reach the scope edits, and some of them write.
    assert!(
        built > 500 && written > 500,
        "{built} built, {written} written"
    );
}
