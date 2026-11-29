//! Google Calendar sessions of every Account (contract v12b). The engine's calendar source and
//! the app's week refresh and sign-in flows share them: one read session (its source keeps the
//! calendar list for every events page) and one write session per Account.

use std::collections::HashMap;
use std::sync::Arc;

use hyperbox_auth::{GoogleOAuth, GoogleTokens, SecretKind, Secrets, grants};
use hyperbox_core::contract::calendar::{
    CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarObject, CalendarPage,
    CalendarRange, CalendarSource, ItemKey, Rsvp, WriteResult,
};
use hyperbox_core::contract::model::AccountId;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use hyperbox_gmail::calendar::{
    BASE_URL, GoogleCalendar, GoogleCalendarSource, RequestLimiter, capabilities,
};
use tokio::sync::{Mutex, MutexGuard};

use crate::google::Google;
use crate::lock;

/// The Google Calendar sessions of every Account. It exists before the engine starts, so each
/// Account's loop gets its source at start.
#[derive(Default)]
pub struct GoogleCalendars {
    /// `None` in the demo.
    secrets: Option<Arc<dyn Secrets>>,
    /// A fixed Google (fake servers in tests); `None` reads the configuration when needed.
    google: Option<Google>,
    readers: Mutex<HashMap<AccountId, ReadSession>>,
    writers: Mutex<HashMap<AccountId, CalendarSession>>,
    /// Google's quota is per user: the reader and the writer of an Account share one limiter.
    limiters: std::sync::Mutex<HashMap<AccountId, Arc<RequestLimiter>>>,
}

struct CalendarSession {
    tokens: Arc<GoogleTokens>,
    client: Arc<GoogleCalendar>,
}

impl CalendarSession {
    fn new(tokens: GoogleTokens, base: &str, limiter: Arc<RequestLimiter>) -> Result<Self> {
        let tokens = Arc::new(tokens);
        let client = Arc::new(GoogleCalendar::with_limiter(tokens.clone(), base, limiter)?);
        Ok(Self { tokens, client })
    }
}

/// The read session and its source. The source lives as long as the session, so its calendar
/// list serves every events page of a refresh: a page never lists the calendars again.
pub struct ReadSession {
    session: CalendarSession,
    source: Arc<GoogleCalendarSource>,
}

impl ReadSession {
    fn new(
        tokens: GoogleTokens,
        base: &str,
        limiter: Arc<RequestLimiter>,
        address: &str,
    ) -> Result<Self> {
        let session = CalendarSession::new(tokens, base, limiter)?;
        let client = &session.client;
        let source = Arc::new(GoogleCalendarSource::new(
            client.clone(),
            client.clone(),
            address,
        ));
        Ok(Self { session, source })
    }
}

/// Every Account's read session, held while a new read grant is put in place: no reader opens
/// with the old grant meanwhile.
pub struct Readers<'a> {
    calendars: &'a GoogleCalendars,
    sessions: MutexGuard<'a, HashMap<AccountId, ReadSession>>,
}

impl Readers<'_> {
    /// Ends the Account's read session, if it has one.
    pub async fn retire(&mut self, id: AccountId) {
        if let Some(previous) = self.sessions.remove(&id) {
            previous.session.tokens.retire().await;
        }
    }

    /// A read session with these tokens; [`Readers::insert`] puts it in place.
    pub fn open(
        &self,
        id: AccountId,
        tokens: GoogleTokens,
        base: &str,
        address: &str,
    ) -> Result<ReadSession> {
        ReadSession::new(tokens, base, self.calendars.limiter(id), address)
    }

    pub fn insert(&mut self, id: AccountId, session: ReadSession) {
        self.sessions.insert(id, session);
    }
}

/// Every Account's write session, held while a new write grant is put in place.
pub struct Writers<'a> {
    calendars: &'a GoogleCalendars,
    sessions: MutexGuard<'a, HashMap<AccountId, CalendarSession>>,
}

impl Writers<'_> {
    /// Ends the Account's write session, if it has one.
    pub async fn retire(&mut self, id: AccountId) {
        if let Some(previous) = self.sessions.remove(&id) {
            previous.tokens.retire().await;
        }
    }

    /// Puts a write session with these tokens in place.
    pub fn open(&mut self, id: AccountId, tokens: GoogleTokens, base: &str) -> Result<()> {
        let session = CalendarSession::new(tokens, base, self.calendars.limiter(id))?;
        self.sessions.insert(id, session);
        Ok(())
    }
}

impl GoogleCalendars {
    pub(crate) fn new(secrets: Option<Arc<dyn Secrets>>, google: Option<Google>) -> Self {
        Self {
            secrets,
            google,
            ..Self::default()
        }
    }

    /// The calendar the engine syncs for an Account whose Google calendar is connected; `None`
    /// in the demo.
    pub(crate) fn source(
        self: &Arc<Self>,
        id: AccountId,
        address: &str,
    ) -> Option<Arc<dyn CalendarSource>> {
        self.secrets.is_some().then(|| {
            Arc::new(AccountCalendar {
                calendars: Arc::clone(self),
                id,
                address: address.to_owned(),
            }) as Arc<dyn CalendarSource>
        })
    }

    fn secrets(&self) -> Result<Arc<dyn Secrets>> {
        self.secrets
            .clone()
            .ok_or_else(|| Error::Invalid("Calendar unavailable in demo mode.".into()))
    }

    fn oauth(&self) -> Result<GoogleOAuth> {
        Ok(Google::resolve(&self.google)?.oauth)
    }

    /// The Account's read client and its source. `Error::Auth` until the calendar is connected.
    pub async fn reader(
        &self,
        id: AccountId,
        address: &str,
        oauth: GoogleOAuth,
        base: &str,
    ) -> Result<(Arc<GoogleCalendar>, Arc<GoogleCalendarSource>)> {
        let mut readers = self.readers.lock().await;
        if let Some(reader) = readers.get(&id) {
            return Ok((reader.session.client.clone(), reader.source.clone()));
        }
        let secrets = self.secrets()?;
        // A grant of another client is missing: Google refuses it.
        let token = grants::load(
            secrets.as_ref(),
            id,
            SecretKind::CalendarRefreshToken,
            oauth.client_id(),
        )
        .await?
        .ok_or_else(|| Error::Auth("Connect Google Calendar again.".into()))?;
        let tokens = GoogleTokens::new(oauth, token).saving_calendar_to(secrets, id);
        let reader = ReadSession::new(tokens, base, self.limiter(id), address)?;
        let handles = (reader.session.client.clone(), reader.source.clone());
        readers.insert(id, reader);
        Ok(handles)
    }

    /// The Account's write source. `Error::Auth` when it has no event write permission yet.
    pub async fn writer(
        &self,
        id: AccountId,
        address: &str,
        oauth: GoogleOAuth,
        base: &str,
    ) -> Result<Arc<dyn CalendarSource>> {
        let (lookup, _) = self.reader(id, address, oauth.clone(), base).await?;
        let secrets = self.secrets()?;
        let mut writers = self.writers.lock().await;
        if let std::collections::hash_map::Entry::Vacant(entry) = writers.entry(id) {
            let token = grants::load(
                secrets.as_ref(),
                id,
                SecretKind::CalendarWriteRefreshToken,
                oauth.client_id(),
            )
            .await?
            .ok_or_else(|| Error::Auth("Allow Hyperbox to save calendar events.".into()))?;
            let tokens = GoogleTokens::new(oauth, token).saving_calendar_writes_to(secrets, id);
            entry.insert(CalendarSession::new(tokens, base, self.limiter(id))?);
        }
        let client = writers[&id].client.clone();
        Ok(Arc::new(GoogleCalendarSource::new(client, lookup, address)))
    }

    async fn read_source(&self, id: AccountId, address: &str) -> Result<Arc<GoogleCalendarSource>> {
        // An open session needs no client setup; only a new one reads it.
        if let Some(reader) = self.readers.lock().await.get(&id) {
            return Ok(reader.source.clone());
        }
        Ok(self.reader(id, address, self.oauth()?, BASE_URL).await?.1)
    }

    /// Holds the read sessions; see [`Readers`].
    pub async fn lock_readers(&self) -> Readers<'_> {
        Readers {
            calendars: self,
            sessions: self.readers.lock().await,
        }
    }

    /// Holds the write sessions; see [`Writers`].
    pub async fn lock_writers(&self) -> Writers<'_> {
        Writers {
            calendars: self,
            sessions: self.writers.lock().await,
        }
    }

    pub(crate) async fn forget(&self, id: AccountId) {
        self.lock_readers().await.retire(id).await;
        self.lock_writers().await.retire(id).await;
        lock(&self.limiters).remove(&id);
    }

    fn limiter(&self, id: AccountId) -> Arc<RequestLimiter> {
        lock(&self.limiters)
            .entry(id)
            .or_insert_with(RequestLimiter::new)
            .clone()
    }
}

/// One Account's Google Calendar as the engine sees it: reads with the read grant, changes
/// with the event write grant. Each call takes the current session, so a new sign-in counts at
/// once.
struct AccountCalendar {
    calendars: Arc<GoogleCalendars>,
    id: AccountId,
    address: String,
}

impl AccountCalendar {
    /// The write session. A failure to open it (a locked keyring, the client setup) never
    /// reached Google: it is `Storage`, so the engine keeps the change and tries again.
    async fn writer(&self) -> Result<Arc<dyn CalendarSource>> {
        let writer = match self.calendars.oauth() {
            Ok(oauth) => {
                self.calendars
                    .writer(self.id, &self.address, oauth, BASE_URL)
                    .await
            }
            Err(e) => Err(e),
        };
        writer.map_err(|e| match e {
            Error::Auth(_) => e,
            local => Error::Storage(format!("the calendar session did not open: {local}")),
        })
    }
}

impl CalendarSource for AccountCalendar {
    fn capabilities(&self) -> CalendarCapabilities {
        capabilities()
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async move {
            let source = self.calendars.read_source(self.id, &self.address).await?;
            source.calendars().await
        })
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(async move {
            let source = self.calendars.read_source(self.id, &self.address).await?;
            source.changes(calendar, window, cursor).await
        })
    }

    fn put<'a>(
        &'a self,
        calendar: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let writer = self.writer().await?;
            writer.put(calendar, object, previous, request).await
        })
    }

    fn delete<'a>(
        &'a self,
        calendar: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move { self.writer().await?.delete(calendar, uid, revision).await })
    }

    fn respond<'a>(
        &'a self,
        calendar: &'a str,
        key: &'a ItemKey,
        answer: Rsvp,
        notify: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            let writer = self.writer().await?;
            writer.respond(calendar, key, answer, notify).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_and_writer_of_an_account_share_one_limiter() {
        let calendars = GoogleCalendars::default();
        let reader = calendars.limiter(AccountId(1));
        assert!(Arc::ptr_eq(&reader, &calendars.limiter(AccountId(1))));
        assert!(!Arc::ptr_eq(&reader, &calendars.limiter(AccountId(2))));
    }
}
