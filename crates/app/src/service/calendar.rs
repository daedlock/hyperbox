//! Google Calendar is opened on demand, independent of each account's mail transport. The
//! engine syncs each account's calendar window and sends its queued changes through the source
//! that `hyperbox-backends` makes (contract v12b); the sign-in and the week refresh here share its
//! sessions. A week outside the engine's window reads through the same `Backends::calendar`
//! for every provider (Google, CalDAV, Graph).
use super::{SIGN_IN_TIMEOUT, Service};
use hyperbox_auth::{
    Endpoints, GoogleClient, GoogleOAuth, GoogleTokens, Grant, SecretKind, SignInFailure, grants,
};
use hyperbox_core::contract::calendar::{
    CalendarCursor, CalendarInfo, CalendarRange, CalendarSource, CalendarUpdate,
};
use hyperbox_core::contract::{
    Error, Result,
    model::{Account, AccountId, ProfileId, ServiceConfig},
};
use hyperbox_gmail::calendar::BASE_URL;
use hyperbox_store::calendar::FailedCalendar;
use jiff::{ToSpan, civil::Date, tz::TimeZone};
use std::collections::HashSet;
use std::fmt;
use tokio::sync::oneshot;

/// How a refresh ended when it did not fail as a whole.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refresh {
    /// The week is saved. `failed` names the calendars that could not be read this time (they
    /// keep their saved events).
    Synced { failed: Vec<String> },
    /// A newer refresh or a local save finished first. Nothing changed; nothing to report.
    Superseded,
}

/// Why a Google calendar consent did not connect the calendar.
#[derive(Debug)]
pub(crate) enum ConsentError {
    /// The person chose `got` on Google's page; the account is `expected`. Only a new consent
    /// with the other account fixes it: nothing tries again on its own (the contract's `Auth`).
    WrongAccount {
        expected: String,
        got: String,
    },
    Failed(Error),
}

impl From<Error> for ConsentError {
    fn from(e: Error) -> Self {
        ConsentError::Failed(e)
    }
}

impl ConsentError {
    /// What happened and the next step, for the person.
    pub(crate) fn text(&self) -> String {
        match self {
            ConsentError::WrongAccount { expected, got } => {
                format!("You chose {got}. On the Google page, choose {expected}.")
            }
            ConsentError::Failed(e) => e.to_string(),
        }
    }
}

/// For logs: no address.
impl fmt::Display for ConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConsentError::WrongAccount { .. } => f.write_str("Google gave a different account"),
            ConsentError::Failed(e) => e.fmt(f),
        }
    }
}

/// Errors that hold for every calendar of the account: stop the whole refresh.
fn account_wide(error: &Error) -> bool {
    matches!(
        error,
        Error::Auth(_)
            | Error::Offline(_)
            | Error::Server {
                retry_after: Some(_),
                ..
            }
    )
}

/// A Google account can connect its Google calendar: with a Google sign-in, or with an app
/// password on Gmail.
pub(crate) fn supports_google(account: &Account) -> bool {
    account.profile == ProfileId::Google
}

pub(crate) fn connected(account: &Account) -> bool {
    account.calendar.is_some()
}

/// The Account cannot have a calendar in Hyperbox. Native Proton accounts bring Proton
/// Calendar with their mail session, so only a Proton Bridge account (IMAP) is calendarless.
/// A Microsoft Account is never one: the Microsoft sign-in brings its calendar (Graph), and
/// one from before that has no calendar that a step here could turn on.
pub(crate) fn calendarless(account: &Account) -> bool {
    !connected(account)
        && !supports_google(account)
        && !super::caldav::can_connect(account)
        && !matches!(
            account.mail.backend,
            hyperbox_core::contract::model::MailBackend::Proton
        )
        && hyperbox_providers::of_account(account).calendar.is_none()
}

pub(crate) fn valid_guests(guests: &[String]) -> Result<()> {
    if guests
        .iter()
        .all(|email| crate::compose::valid_address(email.trim()))
    {
        return Ok(());
    }
    Err(Error::Invalid(
        "Enter a valid email address for each guest.".into(),
    ))
}

pub(super) fn oauth() -> Result<GoogleOAuth> {
    GoogleOAuth::new(GoogleClient::from_config()?, Endpoints::google())
}

fn week(start: &str) -> Result<CalendarRange> {
    let invalid = |_| Error::Invalid("This week is outside the supported date range.".into());
    let first: Date = start.parse().map_err(invalid)?;
    let end = first.checked_add(7.days()).map_err(invalid)?;
    let zone = TimeZone::system();
    let midnight = |day: Date| {
        zone.to_timestamp(day.at(0, 0, 0, 0))
            .map(|ts| ts.as_millisecond())
            .map_err(invalid)
    };
    Ok(CalendarRange {
        start_ms: midnight(first)?,
        end_ms: midnight(end)?,
        start_date: start.into(),
        end_date: end.to_string(),
    })
}

impl Service {
    pub(crate) async fn authorize_calendar(
        &self,
        id: AccountId,
        browser: impl FnOnce(&str),
        cancelled: oneshot::Receiver<()>,
    ) -> std::result::Result<bool, ConsentError> {
        if !self.desktop_enabled() {
            return Err(Error::Offline(
                "Calendar connections are unavailable in this mode.".into(),
            )
            .into());
        }
        self.authorize_calendar_with(id, browser, cancelled, oauth()?, BASE_URL)
            .await
    }

    async fn authorize_calendar_with(
        &self,
        id: AccountId,
        browser: impl FnOnce(&str),
        mut cancelled: oneshot::Receiver<()>,
        oauth: GoogleOAuth,
        base_url: &str,
    ) -> std::result::Result<bool, ConsentError> {
        let account = self.account(id).filter(supports_google).ok_or_else(|| {
            Error::Invalid("Select a Google account to connect its calendar.".into())
        })?;
        let secrets = self
            .secrets
            .as_ref()
            .ok_or_else(|| Error::Invalid("Calendar connection unavailable.".into()))?
            .clone();
        let Some(grant) = self
            .calendar_consent(&oauth, &account.address, false, browser, &mut cancelled)
            .await?
        else {
            return Ok(false);
        };
        let _change = tokio::select! {
            biased;
            _ = &mut cancelled => return Ok(false),
            lock = self.account_changes.lock() => lock,
        };
        let mut account = self
            .account(id)
            .ok_or_else(|| Error::NotFound("This account was removed.".into()))?;
        let mut readers = self.backends.calendars().lock_readers().await;
        if !matches!(
            cancelled.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ) {
            return Ok(false);
        }
        readers.retire(id).await;
        grants::keep(
            secrets.as_ref(),
            id,
            SecretKind::CalendarRefreshToken,
            grant.refresh_token(),
            oauth.client_id(),
        )
        .await?;
        let tokens = GoogleTokens::from_grant(oauth, grant).saving_calendar_to(secrets, id);
        let session = readers.open(id, tokens, base_url, &account.address)?;
        account.calendar = Some(ServiceConfig::google_calendar());
        let source = self.backends.calendar(&account);
        self.save_accounts(vec![account]).await?;
        readers.insert(id, session);
        drop(readers);
        // The account's calendar loop starts (or starts again) with this grant.
        if let Err(e) = self.engine.set_calendar_source(id, source) {
            log::warn!("the calendar does not sync until the next start: {e}");
        }
        Ok(true)
    }

    async fn calendar_consent(
        &self,
        oauth: &GoogleOAuth,
        address: &str,
        write: bool,
        browser: impl FnOnce(&str),
        cancelled: &mut oneshot::Receiver<()>,
    ) -> std::result::Result<Option<Grant>, ConsentError> {
        let authorize = async {
            self.keyring_ready().await?;
            let sign_in = if write {
                oauth.sign_in_for_calendar_events(address).await?
            } else {
                oauth.sign_in_for_calendar(address).await?
            };
            browser(sign_in.url());
            sign_in.finish().await.map_err(|e| match e {
                SignInFailure::Refused(reason) if reason.contains("access_denied") => {
                    Error::Auth("Calendar access was declined.".into()).into()
                }
                SignInFailure::WrongAccount { expected, got } => {
                    ConsentError::WrongAccount { expected, got }
                }
                other => Error::from(other).into(),
            })
        };
        tokio::select! {
            biased;
            _ = cancelled => Ok(None),
            result = tokio::time::timeout(SIGN_IN_TIMEOUT, authorize) => result
                .map_err(|_| Error::Invalid("Google sign-in timed out. Try connecting again.".into()))?.map(Some),
        }
    }

    /// Asks Google for the event write permission (the browser opens) and keeps the grant.
    /// `Ok(false)` when the person cancelled.
    pub(crate) async fn authorize_calendar_writes(
        &self,
        id: AccountId,
        browser: impl FnOnce(&str),
        cancelled: oneshot::Receiver<()>,
    ) -> std::result::Result<bool, ConsentError> {
        if !self.desktop_enabled() {
            return Err(Error::Offline(
                "Calendar connections are unavailable in this mode.".into(),
            )
            .into());
        }
        self.authorize_calendar_writes_with(id, browser, cancelled, oauth()?, BASE_URL)
            .await
    }

    async fn authorize_calendar_writes_with(
        &self,
        id: AccountId,
        browser: impl FnOnce(&str),
        mut cancelled: oneshot::Receiver<()>,
        oauth: GoogleOAuth,
        base: &str,
    ) -> std::result::Result<bool, ConsentError> {
        let account = self.account(id).filter(connected).ok_or_else(|| {
            Error::Invalid("Connect Google Calendar before saving events.".into())
        })?;
        let secrets = self
            .secrets
            .as_ref()
            .ok_or_else(|| Error::Invalid("Calendar connection unavailable.".into()))?
            .clone();
        let Some(grant) = self
            .calendar_consent(&oauth, &account.address, true, browser, &mut cancelled)
            .await?
        else {
            return Ok(false);
        };
        let _change = self.account_changes.lock().await;
        if !self.account(id).is_some_and(|account| connected(&account)) {
            return Err(Error::NotFound("This account was removed.".into()).into());
        }
        let mut writers = self.backends.calendars().lock_writers().await;
        if cancelled.try_recv() != Err(oneshot::error::TryRecvError::Empty) {
            return Ok(false);
        }
        writers.retire(id).await;
        grants::keep(
            secrets.as_ref(),
            id,
            SecretKind::CalendarWriteRefreshToken,
            grant.refresh_token(),
            oauth.client_id(),
        )
        .await?;
        let tokens = GoogleTokens::from_grant(oauth, grant).saving_calendar_writes_to(secrets, id);
        writers.open(id, tokens, base)?;
        drop(writers);
        // The account's queued changes wait for this sign-in.
        self.engine.sync_calendar(id);
        Ok(true)
    }

    pub(crate) async fn refresh_calendar(&self, id: AccountId, start: &str) -> Result<Refresh> {
        if !self.desktop_enabled() {
            return Err(Error::Offline("Calendar sync is offline.".into()));
        }
        self.refresh_week(id, start).await
    }

    /// The week through the account's calendar provider (docs/adr/0016 D5). A Graph or CalDAV
    /// read gets a source of its own, so it never changes what the engine's source remembers of
    /// series; Google's shared read session keeps only the calendar list.
    async fn refresh_week(&self, id: AccountId, start: &str) -> Result<Refresh> {
        let source = self
            .account(id)
            .filter(connected)
            .and_then(|account| self.backends.calendar(&account))
            .ok_or_else(|| Error::Invalid("Connect this calendar first.".into()))?;
        self.refresh_calendar_with(id, start, source.as_ref()).await
    }

    /// Reads a week outside the engine's window (contract v15): a snapshot of the week for each
    /// calendar, which keeps the window's cursors. One calendar that cannot be read does not
    /// stop the others: it keeps its saved events and is named in the result. Only errors that
    /// hold for the whole account stop the refresh, and so does a refresh in which every
    /// calendar failed.
    async fn refresh_calendar_with(
        &self,
        id: AccountId,
        start: &str,
        source: &dyn CalendarSource,
    ) -> Result<Refresh> {
        let range = week(start)?;
        let sync = self
            .calendar_write(move |store| store.begin_calendar_sync(id, range))
            .await?;
        let calendars = source.calendars().await?;
        let mut snapshots = Vec::with_capacity(calendars.len());
        let mut failed = Vec::new();
        let mut first_error = None;
        for (i, remote) in calendars.into_iter().enumerate() {
            let shade = if remote.primary { 1 } else { 2 + (i % 2) as u8 };
            let update = CalendarUpdate::new(remote, shade);
            match read_week(source, update, sync.range()).await {
                Ok(update) => snapshots.push(update),
                Err((error, _)) if account_wide(&error) => return Err(error),
                Err((error, remote)) => {
                    log::warn!("a calendar was not refreshed: {error}");
                    first_error.get_or_insert(error);
                    failed.push((
                        remote.name,
                        FailedCalendar {
                            remote_id: remote.remote_id,
                            cursor_expired: false,
                        },
                    ));
                }
            }
        }
        // A calendar's name can be an address: the line has the count only.
        let skipped: Vec<usize> = snapshots
            .iter()
            .map(|u| u.skipped)
            .filter(|&n| n > 0)
            .collect();
        let all_failed = snapshots.is_empty() && !failed.is_empty();
        let (names, failed): (Vec<_>, Vec<_>) = failed.into_iter().unzip();
        let applied = self
            .calendar_write(move |store| store.apply_calendar_refresh(&sync, &snapshots, &failed))
            .await?;
        if !applied {
            return Ok(Refresh::Superseded);
        }
        for count in skipped {
            log::warn!("skipped {count} unreadable events in a calendar");
        }
        match first_error {
            Some(error) if all_failed => Err(error),
            _ => Ok(Refresh::Synced { failed: names }),
        }
    }
}

/// Every page of a snapshot of `week` for one calendar. The pages carry no cursor to keep:
/// the stored cursor belongs to the engine's window. On a failure, the calendar's listing.
async fn read_week(
    source: &dyn CalendarSource,
    mut update: CalendarUpdate,
    week: &CalendarRange,
) -> std::result::Result<CalendarUpdate, (Error, Box<CalendarInfo>)> {
    let mut cursor: Option<CalendarCursor> = None;
    let mut seen = HashSet::new();
    loop {
        let page = match source
            .changes(&update.info.remote_id, week, cursor.as_ref())
            .await
        {
            Ok(page) if page.more && !seen.insert(page.cursor.clone()) => {
                return Err((
                    Error::Rejected("Repeated calendar page".into()),
                    Box::new(update.info),
                ));
            }
            Ok(page) => page,
            Err(error) => return Err((error, Box::new(update.info))),
        };
        let next = page.more.then(|| page.cursor.clone());
        update.add(page);
        match next {
            Some(next) => cursor = Some(next),
            None => {
                update.cursor = None;
                return Ok(update);
            }
        }
    }
}

#[cfg(test)]
mod tests;
