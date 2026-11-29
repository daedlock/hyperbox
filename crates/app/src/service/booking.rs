//! Booking in the app (product/journeys/booking.md): the API key in the keyring, the local copy
//! of the host's data, the queue of edits, and the changes feed that the app reads every 60 s
//! while it runs. The screens read [`Snapshot`]s; every call to the service runs on the mail
//! runtime, never on the GUI thread (docs/adr/0008).
//!
//! - Real mode: the service at `HYPERBOX_BOOKING_URL` (else `wire::DEFAULT_URL`); the copy is
//!   `booking.json` in the data folder.
//! - Offline mode (`HYPERBOX_OFFLINE=1`): the copy shows, and every call waits for the network.
//! - Demo mode: the in-memory [`DemoService`]; `HYPERBOX_DEMO_BOOKING=off` starts with booking off.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;

use hyperbox_auth::{BOOKING_ACCOUNT, SecretKind, grants};
use hyperbox_booking::local::{self, Drained, Fetched, Seen};
use hyperbox_booking::model::*;
use hyperbox_booking::wire::{HttpWire, Reply, Request, Wire, base_url};
use hyperbox_booking::{Client, DemoService, Edit, Failure, Local, demo::DEMO_KEY};
use hyperbox_core::contract::model::{
    Account, AccountId, CalendarBackend, CredentialRef, GrantId, MailBackend,
};
use hyperbox_core::contract::{BoxFuture, Error};
use serde::Serialize;
use tokio::sync::{Mutex, Notify, broadcast, oneshot, watch};

use super::{MODE, Mode, Service, service};

/// How often the app reads the changes feed and sends waiting edits.
pub(crate) const POLL: Duration = Duration::from_secs(60);
/// Every this many reads of the feed, the whole copy is read again.
const REFRESH_EVERY: u32 = 10;

/// Where booking stands, for the screens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Reach {
    #[default]
    Ok,
    /// The service cannot be reached (or the computer is offline): the copy shows, edits wait.
    Unreachable,
    /// The service is busy: Hyperbox tries again.
    Busy,
    /// The key no longer works: "Sign in again" (recovery by email).
    Auth,
}

/// What the screens show: the local copy and the state of the connection to the service.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    /// The copy was read (from the file, or the demo): until then the panel shows nothing.
    pub loaded: bool,
    pub on: bool,
    pub reach: Reach,
    pub host: Option<Host>,
    pub connections: Vec<Connection>,
    pub calendars: Vec<CalendarChoice>,
    pub schedules: Vec<Schedule>,
    pub event_types: Vec<EventType>,
    pub bookings: BTreeMap<String, Vec<Booking>>,
    /// The ids of the items whose edits wait for the service ("host", "calendars", ids).
    pub waiting: Vec<String>,
    pub synced_at: Option<String>,
    /// The setup on this computer while booking is not on: the choices and what "Turn on" did.
    pub setup: Option<local::Setup>,
    /// "Turn on" runs or stopped: its step and why it stopped.
    pub turning: Option<Turning>,
    /// Event types of the last time booking was on, which "Turn on" brings back.
    pub kept: usize,
    /// The demo only: the computer is offline (the screens' offline states).
    pub offline: bool,
    /// The last calendar that took new bookings (booking is paused when none does now).
    pub last_target: Option<CalendarChoice>,
    /// The demo can switch states (tests and captures).
    pub demo: bool,
}

/// Where "Turn on" is: 1 reserve the link, 2 copy the calendar access, 3 make the event type.
/// `error`: it stopped at `step`, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Turning {
    pub step: u8,
    pub error: String,
}

/// A booking change for the Notifier ("Lina Haddad booked 30 min call · Thu 14:00").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    pub kind: ChangeKind,
    pub booking: Option<Booking>,
}

/// What a person sees when a call fails: the text, and the field and code it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub text: String,
    pub field: String,
    pub code: String,
}

impl From<Failure> for Refusal {
    fn from(f: Failure) -> Self {
        Self {
            text: f.text().to_owned(),
            field: f.field.unwrap_or_default(),
            code: f.code.unwrap_or_default(),
        }
    }
}

impl Refusal {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            field: String::new(),
            code: String::new(),
        }
    }
}

pub(crate) type Answer<T> = std::result::Result<T, Refusal>;

/// A step of a Google consent that runs in the browser for the events grant.
pub(crate) trait Consent: Send + Sync {
    /// Opens the browser at `url`.
    fn browser(&self, account: AccountId, url: &str);
}

pub(crate) struct Bookings {
    state: Mutex<State>,
    snapshot: watch::Sender<Snapshot>,
    notices: broadcast::Sender<Notice>,
    /// Queued edits the service refused for good: the item's id and why.
    refusals: broadcast::Sender<(String, Refusal)>,
    kick: Notify,
    /// The accounts' calendar access: the keyring and the Google consent.
    access: Arc<dyn Access>,
    /// The demo's service, to switch its state.
    demo: StdMutex<Option<Arc<DemoService>>>,
    /// Desktop notifications for bookings (Settings › Booking).
    pub notify: std::sync::atomic::AtomicBool,
    /// Bookings the host moved here: their "rescheduled" change is not news.
    moved_here: StdMutex<std::collections::HashSet<String>>,
}

struct State {
    local: Local,
    client: Client,
    reach: Reach,
    loaded: bool,
    /// Grows when the copy starts again (turn on, turn off, a new key, the demo's switch): an
    /// answer to a call made before is dropped.
    epoch: u64,
    turning: Option<Turning>,
    /// The demo's "offline" switch.
    offline: bool,
}

static BOOKINGS: OnceLock<Bookings> = OnceLock::new();

/// The app's booking state, read from its file on first use; the loop starts with it.
pub(crate) fn bookings() -> &'static Bookings {
    BOOKINGS.get_or_init(|| {
        let s = service();
        let (wire, demo, local): (Arc<dyn Wire>, _, _) = match MODE.get() {
            Some(Mode::Real { data, offline }) if !s.is_demo() || *offline => {
                let local = Local::open(&data.join("booking.json"));
                let wire: Arc<dyn Wire> = if *offline {
                    Arc::new(Offline)
                } else {
                    match HttpWire::new(&base_url()) {
                        Ok(wire) => Arc::new(wire),
                        Err(_) => Arc::new(Offline),
                    }
                };
                (wire, None, local)
            }
            _ => {
                let now = demo_now(s);
                let on = hyperbox_core::env::var("HYPERBOX_DEMO_BOOKING").as_deref() != Some("off");
                let demo = Arc::new(demo_service(now.unwrap_or(0), on));
                (
                    demo.clone() as Arc<dyn Wire>,
                    Some(demo),
                    Local::memory().at(now),
                )
            }
        };
        let made = Bookings::new(wire, demo, local);
        s.spawn(async { bookings().run().await });
        made
    })
}

/// The demo's "now" for booking: Thursday 2026-11-12 at 14:20 in Berlin, the day the demo
/// calendar opens on (the artboards' week), so today's 11:30 booking is past.
fn demo_now(s: &Service) -> Option<i64> {
    s.now.map(|_| 1_794_489_600_000)
}

fn demo_service(now_ms: i64, on: bool) -> DemoService {
    if on {
        DemoService::signed_up(now_ms)
    } else {
        DemoService::new(now_ms)
    }
}

/// Every call waits for the network (`HYPERBOX_OFFLINE=1`).
struct Offline;

impl Wire for Offline {
    fn send(&self, _: Request) -> BoxFuture<'_, hyperbox_booking::Result<Reply>> {
        Box::pin(std::future::ready(Err(Failure::unreachable())))
    }
}

impl Bookings {
    fn new(wire: Arc<dyn Wire>, demo: Option<Arc<DemoService>>, local: Local) -> Self {
        let mut client = Client::new(wire);
        if demo.is_some() && on_in_demo() {
            client = client.with_key(DEMO_KEY);
        }
        Self {
            state: Mutex::new(State {
                local,
                client,
                reach: Reach::Ok,
                loaded: false,
                epoch: 0,
                turning: None,
                offline: false,
            }),
            snapshot: watch::Sender::new(Snapshot::default()),
            notices: broadcast::channel(16).0,
            refusals: broadcast::channel(16).0,
            kick: Notify::new(),
            access: Arc::new(Keyring::default()),
            demo: StdMutex::new(demo),
            notify: std::sync::atomic::AtomicBool::new(true),
            moved_here: StdMutex::new(Default::default()),
        }
    }

    pub fn watch(&self) -> watch::Receiver<Snapshot> {
        self.snapshot.subscribe()
    }

    pub fn notices(&self) -> broadcast::Receiver<Notice> {
        self.notices.subscribe()
    }

    pub fn refusals(&self) -> broadcast::Receiver<(String, Refusal)> {
        self.refusals.subscribe()
    }

    /// Sends waiting edits and reads the feed now (an edit, the network came back).
    pub fn kick(&self) {
        self.kick.notify_one();
    }

    fn publish(&self, state: &State) {
        let data = &state.local.data;
        let demo = self.demo.lock().map(|d| d.is_some()).unwrap_or(false);
        self.snapshot.send_replace(Snapshot {
            loaded: state.loaded,
            on: state.local.is_on(),
            reach: state.reach,
            host: data.host.clone(),
            connections: data.connections.clone(),
            calendars: data.calendars.clone(),
            schedules: data.schedules.clone(),
            event_types: data.event_types.clone(),
            bookings: data.bookings.clone(),
            waiting: data.queue.iter().map(|e| e.target().to_owned()).collect(),
            synced_at: data.synced_at.clone(),
            setup: data.setup.clone(),
            turning: state.turning.clone(),
            kept: data.kept.len(),
            offline: state.offline,
            last_target: data.last_target.clone(),
            demo,
        });
    }

    fn save(state: &State) {
        if let Err(e) = state.local.save() {
            eprintln!("hyperbox: the booking copy was not saved: {e}");
        }
    }

    /// A failed read goes to stderr once per outage (docs/adr/0010 "Errors are visible"), in
    /// the real profile only: the demo and the tools have no desktop side effects.
    fn report(state: &State, failure: &Failure) {
        if state.reach == Reach::Ok && service().desktop_enabled() {
            eprintln!(
                "hyperbox: booking could not read the service: {}",
                failure.text()
            );
        }
    }

    /// Records how the last call went: the screens show "cannot reach the service" or
    /// "sign in again" from it.
    fn reached(state: &mut State, result: Result<(), &Failure>) {
        state.reach = match result {
            Ok(()) => Reach::Ok,
            Err(f) => match &f.error {
                Error::Auth(_) => Reach::Auth,
                Error::Server { .. } => Reach::Busy,
                Error::Offline(_) => Reach::Unreachable,
                _ => state.reach,
            },
        };
    }

    async fn client(&self) -> Client {
        self.state.lock().await.client.clone()
    }

    /// The client and the epoch its answers belong to.
    async fn begin(&self) -> (Client, u64) {
        let state = self.state.lock().await;
        (state.client.clone(), state.epoch)
    }

    /// The loop: at start (the key from the keyring, a refresh), then every 60 s and at each
    /// kick: the queue, the changes feed, and every 10th time a refresh.
    async fn run(&self) {
        self.load_key().await;
        {
            let mut state = self.state.lock().await;
            state.loaded = true;
            self.publish(&state);
        }
        let mut ticks = 0u32;
        loop {
            let on = self.state.lock().await.local.is_on();
            // A key with no copy (a new profile, a deleted file): read the copy first.
            self.pass(!on || ticks.is_multiple_of(REFRESH_EVERY)).await;
            ticks = ticks.wrapping_add(1);
            tokio::select! {
                _ = tokio::time::sleep(POLL) => {}
                _ = self.kick.notified() => {}
            }
        }
    }

    async fn load_key(&self) {
        let s = service();
        let Some(secrets) = s.secrets.clone() else {
            return;
        };
        if !s.desktop_enabled() {
            return;
        }
        match secrets.load(BOOKING_ACCOUNT, SecretKind::BookingKey).await {
            Ok(Some(key)) => {
                let mut state = self.state.lock().await;
                state.client = state.client.with_key(&key);
            }
            Ok(None) => {
                let mut state = self.state.lock().await;
                // The copy says booking is on, but the key is gone: sign in again.
                if state.local.is_on() {
                    state.reach = Reach::Auth;
                }
            }
            Err(e) => eprintln!("hyperbox: the booking key was not read: {e}"),
        }
    }

    /// One pass of the loop; `refresh`: read the whole copy again.
    pub(crate) async fn pass(&self, refresh: bool) {
        let (client, epoch) = self.begin().await;
        // A setup that has not finished owns the key: the copy must not say "on" before the
        // calendars, the hours and the event type are on the service.
        if !client.has_key() || self.state.lock().await.local.data.setup.is_some() {
            return;
        }
        let drained = self.drain(&client, epoch).await;
        if let Some(waiting) = &drained.waiting {
            let mut state = self.state.lock().await;
            if state.epoch == epoch {
                Self::reached(&mut state, Err(waiting));
                self.publish(&state);
            }
            return;
        }
        let since = self.state.lock().await.local.data.seq;
        let read = local::read_changes(&client, since).await;
        let seen = {
            let mut state = self.state.lock().await;
            if state.epoch != epoch {
                return;
            }
            match read {
                Ok(read) => {
                    Self::reached(&mut state, Ok(()));
                    let seen = state.local.adopt_changes(read);
                    Self::save(&state);
                    self.publish(&state);
                    seen
                }
                Err(failure) => {
                    Self::report(&state, &failure);
                    Self::reached(&mut state, Err(&failure));
                    self.publish(&state);
                    return;
                }
            }
        };
        if refresh || !drained.refused.is_empty() || !seen.is_empty() {
            self.refresh(&client, epoch).await;
        }
        self.tell(seen);
    }

    async fn drain(&self, client: &Client, epoch: u64) -> Drained {
        let mut drained = Drained::default();
        loop {
            let Some(edit) = self.state.lock().await.local.next_edit() else {
                break;
            };
            let answer = local::send(client, &edit).await;
            let mut state = self.state.lock().await;
            if state.epoch != epoch {
                break;
            }
            let go_on = state.local.finish(&edit, answer, &mut drained);
            Self::save(&state);
            self.publish(&state);
            if !go_on {
                break;
            }
        }
        for (edit, failure) in &drained.refused {
            eprintln!(
                "hyperbox: the booking service refused a change of {}: {}",
                edit.target(),
                failure.text()
            );
            let _ = self
                .refusals
                .send((edit.target().to_owned(), failure.clone().into()));
        }
        drained
    }

    async fn refresh(&self, client: &Client, epoch: u64) {
        let fetched: hyperbox_booking::Result<Fetched> = local::fetch(client).await;
        let mut state = self.state.lock().await;
        if state.epoch != epoch {
            return;
        }
        match fetched {
            Ok(fetched) => {
                state.local.adopt(fetched);
                Self::reached(&mut state, Ok(()));
                Self::save(&state);
            }
            Err(failure) => {
                Self::report(&state, &failure);
                Self::reached(&mut state, Err(&failure))
            }
        }
        self.publish(&state);
    }

    /// The bookings that changed: a calendar sync of the account that holds the booking
    /// calendar (the event shows at once) and a notice for each.
    fn tell(&self, seen: Vec<Seen>) {
        if seen.is_empty() {
            return;
        }
        if let Some(account) = self.target_account() {
            service().engine.sync_calendar(account);
        }
        for (change, booking) in seen {
            if change.kind == ChangeKind::Rescheduled
                && self
                    .moved_here
                    .lock()
                    .is_ok_and(|mut moved| moved.remove(&change.booking_id))
            {
                continue;
            }
            let _ = self.notices.send(Notice {
                kind: change.kind,
                booking,
            });
        }
    }

    /// The account of the calendar bookings are added to.
    fn target_account(&self) -> Option<AccountId> {
        let snapshot = self.snapshot.borrow();
        snapshot
            .calendars
            .iter()
            .find(|c| c.target)
            .and_then(|c| c.connection_id.parse().ok())
            .map(AccountId)
    }

    // The screens' calls.

    /// Reads everything again from the service (the screens' "Retry").
    pub async fn reload(&self) {
        let (client, epoch) = self.begin().await;
        if client.has_key() {
            self.drain(&client, epoch).await;
            self.refresh(&client, epoch).await;
        }
    }

    /// Whether `slug` is free. A taken link comes with up to three free ones: the host's name's
    /// links (`name`), the link with the first name, then the service's own suggestions.
    pub async fn slug_check(&self, slug: &str, name: &str) -> Answer<SlugCheck> {
        let slug = slug.trim().to_lowercase();
        if slug.is_empty() {
            return Err(Refusal::text("Enter a link name."));
        }
        if !slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(Refusal {
                text: "Use letters, numbers and dashes.".into(),
                field: "slug".into(),
                code: "invalid".into(),
            });
        }
        let client = self.client().await;
        let mut check = client.slug_check(&slug).await?;
        // The service cannot tell whose a taken link is: the one this host holds (reserved by a
        // turn on that stopped) is free for it.
        if !check.free && client.has_key() && client.host().await.is_ok_and(|h| h.slug == slug) {
            return Ok(SlugCheck {
                free: true,
                suggestions: Vec::new(),
            });
        }
        if check.free || name.trim().is_empty() {
            return Ok(check);
        }
        let mut free: Vec<String> = Vec::new();
        let mut candidates = slug_candidates(name, "");
        if let Some(first) = candidates.first().cloned() {
            candidates.truncate(2);
            candidates.push(format!("{slug}-{first}"));
        }
        for candidate in candidates.into_iter().filter(|c| *c != slug) {
            if free.len() == 3 || free.contains(&candidate) {
                continue;
            }
            if client.slug_check(&candidate).await.is_ok_and(|c| c.free) {
                free.push(candidate);
            }
        }
        for suggestion in check.suggestions.drain(..) {
            if free.len() < 3 && !free.contains(&suggestion) {
                free.push(suggestion);
            }
        }
        check.suggestions = free;
        Ok(check)
    }

    /// Applies an edit to the copy at once and queues it; the loop sends it.
    pub async fn edit(&self, edit: Edit) {
        let mut state = self.state.lock().await;
        state.local.edit(edit);
        Self::save(&state);
        self.publish(&state);
        drop(state);
        self.kick();
    }

    /// "Set up booking": the setup saved on this computer, or a new one with the defaults
    /// (booking.md J1, owner 2026-11-28): the name and link from the first account, every own
    /// writable calendar checked, bookings into the first Google account's main calendar, and
    /// weekdays 9 to 5 in the computer's zone. The link is the first free one of the name's.
    pub async fn start_setup(&self) -> Answer<local::Setup> {
        if let Some(setup) = self.state.lock().await.local.data.setup.clone() {
            return Ok(setup);
        }
        let s = service();
        let sources: Vec<Source> = s
            .accounts()
            .into_iter()
            .filter_map(|account| {
                let google = matches!(source_kind(s, &account)?, Kind::Google { .. });
                Some(Source {
                    id: account.id.0,
                    address: account.address,
                    google,
                })
            })
            .collect();
        let calendars: Vec<Listed> = s
            .calendar_read(|store| store.calendars())
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|c| Listed {
                account: c.account.0,
                remote_id: c.remote_id,
                name: c.name,
                primary: c.primary,
                writable: c.writable,
            })
            .collect();
        let address = sources
            .first()
            .map(|a| a.address.clone())
            .unwrap_or_default();
        let name = host_name(&address);
        let mut setup = defaults(&sources, &calendars, &name, &system_zone());
        setup.slug = self.first_free(&slug_candidates(&name, &address)).await;
        let mut state = self.state.lock().await;
        let setup = state.local.data.setup.get_or_insert(setup).clone();
        Self::save(&state);
        self.publish(&state);
        Ok(setup)
    }

    /// The first link of `candidates` the service has free; the first one when it cannot say.
    async fn first_free(&self, candidates: &[String]) -> String {
        let client = self.client().await;
        for slug in candidates {
            match client.slug_check(slug).await {
                Ok(check) if check.free => return slug.clone(),
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        candidates.first().cloned().unwrap_or_default()
    }

    /// Keeps the host's choices on this computer as they make them. What "Turn on" already did
    /// and the ids it uses stay.
    pub async fn save_setup(&self, mut setup: local::Setup) -> Answer<()> {
        let mut state = self.state.lock().await;
        let Some(old) = state.local.data.setup.as_ref() else {
            return Err(Refusal::text("Booking is already on."));
        };
        setup.done = old.done.clone();
        setup.schedule.id = old.schedule.id.clone();
        setup.event_type_id = old.event_type_id.clone();
        setup.slug = setup.slug.trim().to_lowercase();
        state.local.data.setup = Some(setup);
        // A change after a stop: the setup is the host's again.
        if state.turning.as_ref().is_some_and(|t| !t.error.is_empty()) {
            state.turning = None;
        }
        Self::save(&state);
        self.publish(&state);
        Ok(())
    }

    /// "Turn on booking" (J1), the only moment calendar access leaves this computer: the link,
    /// then the access of each account with a chosen calendar (a Google account without the
    /// events grant asks for it in the browser) and the calendars, then the hours and the event
    /// types. Each step is kept as it finishes; another try starts after the last one that did.
    pub async fn turn_on(&self, consent: &dyn Consent) -> Answer<Host> {
        let setup = self
            .state
            .lock()
            .await
            .local
            .data
            .setup
            .clone()
            .ok_or_else(|| Refusal::text("Set up booking first."))?;
        match self.finish(setup, consent).await {
            Ok(host) => Ok(host),
            Err((step, refusal)) => {
                let mut state = self.state.lock().await;
                state.turning = (refusal.code != "cancelled").then(|| Turning {
                    step,
                    error: refusal.text.clone(),
                });
                self.publish(&state);
                Err(refusal)
            }
        }
    }

    async fn finish(
        &self,
        mut setup: local::Setup,
        consent: &dyn Consent,
    ) -> Result<Host, (u8, Refusal)> {
        self.turn(1).await;
        let client = self.reserve(&mut setup).await.map_err(|r| (1, r))?;

        self.turn(2).await;
        let needed = setup.accounts();
        for id in &needed {
            if setup.done.access.contains(id) {
                continue;
            }
            let account = AccountId(id.parse().unwrap_or(-1));
            self.connect(&client, account, consent)
                .await
                .map_err(|r| (2, r))?;
            setup.done.access.push(id.clone());
            self.keep_progress(&setup).await;
        }
        // An account the host no longer chose: its access leaves the service again.
        for id in setup.done.access.clone() {
            if needed.contains(&id) {
                continue;
            }
            match client.delete_connection(&id).await {
                Ok(()) => {}
                Err(f) if matches!(f.error, Error::NotFound(_)) => {}
                Err(f) => return Err((2, step_refusal(f))),
            }
            setup.done.access.retain(|a| *a != id);
            self.keep_progress(&setup).await;
        }
        client
            .put_calendars(&setup.chosen())
            .await
            .map_err(|f| (2, step_refusal(f)))?;
        setup.done.calendars = true;
        self.keep_progress(&setup).await;

        self.turn(3).await;
        client
            .put_schedule(&setup.schedule)
            .await
            .map_err(|f| (3, step_refusal(f)))?;
        setup.done.schedule = true;
        self.keep_progress(&setup).await;
        let kept = self.state.lock().await.local.data.kept.clone();
        for event_type in first_event_types(&setup, kept) {
            client
                .put_event_type(&event_type)
                .await
                .map_err(|f| (3, step_refusal(f)))?;
        }
        setup.done.event_types = true;
        self.keep_progress(&setup).await;

        let fetched = local::fetch(&client)
            .await
            .map_err(|f| (3, step_refusal(f)))?;
        let host = fetched.host.clone();
        let mut state = self.state.lock().await;
        state.local.data.setup = None;
        state.local.data.kept.clear();
        state.local.adopt(fetched);
        // The bookings made before this run are not news.
        state.local.data.seen_changes = false;
        state.reach = Reach::Ok;
        state.turning = None;
        Self::save(&state);
        self.publish(&state);
        drop(state);
        self.kick();
        Ok(host)
    }

    /// Step 1 of "Turn on": the host this computer made before (its key still works; the link
    /// and the name follow the setup), else a new host and its key in the keyring.
    async fn reserve(&self, setup: &mut local::Setup) -> Answer<Client> {
        let client = self.client().await;
        if client.has_key() {
            match client.host().await {
                Ok(host) => {
                    let differs = |old: &str, new: &str| (old != new).then(|| new.to_owned());
                    let patch = HostPatch {
                        slug: differs(&host.slug, &setup.slug),
                        name: differs(&host.name, setup.name.trim()),
                        timezone: differs(&host.timezone, &setup.schedule.timezone),
                        ..Default::default()
                    };
                    if patch != HostPatch::default() {
                        client.update_host(&patch).await.map_err(step_refusal)?;
                    }
                    setup.done.host = true;
                    self.keep_progress(setup).await;
                    return Ok(client);
                }
                // The service no longer knows the key: this computer makes a new host.
                Err(f) if matches!(f.error, Error::Auth(_)) => {}
                Err(f) => return Err(step_refusal(f)),
            }
        }
        let fresh = Client::new(self.wire_of(&client));
        let signed = fresh
            .sign_up(&SignUp {
                slug: setup.slug.clone(),
                name: setup.name.trim().into(),
                email: setup.email.trim().into(),
                timezone: setup.schedule.timezone.clone(),
                locale: None,
            })
            .await
            .map_err(step_refusal)?;
        self.keep_key(&signed.api_key).await?;
        let client = fresh.with_key(&signed.api_key);
        {
            let mut state = self.state.lock().await;
            state.client = client.clone();
            state.epoch += 1;
        }
        // A new host has nothing on the service yet.
        setup.done = local::Progress {
            host: true,
            ..Default::default()
        };
        self.keep_progress(setup).await;
        Ok(client)
    }

    async fn turn(&self, step: u8) {
        let mut state = self.state.lock().await;
        state.turning = Some(Turning {
            step,
            error: String::new(),
        });
        self.publish(&state);
    }

    /// Keeps what "Turn on" did so far on this computer, at once.
    async fn keep_progress(&self, setup: &local::Setup) {
        let mut state = self.state.lock().await;
        if let Some(saved) = state.local.data.setup.as_mut() {
            saved.done = setup.done.clone();
        }
        Self::save(&state);
        self.publish(&state);
    }

    /// Booking is paused (no calendar holds new bookings, booking.md "Account removed"): new
    /// bookings go into `remote_id` of `account`, whose access the service gets first when it
    /// has none.
    pub async fn use_target(
        &self,
        account: AccountId,
        remote_id: &str,
        name: &str,
        consent: &dyn Consent,
    ) -> Answer<()> {
        let id = account.0.to_string();
        let mut calendars = {
            let state = self.state.lock().await;
            let data = &state.local.data;
            if !data
                .connections
                .iter()
                .any(|c| c.id == id && c.status == ConnectionStatus::Ok)
            {
                drop(state);
                self.add_access(account, consent).await?;
                self.state.lock().await.local.data.calendars.clone()
            } else {
                data.calendars.clone()
            }
        };
        for c in &mut calendars {
            c.target = c.connection_id == id && c.remote_id == remote_id;
        }
        if !calendars.iter().any(|c| c.target) {
            calendars.push(CalendarChoice {
                connection_id: id,
                remote_id: remote_id.into(),
                name: name.into(),
                check_busy: true,
                target: true,
            });
        }
        self.edit(Edit::PutCalendars { calendars }).await;
        Ok(())
    }

    /// "Change calendars": the access of each account that has a chosen calendar and none on
    /// the service yet, then the calendars.
    pub async fn set_calendars(
        &self,
        calendars: Vec<CalendarChoice>,
        consent: &dyn Consent,
    ) -> Answer<()> {
        let connected: Vec<String> = {
            let state = self.state.lock().await;
            state
                .local
                .data
                .connections
                .iter()
                .map(|c| c.id.clone())
                .collect()
        };
        let mut added: Vec<String> = Vec::new();
        for c in calendars.iter().filter(|c| c.check_busy || c.target) {
            if connected.contains(&c.connection_id) || added.contains(&c.connection_id) {
                continue;
            }
            let account = AccountId(c.connection_id.parse().unwrap_or(-1));
            self.add_access(account, consent).await?;
            added.push(c.connection_id.clone());
        }
        self.edit(Edit::PutCalendars { calendars }).await;
        Ok(())
    }

    /// "Turn off booking" (J5): the service deletes the host, the copied access and the event
    /// types; the key and the copy go. Bookings stay in the calendar.
    pub async fn turn_off(&self) -> Answer<()> {
        let client = self.client().await;
        match client.delete_host().await {
            Ok(()) => {}
            // The service no longer knows this key: there is nothing left to delete there.
            Err(f) if matches!(f.error, Error::Auth(_)) => {}
            Err(f) => return Err(f.into()),
        }
        if let Some(secrets) = service().secrets.clone() {
            secrets
                .delete(BOOKING_ACCOUNT, SecretKind::BookingKey)
                .await
                .map_err(|e| Refusal::text(e.to_string()))?;
        }
        let mut state = self.state.lock().await;
        state.epoch += 1;
        state.local.clear();
        state.client = Client::new(self.wire_of(&state.client));
        state.reach = Reach::Ok;
        Self::save(&state);
        self.publish(&state);
        Ok(())
    }

    fn wire_of(&self, _client: &Client) -> Arc<dyn Wire> {
        if let Some(demo) = self.demo.lock().ok().and_then(|d| d.clone()) {
            return demo;
        }
        match MODE.get() {
            Some(Mode::Real { offline: false, .. }) => match HttpWire::new(&base_url()) {
                Ok(wire) => Arc::new(wire),
                Err(_) => Arc::new(Offline),
            },
            _ => Arc::new(Offline),
        }
    }

    async fn keep_key(&self, key: &str) -> Answer<()> {
        if let Some(secrets) = service().secrets.clone() {
            secrets
                .store(BOOKING_ACCOUNT, SecretKind::BookingKey, key)
                .await
                .map_err(|_| {
                    Refusal::text("Hyperbox could not save the booking key in your keyring.")
                })?;
        }
        Ok(())
    }

    /// "Sign in again" (recovery): the service emails a code to the host's address.
    pub async fn recover(&self, email: &str) -> Answer<()> {
        Ok(self.client().await.recover(email.trim()).await?)
    }

    pub async fn recover_confirm(&self, email: &str, code: &str) -> Answer<()> {
        let client = self.client().await;
        let key = client.recover_confirm(email.trim(), code.trim()).await?;
        self.keep_key(&key).await?;
        {
            let mut state = self.state.lock().await;
            state.client = client.with_key(&key);
            state.reach = Reach::Ok;
            state.epoch += 1;
        }
        self.reload().await;
        Ok(())
    }

    /// Gives the service the calendar access of one more account (or new access after a
    /// revoked token).
    pub async fn add_access(&self, id: AccountId, consent: &dyn Consent) -> Answer<Connection> {
        let client = self.client().await;
        let connection = self.connect(&client, id, consent).await?;
        self.reload().await;
        Ok(connection)
    }

    /// Gives the service an account's access. A Google grant that the calendar refuses
    /// (revoked, or issued for an earlier Google client of Hyperbox) is removed and asked for
    /// once more in the browser. Each grant is renewed at most once: a second refusal of the
    /// same grant is the error, never a loop.
    async fn connect(
        &self,
        client: &Client,
        account: AccountId,
        consent: &dyn Consent,
    ) -> Answer<Connection> {
        let id = account.0.to_string();
        let mut renewed = Vec::new();
        loop {
            let credential = self.access.credential(account, consent).await?;
            let failure = match client.put_connection(&id, &credential).await {
                Ok(connection) => return Ok(connection),
                Err(failure) => failure,
            };
            match refused_grant(&credential, &failure) {
                Some(dead) if !renewed.contains(&dead) => {
                    self.access.forget(account, dead).await?;
                    renewed.push(dead);
                }
                Some(_) => {
                    return Err(Refusal {
                        text: refused_text(&credential),
                        ..failure.into()
                    });
                }
                None => return Err(step_refusal(failure)),
            }
        }
    }

    /// The service forgets an account's access; its calendars leave the lists.
    pub async fn remove_access(&self, id: AccountId) -> Answer<()> {
        self.client()
            .await
            .delete_connection(&id.0.to_string())
            .await?;
        self.reload().await;
        Ok(())
    }

    /// Stops a Google consent that waits in the browser.
    pub fn cancel_consent(&self) {
        self.access.cancel();
    }

    /// The calendars of an account's access, as the provider lists them now.
    pub async fn remote_calendars(&self, id: AccountId) -> Answer<Vec<RemoteCalendar>> {
        Ok(self
            .client()
            .await
            .connection_calendars(&id.0.to_string())
            .await?)
    }

    /// A page of bookings from the service; while it cannot be reached, the copy's rows that
    /// match (and `offline`).
    pub async fn bookings(&self, query: BookingQuery) -> Answer<(BookingPage, bool)> {
        let client = self.client().await;
        match client.bookings(&query).await {
            Ok(page) => {
                let mut state = self.state.lock().await;
                if query.q.is_empty() && query.event_type.is_empty() && query.cursor.is_none() {
                    state.local.keep_page(query.view, page.bookings.clone());
                    Self::save(&state);
                }
                Self::reached(&mut state, Ok(()));
                self.publish(&state);
                Ok((page, false))
            }
            Err(f) if f.retries() => {
                let mut state = self.state.lock().await;
                Self::reached(&mut state, Err(&f));
                self.publish(&state);
                let q = query.q.to_lowercase();
                let rows = state
                    .local
                    .data
                    .bookings
                    .get(query.view.name())
                    .into_iter()
                    .flatten()
                    .filter(|b| query.event_type.is_empty() || b.event_type_id == query.event_type)
                    .filter(|b| {
                        q.is_empty()
                            || b.name.to_lowercase().contains(&q)
                            || b.email.to_lowercase().contains(&q)
                    })
                    .cloned()
                    .collect();
                Ok((
                    BookingPage {
                        bookings: rows,
                        cursor: None,
                    },
                    true,
                ))
            }
            Err(f) => Err(f.into()),
        }
    }

    /// One booking: the copy's at once when it has it, else the service's.
    pub async fn booking(&self, id: &str) -> Answer<Booking> {
        let client = self.client().await;
        match client.booking(id).await {
            Ok(booking) => {
                let mut state = self.state.lock().await;
                state.local.put_booking(booking.clone());
                Self::save(&state);
                self.publish(&state);
                Ok(booking)
            }
            Err(f) if f.retries() => self
                .state
                .lock()
                .await
                .local
                .booking(id)
                .cloned()
                .ok_or_else(|| f.into()),
            Err(f) => Err(f.into()),
        }
    }

    /// A host action on a booking: "cancel", "reschedule" (`value`: the new start), "ask"
    /// (ask to reschedule), "approve", "decline", "noShow" ("true"/"false"), "note". `message`
    /// goes to the invitee.
    pub async fn act(&self, id: &str, action: &str, value: &str) -> Answer<Booking> {
        let client = self.client().await;
        if action == "reschedule"
            && let Ok(mut moved) = self.moved_here.lock()
        {
            moved.insert(id.to_owned());
        }
        let answer = match action {
            "cancel" => client.cancel(id, value).await,
            "reschedule" => client.reschedule(id, value).await,
            "ask" => client.ask_reschedule(id, value).await,
            "approve" => client.approve(id, value).await,
            "decline" => client.decline(id, value).await,
            "noShow" => client.update_booking(id, Some(value == "true"), None).await,
            "note" => client.update_booking(id, None, Some(value)).await,
            _ => return Err(Refusal::text("Unknown booking action.")),
        }?;
        let booking = match answer {
            Some(booking) => booking,
            None => client.booking(id).await?,
        };
        let mut state = self.state.lock().await;
        state.local.put_booking(booking.clone());
        Self::save(&state);
        self.publish(&state);
        drop(state);
        if matches!(action, "cancel" | "reschedule" | "approve" | "decline")
            && let Some(account) = self.target_account()
        {
            service().engine.sync_calendar(account);
        }
        Ok(booking)
    }

    pub async fn single_use(&self, event_type: &str) -> Answer<String> {
        Ok(self.client().await.single_use(event_type).await?)
    }

    pub async fn slots(&self, event_type: &str, query: SlotQuery) -> Answer<Slots> {
        Ok(self.client().await.slots(event_type, &query).await?)
    }

    pub async fn one_off(&self, request: OneOff) -> Answer<String> {
        let link = self.client().await.one_off(&request).await?;
        let mut state = self.state.lock().await;
        if !state
            .local
            .data
            .event_types
            .iter()
            .any(|e| e.id == link.event_type.id)
        {
            state.local.data.event_types.push(link.event_type);
        }
        Self::save(&state);
        self.publish(&state);
        Ok(link.url)
    }

    /// Writes the bookings of `view` as CSV to `path`.
    pub async fn export_csv(&self, view: View, path: std::path::PathBuf) -> Answer<String> {
        let bytes = self.client().await.bookings_csv(view).await?;
        let shown = path.display().to_string();
        tokio::task::spawn_blocking(move || std::fs::write(&path, bytes))
            .await
            .map_err(|_| Refusal::text("The file was not saved."))?
            .map_err(|e| Refusal::text(format!("The file was not saved: {}", e.kind())))?;
        Ok(shown)
    }

    pub async fn webhooks(&self) -> Answer<Vec<Webhook>> {
        Ok(self.client().await.webhooks().await?)
    }

    pub async fn put_webhook(&self, hook: Webhook) -> Answer<Webhook> {
        Ok(self.client().await.put_webhook(&hook).await?)
    }

    pub async fn delete_webhook(&self, id: &str) -> Answer<()> {
        Ok(self.client().await.delete_webhook(id).await?)
    }

    pub async fn insights(&self, from: &str, to: &str) -> Answer<Insights> {
        Ok(self.client().await.insights(from, to).await?)
    }

    /// The demo only (tests and captures): "on", "off", "unreachable", "reachable", "offline",
    /// "failAccess" (the calendar access does not reach the service), "calError" (Work's
    /// calendar sign-in expired), "paused" (no calendar holds new bookings), "fresh" (on, just
    /// after setup), "holdAccess" (Turn on waits at the calendar access), "loading", "auth"
    /// (the key no longer works: "Sign in again").
    pub async fn use_demo(&self, name: &str) {
        let Some(old) = self.demo.lock().ok().and_then(|d| d.clone()) else {
            return;
        };
        match name {
            "unreachable" | "reachable" | "offline" => {
                old.set_reachable(name == "reachable");
                old.fail_calls(None);
                self.state.lock().await.offline = name == "offline";
            }
            "failAccess" => old.fail_calls(Some("/api/v1/connections")),
            "holdAccess" => old.hold_calls(Some("/api/v1/connections")),
            "loading" => {
                let mut state = self.state.lock().await;
                state.loaded = false;
                self.publish(&state);
                return;
            }
            "auth" => {
                let mut state = self.state.lock().await;
                state.reach = Reach::Auth;
                self.publish(&state);
                return;
            }
            "calError" => old.break_connection("3"),
            "paused" => {
                let client = self.client().await;
                let _ = client.delete_connection("1").await;
            }
            "on" | "off" | "fresh" => {
                let now = demo_now(service());
                let demo = Arc::new(if name == "fresh" {
                    DemoService::fresh(now.unwrap_or(0))
                } else {
                    demo_service(now.unwrap_or(0), name == "on")
                });
                if let Ok(mut slot) = self.demo.lock() {
                    *slot = Some(demo.clone());
                }
                let mut state = self.state.lock().await;
                state.epoch += 1;
                state.local = Local::memory().at(now);
                state.client = Client::new(demo);
                if name != "off" {
                    state.client = state.client.with_key(DEMO_KEY);
                }
                state.reach = Reach::Ok;
                state.offline = false;
                state.turning = None;
            }
            _ => return,
        }
        let client = self.client().await;
        if client.has_key() {
            self.pass(true).await;
        } else {
            let state = self.state.lock().await;
            self.publish(&state);
        }
    }
}

fn on_in_demo() -> bool {
    hyperbox_core::env::var("HYPERBOX_DEMO_BOOKING").as_deref() != Some("off")
}

/// What booking links start with: the demo's `book.<domain>`, else the service's host.
pub(crate) fn link_base() -> String {
    if service().is_demo() && !matches!(MODE.get(), Some(Mode::Real { offline: true, .. })) {
        return hyperbox_booking::wire::link_base(hyperbox_booking::demo::DEMO_BASE);
    }
    hyperbox_booking::wire::link_base(&base_url())
}

/// The computer's IANA zone ("Europe/Berlin"), else UTC.
pub(crate) fn system_zone() -> String {
    jiff::tz::TimeZone::system()
        .iana_name()
        .unwrap_or("UTC")
        .to_owned()
}

/// What the setup says when the service stops answering during "Turn on".
const NO_ANSWER: &str =
    "No answer from the booking service. Check your connection, then try again.";

/// A failed step of "Turn on" in words for the step list: one that may pass later asks to try
/// again; a refusal says what the service said.
fn step_refusal(failure: Failure) -> Refusal {
    if failure.retries() {
        Refusal {
            text: NO_ANSWER.into(),
            field: String::new(),
            code: "unreachable".into(),
        }
    } else {
        failure.into()
    }
}

/// The Google grant that a refusal of an account's access names: the service checks each
/// grant with Google and names the one Google refused (`invalid` on `refreshToken` or
/// `readRefreshToken`).
fn refused_grant(credential: &Credential, failure: &Failure) -> Option<SecretKind> {
    let Credential::Google {
        read_refresh_token, ..
    } = credential
    else {
        return None;
    };
    if !failure.is("invalid") {
        return None;
    }
    match failure.field.as_deref()? {
        "refreshToken" => Some(SecretKind::CalendarWriteRefreshToken),
        "readRefreshToken" if read_refresh_token.is_some() => {
            Some(SecretKind::CalendarRefreshToken)
        }
        _ => None,
    }
}

/// What the setup says when Google refuses a renewed grant too: the account it is about.
fn refused_text(credential: &Credential) -> String {
    let account = match credential {
        Credential::Google { account, .. } | Credential::CalDav { account, .. } => account,
    };
    format!("Gmail · {account}: Google refused this calendar sign-in.")
}

/// The accounts' calendar access as booking gives it to the service: the app's keyring and
/// Google consent ([`Keyring`]), a fake in tests.
pub(crate) trait Access: Send + Sync {
    /// An account's access now; a Google grant that is missing is asked for in the browser.
    fn credential<'a>(
        &'a self,
        id: AccountId,
        consent: &'a dyn Consent,
    ) -> BoxFuture<'a, Answer<Credential>>;

    /// Removes a Google grant that the calendar refused, so the next `credential` asks for it
    /// again.
    fn forget(&self, id: AccountId, grant: SecretKind) -> BoxFuture<'_, Answer<()>>;

    /// Stops a Google consent that waits in the browser.
    fn cancel(&self);
}

/// [`Access`] from the keyring, with Google consent in the browser.
#[derive(Default)]
struct Keyring {
    /// A Google consent that waits in the browser.
    consent: StdMutex<Option<oneshot::Sender<()>>>,
}

impl Access for Keyring {
    fn credential<'a>(
        &'a self,
        id: AccountId,
        consent: &'a dyn Consent,
    ) -> BoxFuture<'a, Answer<Credential>> {
        Box::pin(self.load(id, consent))
    }

    fn forget(&self, id: AccountId, grant: SecretKind) -> BoxFuture<'_, Answer<()>> {
        Box::pin(async move {
            let secrets = service()
                .secrets
                .clone()
                .ok_or_else(|| Refusal::text("Booking needs the system keyring."))?;
            grants::forget(secrets.as_ref(), id, grant)
                .await
                .map_err(|_| Refusal::text("Hyperbox could not change your keyring."))
        })
    }

    fn cancel(&self) {
        if let Some(cancel) = self.consent.lock().ok().and_then(|mut c| c.take()) {
            let _ = cancel.send(());
        }
    }
}

impl Keyring {
    /// Google: the events grant and, for an account with its own calendar grant, the read
    /// grant; each is asked for in the browser when it is missing or another Google client
    /// issued it. CalDAV: the calendar home, the login name and its password.
    async fn load(&self, id: AccountId, consent: &dyn Consent) -> Answer<Credential> {
        let s = service();
        let account = s
            .account(id)
            .ok_or_else(|| Refusal::text("This account was removed."))?;
        if s.is_demo() {
            return Ok(match calendar_kind(&account) {
                Some(Kind::CalDav { url, user, .. }) => Credential::CalDav {
                    account: account.address.clone(),
                    url,
                    username: user,
                    password: "demo".into(),
                },
                _ => Credential::Google {
                    account: account.address.clone(),
                    refresh_token: "demo".into(),
                    read_refresh_token: None,
                },
            });
        }
        let secrets = s
            .secrets
            .clone()
            .ok_or_else(|| Refusal::text("Booking needs the system keyring."))?;
        match calendar_kind(&account) {
            Some(Kind::Google { own_read_grant }) => {
                let client = super::calendar::oauth()
                    .map_err(|e| Refusal::text(crate::calendar_week::user_text(&e)))?;
                let client = client.client_id();
                let refresh_token = self
                    .grant(id, SecretKind::CalendarWriteRefreshToken, client, consent)
                    .await?
                    .ok_or_else(|| {
                        Refusal::text("Google did not give Hyperbox permission to add events.")
                    })?;
                // Only a grant of its own: the mail grant never leaves this computer.
                let read_refresh_token = if own_read_grant {
                    self.grant(id, SecretKind::CalendarRefreshToken, client, consent)
                        .await?
                } else {
                    None
                };
                Ok(Credential::Google {
                    account: account.address.clone(),
                    refresh_token,
                    read_refresh_token,
                })
            }
            Some(Kind::CalDav { url, user, secret }) => {
                let password = secrets
                    .load(id, secret)
                    .await
                    .ok()
                    .flatten()
                    .ok_or_else(|| Refusal::text("No password is saved for this account."))?;
                Ok(Credential::CalDav {
                    account: account.address.clone(),
                    url,
                    username: user,
                    password,
                })
            }
            None => Err(Refusal::text(format!(
                "Booking cannot use the calendar of {} yet.",
                account.address
            ))),
        }
    }

    /// A Google calendar grant of `client`, asked for in the browser when there is none.
    async fn grant(
        &self,
        id: AccountId,
        kind: SecretKind,
        client: &str,
        consent: &dyn Consent,
    ) -> Answer<Option<String>> {
        let secrets = service()
            .secrets
            .clone()
            .ok_or_else(|| Refusal::text("Booking needs the system keyring."))?;
        let load = || grants::load(secrets.as_ref(), id, kind, client);
        let unread = |_| Refusal::text("Hyperbox could not read your keyring.");
        if let Some(grant) = load().await.map_err(unread)? {
            return Ok(Some(grant));
        }
        self.ask(id, kind, consent).await?;
        load().await.map_err(unread)
    }

    /// The Google consent for one calendar grant (the browser opens).
    async fn ask(&self, id: AccountId, kind: SecretKind, consent: &dyn Consent) -> Answer<()> {
        let (cancel, cancelled) = oneshot::channel();
        if let Ok(mut open) = self.consent.lock() {
            *open = Some(cancel);
        }
        let browser = |url: &str| consent.browser(id, url);
        let result = if kind == SecretKind::CalendarRefreshToken {
            service().authorize_calendar(id, browser, cancelled).await
        } else {
            service()
                .authorize_calendar_writes(id, browser, cancelled)
                .await
        };
        if let Ok(mut open) = self.consent.lock() {
            *open = None;
        }
        match result {
            Ok(true) => Ok(()),
            Ok(false) => Err(Refusal {
                text: "Booking was not turned on.".into(),
                field: String::new(),
                code: "cancelled".into(),
            }),
            Err(e) => Err(Refusal::text(crate::calendar_week::user_text(&e))),
        }
    }
}

/// An account whose calendars booking can use, for the setup's defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    pub id: i64,
    pub address: String,
    pub google: bool,
}

/// A calendar of the local store, for the setup's defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    pub account: i64,
    pub remote_id: String,
    pub name: String,
    pub primary: bool,
    pub writable: bool,
}

/// The setup's choices when the host makes none (owner, 2026-11-28): every own writable
/// calendar is checked (read-only ones, as birthdays, holidays and shared calendars, are off);
/// bookings go into the main calendar of the first Google account (so meetings get a Meet
/// link), else the first account's; the hours are weekdays 9 to 5 in `zone`. With these, setup
/// is four clicks.
pub(crate) fn defaults(
    sources: &[Source],
    calendars: &[Listed],
    name: &str,
    zone: &str,
) -> local::Setup {
    let mut choices: Vec<CalendarChoice> = Vec::new();
    for source in sources {
        let mut own: Vec<&Listed> = calendars
            .iter()
            .filter(|c| c.account == source.id)
            .collect();
        own.sort_by_key(|c| !c.primary);
        choices.extend(own.into_iter().map(|c| CalendarChoice {
            connection_id: source.id.to_string(),
            remote_id: c.remote_id.clone(),
            name: c.name.clone(),
            check_busy: c.writable,
            target: false,
        }));
    }
    let writable = |c: &&CalendarChoice| {
        calendars.iter().any(|l| {
            l.account.to_string() == c.connection_id && l.remote_id == c.remote_id && l.writable
        })
    };
    let primary = |c: &&CalendarChoice| {
        calendars.iter().any(|l| {
            l.account.to_string() == c.connection_id && l.remote_id == c.remote_id && l.primary
        })
    };
    let google: Vec<String> = sources
        .iter()
        .filter(|s| s.google)
        .map(|s| s.id.to_string())
        .collect();
    let target = choices
        .iter()
        .filter(writable)
        .filter(|c| google.contains(&c.connection_id))
        .find(primary)
        .or_else(|| choices.iter().filter(writable).find(primary))
        .or_else(|| choices.iter().find(writable))
        .map(|c| (c.connection_id.clone(), c.remote_id.clone()));
    if let Some((account, remote)) = target {
        for c in &mut choices {
            c.target = c.connection_id == account && c.remote_id == remote;
            c.check_busy |= c.target;
        }
    }
    local::Setup {
        step: 1,
        name: name.into(),
        slug: String::new(),
        email: sources
            .first()
            .map(|s| s.address.clone())
            .unwrap_or_default(),
        calendars: choices,
        schedule: Schedule::working_hours(&new_id("s"), "Working hours", zone),
        event_type_id: new_id("et"),
        done: local::Progress::default(),
    }
}

/// The host's name: the demo's host; else the full name of the computer's user; else the
/// address's name ("hossam" from hossam@example.com).
fn host_name(address: &str) -> String {
    if service().is_demo() {
        return "Hossam Saraya".into();
    }
    let user = std::env::var("USER").unwrap_or_default();
    let full = std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|passwd| {
            passwd.lines().find_map(|line| {
                let fields: Vec<&str> = line.split(':').collect();
                (fields.first() == Some(&user.as_str()))
                    .then(|| {
                        fields
                            .get(4)?
                            .split(',')
                            .next()
                            .map(str::trim)
                            .map(String::from)
                    })
                    .flatten()
            })
        })
        .filter(|name| !name.is_empty());
    full.unwrap_or_else(|| {
        let local = address.split('@').next().unwrap_or("");
        let mut chars = local.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default()
    })
}

/// A link name from text: lowercase letters, digits and single dashes.
pub(crate) fn slugify(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if (c.is_whitespace() || c == '-' || c == '.' || c == '_') && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').chars().take(40).collect()
}

/// The links a name can have, in the order the setup tries them: first name, first-last,
/// first and last together; else the address's name.
pub(crate) fn slug_candidates(name: &str, address: &str) -> Vec<String> {
    let words: Vec<String> = name
        .split_whitespace()
        .map(slugify)
        .filter(|w| !w.is_empty())
        .collect();
    let mut out: Vec<String> = Vec::new();
    if let Some(first) = words.first() {
        out.push(first.clone());
        if let Some(last) = words.last().filter(|_| words.len() > 1) {
            out.push(format!("{first}-{last}"));
            out.push(format!("{first}{last}"));
        }
    }
    let local = slugify(address.split('@').next().unwrap_or(""));
    if !local.is_empty() && !out.contains(&local) {
        out.push(local);
    }
    out.retain(|s| s.len() >= 3);
    out
}

/// The event types "Turn on" makes: the ones of the last time booking was on, else "30 min
/// meeting"; all of them with the setup's hours.
fn first_event_types(setup: &local::Setup, kept: Vec<EventType>) -> Vec<EventType> {
    if kept.is_empty() {
        return vec![EventType {
            id: setup.event_type_id.clone(),
            slug: "30-min-meeting".into(),
            title: "30 min meeting".into(),
            active: true,
            config: EventTypeConfig {
                schedule_id: setup.schedule.id.clone(),
                ..Default::default()
            },
            ..Default::default()
        }];
    }
    kept.into_iter()
        .map(|mut e| {
            e.config.schedule_id = setup.schedule.id.clone();
            e.url.clear();
            e
        })
        .collect()
}

/// A random id for a new event type, schedule or question.
pub(crate) fn new_id(prefix: &str) -> String {
    format!(
        "{prefix}_{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    )
}

/// The calendar access an account can give the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `own_read_grant`: the calendar reads with a grant of its own, not the mail's.
    Google { own_read_grant: bool },
    CalDav {
        url: String,
        user: String,
        secret: SecretKind,
    },
}

/// The calendar access of an account; the demo's accounts have no calendar record, so the
/// first one shows as Google and the others as CalDAV, as the artboards' accounts.
fn source_kind(s: &Service, account: &Account) -> Option<Kind> {
    calendar_kind(account).or_else(|| {
        s.is_demo().then(|| {
            if account.tone <= 1 {
                Kind::Google {
                    own_read_grant: true,
                }
            } else {
                Kind::CalDav {
                    url: String::new(),
                    user: account.address.clone(),
                    secret: SecretKind::Password,
                }
            }
        })
    })
}

pub(crate) fn calendar_kind(account: &Account) -> Option<Kind> {
    let calendar = account.calendar.as_ref()?;
    match &calendar.backend {
        CalendarBackend::GoogleApi => Some(Kind::Google {
            own_read_grant: calendar.credential
                == CredentialRef::OAuth {
                    grant: GrantId::CalendarRead,
                },
        }),
        CalendarBackend::CalDav { home_set } => {
            let secret = match (&calendar.credential, &account.mail.credential) {
                (CredentialRef::CalendarPassword, _) => SecretKind::CalendarPassword,
                (CredentialRef::SameAsMail, CredentialRef::Password) => SecretKind::Password,
                // A Fastmail sign-in token is not a login the service can use.
                _ => return None,
            };
            let user = match &account.mail.backend {
                MailBackend::Imap(endpoint) => endpoint.user.clone(),
                _ => account.address.clone(),
            };
            Some(Kind::CalDav {
                url: home_set.clone(),
                user,
                secret,
            })
        }
        CalendarBackend::Graph => None,
    }
}

impl Service {
    /// The busy times of one day (`YYYY-MM-DD`, the computer's zone) in every calendar of this
    /// computer, for the setup's drawing: `[{ account, remoteId, start, end }]` in minutes of
    /// that day. Declined and cancelled events, and whole-day ones, do not block (booking.md
    /// rule 2).
    pub(crate) async fn busy_day(&self, date: &str) -> serde_json::Value {
        let Ok(day) = date.parse::<jiff::civil::Date>() else {
            return serde_json::json!([]);
        };
        let zone = jiff::tz::TimeZone::system();
        let (Ok(start), Ok(end)) = (
            day.to_zoned(zone.clone()),
            day.tomorrow().and_then(|d| d.to_zoned(zone.clone())),
        ) else {
            return serde_json::json!([]);
        };
        let (from, to) = (
            start.timestamp().as_millisecond(),
            end.timestamp().as_millisecond(),
        );
        let read = self
            .calendar_read(move |store| {
                let calendars = store.calendars()?;
                let events = store.calendar_events(from, to, "", "")?;
                Ok((calendars, events))
            })
            .await;
        let Ok((calendars, events)) = read else {
            return serde_json::json!([]);
        };
        let minutes = |ms: i64| (ms.clamp(from, to) - from) / 60_000;
        let busy: Vec<serde_json::Value> = events
            .into_iter()
            .filter_map(|(_, event)| {
                let hyperbox_store::calendar::When::Timed { start, end, .. } = event.when else {
                    return None;
                };
                let declined =
                    event.details.response == Some(hyperbox_core::contract::calendar::Rsvp::No);
                if event.details.cancelled || declined {
                    return None;
                }
                let calendar = calendars.iter().find(|c| c.id == event.calendar)?;
                Some(serde_json::json!({
                    "account": calendar.account.0, "remoteId": calendar.remote_id,
                    "start": minutes(start), "end": minutes(end),
                }))
            })
            .collect();
        serde_json::Value::Array(busy)
    }

    /// The accounts whose calendars booking can check, with their calendars from the store:
    /// `[{ id, name, address, tone, kind: "google"|"caldav", calendars: [{ remoteId, name,
    /// primary, writable, shade, colors }] }]`. `colors`: the calendar's own colors in the theme
    /// of `grounds` (as the calendar panel shows it), null for the account's shade. An account
    /// Booking cannot use is left out.
    pub(crate) async fn booking_accounts(&self, grounds: &str) -> serde_json::Value {
        let calendars = self
            .calendar_read(|store| store.calendars())
            .await
            .unwrap_or_default();
        let colors = crate::calendar_week::colors::colors(
            &calendars,
            crate::calendar_week::colors::grounds(grounds).as_ref(),
        );
        let accounts: Vec<serde_json::Value> = self
            .accounts()
            .into_iter()
            .filter_map(|account| {
                let kind = source_kind(self, &account)?;
                let own: Vec<serde_json::Value> = calendars
                    .iter()
                    .filter(|c| c.account == account.id)
                    .map(|c| {
                        serde_json::json!({
                            "remoteId": c.remote_id, "name": c.name,
                            "primary": c.primary, "writable": c.writable,
                            "shade": c.shade, "colors": colors.of(c.id)["colors"],
                        })
                    })
                    .collect();
                Some(serde_json::json!({
                    "id": account.id.0, "name": account.name, "address": account.address,
                    "tone": account.tone,
                    "kind": match kind { Kind::Google { .. } => "google", Kind::CalDav { .. } => "caldav" },
                    "calendars": own,
                }))
            })
            .collect();
        serde_json::Value::Array(accounts)
    }
}

#[cfg(test)]
mod tests;
