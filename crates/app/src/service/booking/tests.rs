//! Booking in the app against the in-memory booking service: turn on and off, offline edits,
//! the changes feed and its notices, host actions, and which calendar access an account gives.

use std::sync::Arc;

use hyperbox_core::contract::model::{Endpoint, MailBackend, Security, ServiceConfig};

use super::*;

/// The app's demo service starts on its own runtime (it blocks on it), so it starts before
/// the test's runtime: started inside one, tokio refuses.
fn run(test: impl std::future::Future<Output = ()>) {
    let _ = service();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a test runtime")
        .block_on(test);
}

/// 2026-11-10 10:00 UTC (`hyperbox_demo::DEMO_NOW`).
const NOW: i64 = 1_794_304_800_000;

struct NoBrowser;

impl Consent for NoBrowser {
    fn browser(&self, _: AccountId, _: &str) {
        panic!("the demo never opens a browser");
    }
}

fn off() -> (Arc<DemoService>, Bookings) {
    let demo = Arc::new(DemoService::new(NOW));
    let bookings = Bookings::new(
        demo.clone(),
        Some(demo.clone()),
        Local::memory().at(Some(NOW)),
    );
    // A new profile in the demo has no key until "Turn on".
    (demo, bookings)
}

async fn on() -> (Arc<DemoService>, Bookings) {
    let demo = Arc::new(DemoService::signed_up(NOW));
    let bookings = Bookings::new(
        demo.clone(),
        Some(demo.clone()),
        Local::memory().at(Some(NOW)),
    );
    {
        let mut state = bookings.state.lock().await;
        state.client = state.client.with_key(DEMO_KEY);
    }
    bookings.pass(true).await;
    (demo, bookings)
}

fn snapshot(b: &Bookings) -> Snapshot {
    b.watch().borrow().clone()
}

/// Booking is off, as on a new computer: no key in the keyring.
async fn off_with_wire() -> (Arc<DemoService>, Bookings) {
    let (demo, bookings) = off();
    bookings.state.lock().await.client = Client::new(demo.clone());
    (demo, bookings)
}

fn listed(account: i64, name: &str, primary: bool, writable: bool) -> Listed {
    Listed {
        account,
        remote_id: name.into(),
        name: name.into(),
        primary,
        writable,
    }
}

#[test]
fn booking_off_sends_no_request() {
    run(async {
        // The loop's passes at start and on each poll: with no key, nothing goes to the service.
        let (demo, bookings) = off_with_wire().await;
        bookings.pass(true).await;
        bookings.pass(false).await;
        assert!(demo.log().is_empty(), "requests: {:?}", demo.log());
        assert!(!snapshot(&bookings).on);
    });
}

#[test]
fn the_defaults_check_own_calendars_and_book_into_the_first_google_main_calendar() {
    let sources = [
        Source {
            id: 7,
            address: "hossam@example.org".into(),
            google: false,
        },
        Source {
            id: 3,
            address: "hossam@example.com".into(),
            google: true,
        },
    ];
    let calendars = [
        listed(7, "Team", true, true),
        listed(7, "Releases", false, false),
        listed(3, "Birthdays", false, false),
        listed(3, "Personal", true, true),
        listed(3, "Holidays in Germany", false, false),
    ];
    let setup = defaults(&sources, &calendars, "Hossam Saraya", "Europe/Berlin");
    let checked: Vec<(&str, bool, bool)> = setup
        .calendars
        .iter()
        .map(|c| (c.name.as_str(), c.check_busy, c.target))
        .collect();
    // The accounts' order, each one's main calendar first; read-only calendars are off.
    assert_eq!(
        checked,
        [
            ("Team", true, false),
            ("Releases", false, false),
            ("Personal", true, true),
            ("Birthdays", false, false),
            ("Holidays in Germany", false, false),
        ]
    );
    assert_eq!(setup.step, 1);
    assert_eq!(setup.email, "hossam@example.org");
    assert_eq!(setup.schedule.name, "Working hours");
    assert_eq!(setup.schedule.timezone, "Europe/Berlin");
    assert_eq!(setup.schedule.weekly[1], [(540, 1020)]);
    assert!(setup.schedule.weekly[0].is_empty() && setup.schedule.weekly[6].is_empty());
    // Only the accounts with a chosen calendar give their access.
    assert_eq!(setup.accounts(), ["7", "3"]);
    // No Google account: the first account's main calendar.
    let setup = defaults(&sources[..1], &calendars, "Hossam", "UTC");
    assert!(setup.calendars[0].target);
    // No calendar at all: nothing to book into yet.
    assert!(
        defaults(&sources, &[], "Hossam", "UTC")
            .calendars
            .is_empty()
    );
}

#[test]
fn the_link_comes_from_the_name_or_the_address() {
    assert_eq!(
        slug_candidates("Hossam Saraya", "h.saraya@example.com"),
        ["hossam", "hossam-saraya", "hossamsaraya", "h-saraya"]
    );
    // A name with no Latin letters: the address's name.
    assert_eq!(slug_candidates("حسام سرايا", "lea@example.com"), ["lea"]);
    assert_eq!(slugify("  Intro Call!! 2 "), "intro-call-2");
    assert_eq!(slugify("حسام"), "");
}

#[test]
fn setup_starts_with_the_defaults_and_a_free_link() {
    run(async {
        let (_demo, bookings) = off_with_wire().await;
        let setup = bookings.start_setup().await.unwrap();
        assert_eq!(setup.name, "Hossam Saraya");
        assert_eq!(setup.slug, "hossam");
        let first = service().accounts()[0].id.0.to_string();
        let target: Vec<_> = setup.calendars.iter().filter(|c| c.target).collect();
        assert_eq!(target.len(), 1);
        assert_eq!(
            (target[0].connection_id.as_str(), target[0].name.as_str()),
            (first.as_str(), "Personal")
        );
        let off: Vec<&str> = setup
            .calendars
            .iter()
            .filter(|c| !c.check_busy)
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(off, ["Birthdays", "Releases"]);
        // The setup is saved on this computer at once, and a second visit gets the same one.
        let shown = snapshot(&bookings);
        assert!(!shown.on);
        assert_eq!(shown.setup.as_ref(), Some(&setup));
        assert_eq!(bookings.start_setup().await.unwrap(), setup);
    });
}

#[test]
fn a_taken_link_comes_with_free_ones_from_the_name() {
    run(async {
        let (_demo, bookings) = off_with_wire().await;
        let check = bookings.slug_check("meet", "Hossam Saraya").await.unwrap();
        assert!(!check.free);
        assert_eq!(
            check.suggestions,
            ["hossam", "hossam-saraya", "meet-hossam"]
        );
        let refused = bookings.slug_check("my name", "").await.unwrap_err();
        assert_eq!(refused.field, "slug");
    });
}

/// The service's copy after "Turn on": (schedules, event types, calendars).
async fn on_the_service(demo: &Arc<DemoService>) -> (usize, Vec<String>, usize) {
    let client = Client::new(demo.clone()).with_key(DEMO_KEY);
    let types = client.event_types().await.unwrap();
    (
        client.schedules().await.unwrap().len(),
        types.into_iter().map(|t| t.title).collect(),
        client.calendars().await.unwrap().len(),
    )
}

#[test]
fn turn_on_with_the_defaults_makes_the_link_the_access_the_hours_and_one_event_type() {
    run(async {
        let (demo, bookings) = off_with_wire().await;
        bookings.start_setup().await.unwrap();
        let host = bookings.turn_on(&NoBrowser).await.unwrap();
        assert_eq!(
            host.url,
            format!("{}/hossam", hyperbox_booking::demo::DEMO_BASE)
        );
        let shown = snapshot(&bookings);
        assert!(shown.on);
        assert!(shown.setup.is_none() && shown.turning.is_none());
        assert_eq!(shown.event_types.len(), 1);
        assert_eq!(shown.event_types[0].title, "30 min meeting");
        assert_eq!(shown.event_types[0].slug, "30-min-meeting");
        assert_eq!(shown.schedules[0].name, "Working hours");
        assert_eq!(shown.calendars.len(), 6);
        assert_eq!(shown.calendars.iter().filter(|c| c.target).count(), 1);
        assert_eq!(shown.connections.len(), 3);
        assert_eq!(
            on_the_service(&demo).await,
            (1, vec!["30 min meeting".into()], 6)
        );
    });
}

/// "Turn on" is cut at each call it makes, in turn (the network goes, the app stops); the next
/// try, also after a restart, goes on where it stopped: one host, one schedule, one event
/// type, and booking is never "on" before the calendars are on the service.
#[test]
fn a_turn_on_cut_at_any_step_resumes_where_it_stopped() {
    run(async {
        for (cut, step) in [
            ("/api/v1/hosts", 1),
            ("/api/v1/connections", 2),
            ("/api/v1/calendars", 2),
            ("/api/v1/schedules", 3),
            ("/api/v1/event-types", 3),
            ("/api/v1/host", 3),
        ] {
            let (demo, bookings) = off_with_wire().await;
            bookings.start_setup().await.unwrap();
            demo.fail_calls(Some(cut));
            let refused = bookings.turn_on(&NoBrowser).await.unwrap_err();
            assert_eq!(refused.code, "unreachable", "cut at {cut}");
            let shown = snapshot(&bookings);
            assert!(!shown.on, "cut at {cut}: not on");
            assert_eq!(
                shown.turning.as_ref().map(|t| t.step),
                Some(step),
                "cut at {cut}"
            );
            assert!(shown.turning.unwrap().error.contains("No answer"));

            // The app stops and starts again: the copy from the file and the key from the
            // keyring. The loop must not take the half-made host as "on".
            let data = bookings.state.lock().await.local.data.clone();
            let has_key = bookings.state.lock().await.client.has_key();
            let restarted = Bookings::new(
                demo.clone(),
                Some(demo.clone()),
                Local::memory().at(Some(NOW)),
            );
            {
                let mut state = restarted.state.lock().await;
                state.local.data = data;
                state.client = if has_key {
                    Client::new(demo.clone()).with_key(DEMO_KEY)
                } else {
                    Client::new(demo.clone())
                };
            }
            // The network is back before the person opens Settings: the loop runs first.
            demo.fail_calls(None);
            restarted.pass(true).await;
            assert!(!snapshot(&restarted).on, "cut at {cut}: on after a restart");
            // The link a stopped turn on reserved stays free for this host.
            let slug = restarted
                .state
                .lock()
                .await
                .local
                .data
                .setup
                .clone()
                .unwrap()
                .slug;
            assert!(
                restarted.slug_check(&slug, "").await.unwrap().free,
                "cut at {cut}: {slug} taken"
            );

            restarted.turn_on(&NoBrowser).await.unwrap();
            let shown = snapshot(&restarted);
            assert!(shown.on, "cut at {cut}");
            assert!(shown.setup.is_none());
            assert_eq!(
                on_the_service(&demo).await,
                (1, vec!["30 min meeting".into()], 6),
                "cut at {cut}"
            );
            let sign_ups = demo
                .log()
                .iter()
                .filter(|l| *l == "POST /api/v1/hosts")
                .count();
            assert_eq!(sign_ups, if step == 1 { 2 } else { 1 }, "cut at {cut}");
        }
    });
}

#[test]
fn the_setup_keeps_the_choices_but_never_what_turn_on_did() {
    run(async {
        let (demo, bookings) = off_with_wire().await;
        let mut setup = bookings.start_setup().await.unwrap();
        demo.fail_calls(Some("/api/v1/calendars"));
        bookings.turn_on(&NoBrowser).await.unwrap_err();
        let done = snapshot(&bookings).setup.unwrap().done;
        assert!(done.host && done.access.len() == 3 && !done.calendars);

        // The host goes back and turns a whole account off, and names the link again.
        setup.step = 2;
        setup.slug = "Hossam-S".into();
        for c in setup
            .calendars
            .iter_mut()
            .filter(|c| c.connection_id == "3")
        {
            c.check_busy = false;
        }
        setup.done = Default::default();
        setup.schedule.id = "changed".into();
        bookings.save_setup(setup).await.unwrap();
        let saved = snapshot(&bookings).setup.unwrap();
        assert_eq!(saved.done, done, "what turn on did stays");
        assert_ne!(saved.schedule.id, "changed");
        assert_eq!(saved.slug, "hossam-s");
        assert!(
            snapshot(&bookings).turning.is_none(),
            "a change ends the stop"
        );

        demo.fail_calls(None);
        let host = bookings.turn_on(&NoBrowser).await.unwrap();
        // The link follows the setup, and the unchosen account's access left the service.
        assert_eq!(host.slug, "hossam-s");
        assert_eq!(snapshot(&bookings).connections.len(), 2);
        assert!(
            demo.log()
                .contains(&"DELETE /api/v1/connections/3".to_owned())
        );
    });
}

#[test]
fn turning_booking_on_again_brings_back_the_event_types() {
    run(async {
        let (_demo, bookings) = on().await;
        assert_eq!(snapshot(&bookings).event_types.len(), 3);
        bookings.turn_off().await.unwrap();
        let shown = snapshot(&bookings);
        assert!(!shown.on);
        assert_eq!(shown.kept, 3);
        bookings.start_setup().await.unwrap();
        bookings.turn_on(&NoBrowser).await.unwrap();
        let shown = snapshot(&bookings);
        let titles: Vec<&str> = shown.event_types.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(
            titles,
            ["30 min meeting", "Intro call", "Consulting session"]
        );
        let schedule = &shown.schedules[0].id;
        assert!(
            shown
                .event_types
                .iter()
                .all(|t| &t.config.schedule_id == schedule)
        );
        assert_eq!(shown.kept, 0);
    });
}

#[test]
fn a_paused_booking_takes_another_calendar_in_one_step() {
    run(async {
        let (_demo, bookings) = on().await;
        bookings.use_demo("paused").await;
        bookings.reload().await;
        assert!(!snapshot(&bookings).calendars.iter().any(|c| c.target));
        bookings
            .use_target(AccountId(2), "Team", "Team", &NoBrowser)
            .await
            .unwrap();
        bookings.pass(false).await;
        let shown = snapshot(&bookings);
        let target: Vec<_> = shown.calendars.iter().filter(|c| c.target).collect();
        assert_eq!(target.len(), 1);
        assert_eq!(
            (
                target[0].connection_id.as_str(),
                target[0].remote_id.as_str()
            ),
            ("2", "Team")
        );
    });
}

#[test]
fn edits_show_at_once_wait_offline_and_go_out_later() {
    run(async {
        let (demo, bookings) = on().await;
        let mut et = snapshot(&bookings).event_types[1].clone();
        et.title = "Intro chat".into();
        demo.set_reachable(false);
        bookings.edit(Edit::PutEventType { event_type: et }).await;
        let shown = snapshot(&bookings);
        assert_eq!(shown.event_types[1].title, "Intro chat");
        assert_eq!(shown.waiting, ["et2"]);
        bookings.pass(false).await;
        let shown = snapshot(&bookings);
        assert_eq!(shown.reach, Reach::Unreachable);
        assert_eq!(shown.waiting, ["et2"]);

        demo.set_reachable(true);
        bookings.pass(false).await;
        let shown = snapshot(&bookings);
        assert_eq!(shown.reach, Reach::Ok);
        assert!(shown.waiting.is_empty());
        assert!(
            demo.log()
                .contains(&"PUT /api/v1/event-types/et2".to_owned())
        );
    });
}

#[test]
fn a_refused_edit_is_told_and_the_service_copy_comes_back() {
    run(async {
        let (_demo, bookings) = on().await;
        let mut refusals = bookings.refusals();
        let mut et = snapshot(&bookings).event_types[1].clone();
        et.slug = "30-min-meeting".into();
        bookings.edit(Edit::PutEventType { event_type: et }).await;
        bookings.pass(false).await;
        let (target, refusal) = refusals.try_recv().unwrap();
        assert_eq!(target, "et2");
        assert_eq!(refusal.field, "slug");
        assert_eq!(refusal.text, "The link 30-min-meeting is taken");
        assert_eq!(snapshot(&bookings).event_types[1].slug, "intro-call");
    });
}

#[test]
fn a_new_booking_is_a_notice_but_the_old_ones_are_not() {
    run(async {
        let (demo, bookings) = on().await;
        let mut notices = bookings.notices();
        bookings.pass(false).await;
        assert!(
            notices.try_recv().is_err(),
            "the bookings before the start are not news"
        );
        demo.book(
            "30-min-meeting",
            "2026-11-11T09:00:00Z",
            "Dalia Mansour",
            "dalia@example.com",
        )
        .unwrap();
        bookings.pass(false).await;
        let notice = notices.try_recv().unwrap();
        assert_eq!(notice.kind, ChangeKind::Created);
        assert_eq!(notice.booking.unwrap().name, "Dalia Mansour");
        assert!(
            snapshot(&bookings).bookings["upcoming"]
                .iter()
                .any(|b| b.name == "Dalia Mansour")
        );
    });
}

#[test]
fn host_actions_change_the_booking_and_its_view() {
    run(async {
        let (_demo, bookings) = on().await;
        let canceled = bookings
            .act("b2", "cancel", "Sorry, I am ill.")
            .await
            .unwrap();
        assert_eq!(canceled.status, BookingStatus::Canceled);
        assert_eq!(canceled.cancel_reason, "Sorry, I am ill.");
        let shown = snapshot(&bookings);
        assert!(!shown.bookings["upcoming"].iter().any(|b| b.id == "b2"));
        let noted = bookings
            .act("b1", "note", "Send the deck first.")
            .await
            .unwrap();
        assert_eq!(noted.host_note, "Send the deck first.");
        let approved = bookings.act("b3", "approve", "").await.unwrap();
        assert_eq!(approved.status, BookingStatus::Confirmed);
        assert!(bookings.act("b1", "explode", "").await.is_err());
    });
}

#[test]
fn the_bookings_list_reads_the_copy_while_the_service_is_away() {
    run(async {
        let (demo, bookings) = on().await;
        let (page, offline) = bookings
            .bookings(BookingQuery {
                view: View::Canceled,
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(!offline);
        assert_eq!(page.bookings[0].name, "Jonas Weber");
        demo.set_reachable(false);
        let (page, offline) = bookings
            .bookings(BookingQuery {
                view: View::Canceled,
                q: "jonas".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(offline);
        assert_eq!(page.bookings.len(), 1);
        assert_eq!(snapshot(&bookings).reach, Reach::Unreachable);
    });
}

#[test]
fn turn_off_deletes_the_host_and_the_copy() {
    run(async {
        let (demo, bookings) = on().await;
        demo.set_reachable(false);
        assert!(
            bookings.turn_off().await.is_err(),
            "turning off needs the service"
        );
        assert!(snapshot(&bookings).on);
        demo.set_reachable(true);
        bookings.turn_off().await.unwrap();
        let shown = snapshot(&bookings);
        assert!(!shown.on);
        assert!(shown.event_types.is_empty());
        assert!(demo.log().contains(&"DELETE /api/v1/host".to_owned()));
    });
}

fn account(calendar: Option<ServiceConfig<CalendarBackend>>, mail: CredentialRef) -> Account {
    let mut account = service().accounts()[0].clone();
    account.mail = ServiceConfig::new(
        MailBackend::Imap(Endpoint {
            host: "imap.example.com".into(),
            port: 993,
            security: Security::Tls,
            user: "host-login".into(),
        }),
        mail,
    );
    account.calendar = calendar;
    account
}

#[test]
fn which_access_an_account_gives() {
    let google =
        |grant| ServiceConfig::new(CalendarBackend::GoogleApi, CredentialRef::OAuth { grant });
    assert_eq!(
        calendar_kind(&account(
            Some(google(GrantId::CalendarRead)),
            CredentialRef::Password
        )),
        Some(Kind::Google {
            own_read_grant: true
        })
    );
    // The calendar reads with the mail grant: that token never goes to the service.
    assert_eq!(
        calendar_kind(&account(
            Some(google(GrantId::Mail)),
            CredentialRef::Password
        )),
        Some(Kind::Google {
            own_read_grant: false
        })
    );
    let caldav = |credential| {
        ServiceConfig::new(
            CalendarBackend::CalDav {
                home_set: "https://dav.example.com/home/".into(),
            },
            credential,
        )
    };
    assert_eq!(
        calendar_kind(&account(
            Some(caldav(CredentialRef::SameAsMail)),
            CredentialRef::Password
        )),
        Some(Kind::CalDav {
            url: "https://dav.example.com/home/".into(),
            user: "host-login".into(),
            secret: SecretKind::Password,
        })
    );
    assert!(matches!(
        calendar_kind(&account(
            Some(caldav(CredentialRef::CalendarPassword)),
            CredentialRef::Password
        )),
        Some(Kind::CalDav {
            secret: SecretKind::CalendarPassword,
            ..
        })
    ));
    let token = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };
    assert_eq!(
        calendar_kind(&account(Some(caldav(CredentialRef::SameAsMail)), token)),
        None
    );
    assert_eq!(calendar_kind(&account(None, CredentialRef::Password)), None);
}
