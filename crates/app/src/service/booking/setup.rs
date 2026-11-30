//! The setup and "Turn on booking": the link check, the setup the host makes on this computer,
//! each step of turning on (kept as it finishes), the calendars and "Turn off booking".

use std::sync::Arc;

use hyperbox_auth::{BOOKING_ACCOUNT, SecretKind};
use hyperbox_booking::local;
use hyperbox_booking::model::*;
use hyperbox_booking::wire::{HttpWire, Wire, base_url};
use hyperbox_booking::{Client, Edit};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::AccountId;

use super::access::step_refusal;
use super::defaults::{Listed, Source, defaults, first_event_types, host_name, slug_candidates};
use super::{
    Answer, Bookings, Consent, Kind, MODE, Mode, Offline, Reach, Refusal, Turning, service,
    source_kind, system_zone,
};

impl Bookings {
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
}
