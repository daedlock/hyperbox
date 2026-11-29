//! Checks on a real Outlook.com or Microsoft 365 account what `FakeGraph` only assumes. For the
//! owner to run by hand; agents never run it (no real accounts in tool runs).
//!
//! ```text
//! cargo run -p hyperbox-graph --example probe -- <account-id>                   # read-only checks
//! cargo run -p hyperbox-graph --example probe -- <account-id> --write           # also the write checks
//! cargo run -p hyperbox-graph --example probe -- <account-id> --deleted-master  # also the 404 check
//! ```
//!
//! `<account-id>`: the Hyperbox account number of a Microsoft account. The probe first reads the
//! account from the app's database (read-only, `HYPERBOX_DATA_DIR` or `$XDG_DATA_HOME/Hyperbox`)
//! and stops unless it is a Microsoft account: a Google token must never go to Microsoft. Only
//! then does it read the refresh token from the keyring (a rotated token is saved back, as the
//! app does). The output is one line per check: PASS, FAIL, SKIP or NOTE, with an error kind at
//! most. It never prints an id, a name, an address or event text.
//!
//! Read-only checks:
//! - `calendars`: the calendar list.
//! - `per-calendar-delta`: `/me/calendars/{id}/calendarView/delta` for every calendar.
//! - `shared-calendar-path`: an event of a calendar another person shared, read under
//!   `/me/calendars/{calendar}/events/{id}`.
//! - `deleted-master` (`--deleted-master`): the probe finds the recurring event titled
//!   `Hyperbox probe (delete me)` in the calendar `Hyperbox probe`, asks the owner to delete the
//!   series in Outlook, and reads its master again. PASS: Graph answers 404 (the sync removes a
//!   master only then). FAIL: the master is still readable (for example from Deleted Items).
//!
//! Write checks (`--write`) touch only a calendar the owner made for this, named
//! `Hyperbox probe`, and in it only:
//! - `transaction-dedupe`: two creates with one `transactionId`. PASS: one event. The probe
//!   deletes the events it made (by the ids its creates gave, and by the transaction id in a
//!   delta as a backup) and prints a NOTE with the count of any it could not delete.
//! - `patch-empty-values`: an event the owner made in that calendar in the next 30 days, with
//!   the title `Hyperbox probe`, a location and a description, no attendees, not all-day, and
//!   organized by this account (else SKIP). The probe clears the location and the description,
//!   and sends `attendees: []` and `isAllDay: false`, which change nothing on such an event; no
//!   invitation goes out.

use std::collections::{BTreeSet, HashMap};
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;

use hyperbox_auth::{
    MICROSOFT, MICROSOFT_GRAPH, OAuth, OAuthClient, SecretKind, SecretService, Secrets, Tokens,
};
use hyperbox_core::contract::model::{AccountId, GrantId, Issuer};
use hyperbox_graph::{
    Attendee, Calendar, DateTimeTimeZone, Draft, EmailAddress, Event, EventType, Graph, ItemBody,
    Location, Span, Write,
};
use jiff::{SignedDuration, Timestamp};
use rusqlite::{Connection, OpenFlags, OptionalExtension};

const PROBE_CALENDAR: &str = "Hyperbox probe";
const PROBE_TITLE: &str = "Hyperbox probe";
const DELETE_ME: &str = "Hyperbox probe (delete me)";

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let Some(account) = args.next().and_then(|a| a.parse::<i64>().ok()) else {
        eprintln!("usage: probe <account-id> [--write] [--deleted-master]");
        std::process::exit(2);
    };
    let flags: Vec<String> = args.collect();
    let write = flags.iter().any(|f| f == "--write");
    let deleted_master = flags.iter().any(|f| f == "--deleted-master");
    let account = AccountId(account);
    if let Err(why) = stored_account(account).and_then(microsoft_account) {
        println!("FAIL account ({why})");
        return;
    }
    let graph = match connect(account).await {
        Ok(graph) => graph,
        Err(why) => {
            println!("FAIL sign-in ({why})");
            return;
        }
    };
    let calendars = match graph.calendars().await {
        Ok(calendars) => {
            println!("PASS calendars ({} found)", calendars.len());
            calendars
        }
        Err(err) => {
            println!("FAIL calendars ({err})");
            return;
        }
    };
    let window = Span {
        start: Timestamp::now() - SignedDuration::from_hours(24),
        end: Timestamp::now() + SignedDuration::from_hours(24 * 30),
    };
    per_calendar_delta(&graph, &calendars, window).await;
    shared_calendar_path(&graph, &calendars, window).await;
    let probe = calendars.iter().find(|c| c.name == PROBE_CALENDAR);
    let no_probe = format!("no calendar named \"{PROBE_CALENDAR}\"");
    match (deleted_master, probe) {
        (false, _) => println!("SKIP deleted-master (run with --deleted-master)"),
        (true, None) => println!("SKIP deleted-master ({no_probe})"),
        (true, Some(probe)) => deleted_master_check(&graph, probe, window).await,
    }
    match (write, probe) {
        (false, _) => {
            println!("SKIP transaction-dedupe (run with --write)");
            println!("SKIP patch-empty-values (run with --write)");
        }
        (true, None) => {
            println!("SKIP transaction-dedupe ({no_probe})");
            println!("SKIP patch-empty-values ({no_probe})");
        }
        (true, Some(probe)) => {
            transaction_dedupe(&graph, probe, window).await;
            patch_empty_values(&graph, probe, window).await;
        }
    }
}

/// The app's database, as the app finds it.
fn database() -> Result<PathBuf, String> {
    if let Some(dir) = hyperbox_core::env::var_os("HYPERBOX_DATA_DIR") {
        return Ok(PathBuf::from(dir).join("mail.sqlite"));
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or("no XDG_DATA_HOME and no HOME")?;
    Ok(data.join("Hyperbox").join("mail.sqlite"))
}

/// The OAuth issuer of the account's mail grant (contract v13, `oauth_grants`), read without
/// changing the database. `None`: the account has no mail grant (a password account).
fn stored_account(account: AccountId) -> Result<Option<String>, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(database()?, flags)
        .map_err(|_| "cannot read the Hyperbox database")?;
    mail_issuer(&conn, account)
}

fn mail_issuer(conn: &Connection, account: AccountId) -> Result<Option<String>, String> {
    let grant = serde_json::to_value(GrantId::Mail).map_err(|e| e.to_string())?;
    conn.query_row(
        r#"SELECT g.issuer FROM accounts a
           LEFT JOIN oauth_grants g ON g.account = a.id AND g."grant" = ?2
           WHERE a.id = ?1"#,
        rusqlite::params![account.0, grant.as_str()],
        |row| row.get(0),
    )
    .optional()
    .map_err(|_| "cannot read the accounts (a Hyperbox older than schema 16?)".to_owned())?
    .ok_or_else(|| "no account with this number".to_owned())
}

/// Only an account whose mail grant Microsoft gave goes on. A Google account and a password
/// account stop here: a Google token must never go to Microsoft.
fn microsoft_account(issuer: Option<String>) -> Result<(), String> {
    let issuer = issuer.ok_or("not an OAuth account")?;
    match serde_json::from_value(serde_json::Value::String(issuer)) {
        Ok(Issuer::Microsoft) => Ok(()),
        Ok(Issuer::Google) => Err("a Google account: its token must not go to Microsoft".into()),
        Ok(Issuer::Fastmail) => {
            Err("a Fastmail account: its token must not go to Microsoft".into())
        }
        Err(_) => Err("an issuer this probe does not know".into()),
    }
}

async fn connect(account: AccountId) -> Result<Graph, String> {
    let secrets: Arc<dyn Secrets> =
        Arc::new(SecretService::connect().await.map_err(|e| e.to_string())?);
    let kind = SecretKind::from(GrantId::Mail);
    let refresh = secrets
        .load(account, kind)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("no refresh token for this account in the keyring")?;
    let client = OAuthClient::from_config_for(&MICROSOFT).map_err(|e| e.to_string())?;
    let oauth = OAuth::new(client, MICROSOFT.endpoints()).map_err(|e| e.to_string())?;
    let tokens = Arc::new(Tokens::new(oauth, refresh).saving(secrets, account, kind));
    let source = tokens
        .token_source(&MICROSOFT_GRAPH)
        .map_err(|e| e.to_string())?;
    Graph::new(source, &hyperbox_graph::MailboxLimit::new()).map_err(|e| e.to_string())
}

/// Every event of one run over `window`, or the error.
async fn events(graph: &Graph, calendar: &str, window: Span) -> hyperbox_graph::Result<Vec<Event>> {
    let known = HashMap::new();
    let mut run = graph.changes(calendar, window, None, &known)?;
    let mut events = Vec::new();
    while let Some(page) = run.next().await? {
        events.extend(page.events);
    }
    Ok(events)
}

async fn per_calendar_delta(graph: &Graph, calendars: &[Calendar], window: Span) {
    let mut failed = Vec::new();
    for calendar in calendars {
        if let Err(err) = events(graph, &calendar.id, window).await {
            failed.push(err.to_string());
        }
    }
    match failed.first() {
        None => println!("PASS per-calendar-delta ({} calendars)", calendars.len()),
        Some(first) => println!(
            "FAIL per-calendar-delta ({} of {} calendars; first: {first})",
            failed.len(),
            calendars.len()
        ),
    }
}

async fn shared_calendar_path(graph: &Graph, calendars: &[Calendar], window: Span) {
    let me = calendars
        .iter()
        .find(|c| c.is_default)
        .and_then(|c| c.owner.as_ref())
        .map(|o| o.address.to_lowercase());
    let shared = calendars.iter().filter(|c| {
        c.owner
            .as_ref()
            .is_some_and(|o| Some(o.address.to_lowercase()) != me)
    });
    for calendar in shared {
        let Ok(found) = events(graph, &calendar.id, window).await else {
            continue;
        };
        let Some(event) = found.first() else {
            continue;
        };
        match graph.event(&calendar.id, &event.id).await {
            Ok(Some(_)) => println!("PASS shared-calendar-path"),
            Ok(None) => println!("FAIL shared-calendar-path (not found under its calendar)"),
            Err(err) => println!("FAIL shared-calendar-path ({err})"),
        }
        return;
    }
    println!("SKIP shared-calendar-path (no shared calendar with an event in the next 30 days)");
}

async fn deleted_master_check(graph: &Graph, probe: &Calendar, window: Span) {
    let found = match events(graph, &probe.id, window).await {
        Ok(found) => found,
        Err(err) => {
            println!("FAIL deleted-master ({err})");
            return;
        }
    };
    let master = found
        .iter()
        .filter(|e| e.subject.as_deref() == Some(DELETE_ME))
        .find_map(|e| e.series_master_id.clone());
    let Some(master) = master else {
        println!(
            "SKIP deleted-master (no recurring event titled \"{DELETE_ME}\" in the next 30 days)"
        );
        return;
    };
    eprintln!(
        "Delete the whole series \"{DELETE_ME}\" in Outlook now (on the web or in the app), \
         then press Enter here."
    );
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    println!(
        "{}",
        deleted_master_verdict(graph.event(&probe.id, &master).await)
    );
}

/// PASS only when Graph answers 404 for the deleted master.
fn deleted_master_verdict(read: hyperbox_graph::Result<Option<Event>>) -> String {
    match read {
        Ok(None) => "PASS deleted-master (Graph answers 404)".into(),
        Ok(Some(_)) => "FAIL deleted-master (the master is still readable)".into(),
        Err(err) => format!("FAIL deleted-master ({err})"),
    }
}

async fn transaction_dedupe(graph: &Graph, probe: &Calendar, window: Span) {
    let start = Timestamp::now() + SignedDuration::from_hours(24 * 7);
    let draft = Draft {
        subject: Some(format!("{PROBE_TITLE} (transaction)")),
        start: Some(DateTimeTimeZone::utc_at(start)),
        end: Some(DateTimeTimeZone::utc_at(
            start + SignedDuration::from_mins(15),
        )),
        ..Draft::default()
    };
    let transaction = format!("hyperbox-probe-{}", Timestamp::now().as_millisecond());
    let first = graph.create(probe, &draft, &transaction).await;
    let second = graph.create(probe, &draft, &transaction).await;
    let verdict = match (&first, &second) {
        (Ok(a), Ok(b)) if a.id == b.id => {
            "PASS transaction-dedupe (the second create gave the same event)".to_owned()
        }
        (Ok(_), Ok(_)) => "FAIL transaction-dedupe (two events)".to_owned(),
        (Ok(_), Err(err)) => {
            format!("FAIL transaction-dedupe (the second create was refused: {err})")
        }
        (Err(err), _) => format!("FAIL transaction-dedupe (the first create failed: {err})"),
    };
    println!("{verdict}");
    // A create whose answer was lost made an event too: the delta finds it by its transaction.
    let found = events(graph, &probe.id, window).await.unwrap_or_default();
    let mut left = 0;
    for id in made_by_probe(&[first, second], &found, &transaction) {
        let deleted = match graph.event(&probe.id, &id).await {
            Ok(None) => true,
            Ok(Some(current)) => matches!(
                graph
                    .delete(&probe.id, &id, current.etag.as_deref().unwrap_or_default())
                    .await,
                Ok(Write::Applied(()))
            ),
            Err(_) => false,
        };
        if !deleted {
            left += 1;
        }
    }
    if left > 0 {
        println!(
            "NOTE transaction-dedupe: {left} probe event(s) left in \"{PROBE_CALENDAR}\"; \
             delete them by hand"
        );
    }
}

/// The ids of the events the probe made: from its creates' answers, and from the delta by its
/// transaction id (a backup for an answer that was lost). Each id once.
fn made_by_probe(
    created: &[hyperbox_graph::Result<Event>],
    found: &[Event],
    transaction: &str,
) -> BTreeSet<String> {
    let answered = created.iter().flatten().map(|e| e.id.clone());
    let matched = found
        .iter()
        .filter(|e| e.transaction_id.as_deref() == Some(transaction))
        .map(|e| e.id.clone());
    answered.chain(matched).collect()
}

/// Why the patch check must not run on this event: it would invite attendees, change an
/// all-day event, or write to an event another person organizes.
fn unsafe_to_patch(event: &Event) -> Option<&'static str> {
    if !event.attendees.is_empty() {
        Some("the event has attendees")
    } else if event.is_all_day {
        Some("the event is all-day")
    } else if !event.is_organizer || event.kind != EventType::SingleInstance {
        Some("the event is not a single event this account organizes")
    } else {
        None
    }
}

async fn patch_empty_values(graph: &Graph, probe: &Calendar, window: Span) {
    let found = match events(graph, &probe.id, window).await {
        Ok(found) => found,
        Err(err) => {
            println!("FAIL patch-empty-values ({err})");
            return;
        }
    };
    let Some(listed) = found
        .iter()
        .find(|e| e.subject.as_deref() == Some(PROBE_TITLE))
    else {
        println!("SKIP patch-empty-values (no event titled \"{PROBE_TITLE}\" in the next 30 days)");
        return;
    };
    let event = match graph.event(&probe.id, &listed.id).await {
        Ok(Some(event)) => event,
        Ok(None) => {
            println!("SKIP patch-empty-values (the event is gone)");
            return;
        }
        Err(err) => {
            println!("FAIL patch-empty-values ({err})");
            return;
        }
    };
    if let Some(why) = unsafe_to_patch(&event) {
        println!("SKIP patch-empty-values ({why})");
        return;
    }
    let kept = Draft {
        subject: event.subject.clone(),
        start: event.start.clone(),
        end: event.end.clone(),
        ..Draft::default()
    };
    // As if the stored copy had these values; the next draft has none of them.
    let previous = Draft {
        location: Some(Location {
            display_name: "probe".into(),
        }),
        body: Some(ItemBody {
            content_type: "text".into(),
            content: "probe".into(),
        }),
        attendees: vec![Attendee {
            email_address: EmailAddress {
                name: "probe".into(),
                address: "probe@example.com".into(),
            },
            kind: None,
            status: None,
        }],
        is_all_day: true,
        ..kept.clone()
    };
    let etag = event.etag.clone().unwrap_or_default();
    match graph
        .update(probe, &event.id, &etag, &previous, &kept)
        .await
    {
        Ok(Write::Applied(updated)) => {
            let cleared = updated.location.is_none_or(|l| l.display_name.is_empty())
                && updated.body.is_none_or(|b| body_is_empty(&b.content))
                && updated.attendees.is_empty()
                && !updated.is_all_day;
            if cleared {
                println!("PASS patch-empty-values");
            } else {
                println!("FAIL patch-empty-values (Graph took the request but kept a value)");
            }
        }
        Ok(Write::Conflict(_)) => println!("FAIL patch-empty-values (conflict; run again)"),
        Err(err) => println!("FAIL patch-empty-values ({err})"),
    }
}

/// A cleared body comes back as an empty text or an HTML page with no text in it.
fn body_is_empty(content: &str) -> bool {
    let mut in_tag = false;
    content.chars().all(|c| {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if in_tag || c.is_whitespace() => {}
            _ => return false,
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(json: serde_json::Value) -> Event {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn only_a_microsoft_account_goes_on() {
        let conn = Connection::open_in_memory().unwrap();
        // The tables of schema 16 that the probe reads (`hyperbox-store` m16).
        conn.execute_batch(
            r#"CREATE TABLE accounts (id INTEGER PRIMARY KEY);
               CREATE TABLE oauth_grants (account INTEGER, "grant" TEXT, issuer TEXT,
                   scopes TEXT, PRIMARY KEY (account, "grant"));
               INSERT INTO accounts VALUES (1), (2), (3), (4);
               INSERT INTO oauth_grants VALUES (1, 'mail', 'microsoft', NULL),
                   (2, 'mail', 'google', NULL), (4, 'calendar_read', 'microsoft', NULL);"#,
        )
        .unwrap();
        let check = |id| mail_issuer(&conn, AccountId(id)).and_then(microsoft_account);
        assert!(check(1).is_ok());
        assert!(check(2).is_err(), "Google");
        assert!(check(3).is_err(), "a password account");
        assert!(check(4).is_err(), "a Microsoft grant, but not for mail");
        assert!(check(5).is_err(), "no such account");
        assert!(microsoft_account(Some("yahoo".into())).is_err());
    }

    #[test]
    fn the_patch_check_runs_only_on_a_plain_event_of_this_account() {
        let plain = serde_json::json!({ "id": "e1", "isOrganizer": true });
        assert_eq!(unsafe_to_patch(&event(plain.clone())), None);
        let mut invited = plain.clone();
        invited["attendees"] =
            serde_json::json!([{ "emailAddress": { "address": "sam@example.com" } }]);
        assert!(unsafe_to_patch(&event(invited)).is_some());
        let mut all_day = plain.clone();
        all_day["isAllDay"] = true.into();
        assert!(unsafe_to_patch(&event(all_day)).is_some());
        let mut theirs = plain.clone();
        theirs["isOrganizer"] = false.into();
        assert!(unsafe_to_patch(&event(theirs)).is_some());
        let mut occurrence = plain;
        occurrence["type"] = "occurrence".into();
        assert!(unsafe_to_patch(&event(occurrence)).is_some());
    }

    #[test]
    fn the_cleanup_takes_the_created_ids_and_the_delta_matches() {
        let created = vec![
            Ok(event(serde_json::json!({ "id": "a" }))),
            Err(hyperbox_core::contract::Error::Offline("cut".into())),
        ];
        // "a" is not in the delta (the delta read failed or came too early); "b" is there only.
        let found = vec![
            event(serde_json::json!({ "id": "b", "transactionId": "t1" })),
            event(serde_json::json!({ "id": "c", "transactionId": "t2" })),
            event(serde_json::json!({ "id": "d" })),
        ];
        let ids = made_by_probe(&created, &found, "t1");
        assert_eq!(ids, BTreeSet::from(["a".to_owned(), "b".to_owned()]));
    }

    #[test]
    fn only_a_404_passes_the_deleted_master_check() {
        assert!(deleted_master_verdict(Ok(None)).starts_with("PASS"));
        let readable = event(serde_json::json!({ "id": "m1", "subject": "secret" }));
        let text = deleted_master_verdict(Ok(Some(readable)));
        assert!(text.starts_with("FAIL") && !text.contains("m1") && !text.contains("secret"));
    }

    #[test]
    fn a_cleared_body_is_empty_text_or_an_html_page_without_text() {
        assert!(super::body_is_empty(""));
        assert!(super::body_is_empty(
            "<html><head></head><body>\r\n</body></html>"
        ));
        assert!(!super::body_is_empty("<html><body>probe</body></html>"));
        assert!(!super::body_is_empty("probe"));
    }
}
