//! [`FakeCalDav`] as the calendar suite's fixture (`calendar_suite!`): a Fastmail account whose
//! "personal" calendar the cases use, read by the real `CalendarSource for CalDav` with the
//! Cyrus quirk that discovery gives Fastmail. The iCloud and old Nextcloud layouts carry the
//! quirks discovery gives them.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, MutexGuard};

use hyperbox_caldav::{CalDav, Quirks};
use hyperbox_core::contract::calendar::{
    CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarObject, CalendarPage,
    CalendarRange, CalendarSource, ItemKey, Rsvp, WriteResult,
};
use hyperbox_core::contract::model::{Account, Endpoint, MailBackend, ProfileId};
use hyperbox_core::contract::{BoxFuture, Error, Result};
use reqwest::Url;
use tokio::sync::Notify;

use crate::caldav::{Collection, DavState, FakeCalDav, credentials};
use crate::calendar_suite::{CalendarFixture, Read};

pub const USER: &str = "lina@fastmail.com";
pub const HOST: &str = "caldav.fastmail.com";
pub const HOME: &str = "https://caldav.fastmail.com/dav/calendars/user/lina@fastmail.com/";
/// The calendar the cases use.
pub const PERSONAL: &str = "/dav/calendars/user/lina@fastmail.com/personal/";

pub struct CalDavFixture {
    pub fake: Arc<FakeCalDav>,
    pub quirks: Quirks,
    host: &'static str,
    page_size: AtomicUsize,
    /// The engine gets the source itself, which writes (P-18a), not [`ReadOnly`].
    writes: bool,
    /// The account's address: [`USER`], or an alias of it.
    address: &'static str,
    /// The account's provider profile: Fastmail, or another one for its receiving server.
    profile: ProfileId,
}

impl CalDavFixture {
    pub async fn fastmail() -> Self {
        Self {
            fake: Arc::new(FakeCalDav::fastmail(USER).await),
            quirks: Quirks {
                multiget_omits_missing: true,
                ..Quirks::default()
            },
            host: HOST,
            page_size: AtomicUsize::new(100),
            writes: false,
            address: USER,
            profile: ProfileId::Fastmail,
        }
    }

    /// The account on the iCloud layout: one GET at a time, an auth error for a gone object.
    pub async fn icloud() -> Self {
        Self {
            fake: Arc::new(FakeCalDav::icloud(USER).await),
            quirks: Quirks {
                one_get_at_a_time: true,
                auth_error_for_missing: true,
                ..Quirks::default()
            },
            host: "p34-caldav.icloud.com",
            page_size: AtomicUsize::new(100),
            writes: false,
            address: USER,
            profile: ProfileId::Fastmail,
        }
    }

    /// The account on an old Nextcloud, which discovery flags as one that may miss deletions.
    pub async fn nextcloud() -> Self {
        Self {
            fake: Arc::new(FakeCalDav::nextcloud(USER).await),
            quirks: Quirks {
                may_miss_deletions: true,
                ..Quirks::default()
            },
            host: "cloud.example.com",
            page_size: AtomicUsize::new(100),
            writes: false,
            address: USER,
            profile: ProfileId::Fastmail,
        }
    }

    /// The engine sends its changes to the fake.
    pub fn writing(mut self) -> Self {
        self.writes = true;
        self
    }

    /// The account's address is `address`, not the user name it signs in with (an alias).
    pub fn with_address(mut self, address: &'static str) -> Self {
        self.address = address;
        self
    }

    /// The account is on `profile`: its documented receiving server (`authserv_id`) vouches
    /// for senders (HB-199).
    pub fn with_profile(mut self, profile: ProfileId) -> Self {
        self.profile = profile;
        self
    }

    /// The host that serves the home.
    pub fn host(&self) -> &'static str {
        self.host
    }

    fn home(&self) -> Url {
        let state = self.state();
        let path = state.home.as_deref().expect("the host serves the home");
        Url::parse(&format!("https://{}{path}", self.host())).unwrap()
    }

    pub fn state(&self) -> MutexGuard<'_, DavState> {
        self.fake.state(self.host())
    }

    /// Changes the calendar the cases use.
    pub fn personal<R>(&self, f: impl FnOnce(&mut Collection) -> R) -> R {
        self.fake.edit(self.host(), "personal/", f)
    }

    /// The source as the app builds it, writes aside (see [`ReadOnly`]).
    pub fn caldav(&self) -> CalDav {
        CalDav::new(
            self.fake.clone(),
            credentials(USER),
            self.home(),
            self.quirks,
        )
        .unwrap()
        .with_page_size(self.page_size.load(Ordering::SeqCst))
        .with_address(self.address)
    }
}

impl CalendarFixture for CalDavFixture {
    fn account(&self) -> Account {
        let mut account = crate::engine::imap_account();
        account.address = self.address.into();
        account.profile = self.profile;
        account.mail.backend = MailBackend::Imap(Endpoint {
            host: "imap.fastmail.com".into(),
            port: 993,
            security: hyperbox_core::contract::model::Security::Tls,
            user: USER.into(),
        });
        account
    }

    fn source(&self) -> Arc<dyn CalendarSource> {
        match self.writes {
            true => Arc::new(self.caldav()),
            false => Arc::new(ReadOnly(self.caldav())),
        }
    }

    fn calendar(&self) -> String {
        let home = self.home();
        format!("{}personal/", home.path())
    }

    fn windowed(&self) -> bool {
        true
    }

    fn put(&self, uid: &str, title: &str, start_ms: i64) {
        self.personal(|c| c.put_event(uid, title, start_ms));
    }

    fn delete(&self, uid: &str) {
        self.personal(|c| c.delete(&format!("{uid}.ics")));
    }

    fn page_size(&self, n: usize) {
        self.page_size.store(n, Ordering::SeqCst);
    }

    fn fail_after(&self, reads: usize, times: usize) {
        self.personal(|c| c.fail = Some((reads, times)));
    }

    fn cut_after(&self, reads: usize) -> Arc<Notify> {
        let notify = Arc::new(Notify::new());
        self.personal(|c| c.cut = Some((reads, Arc::clone(&notify))));
        notify
    }

    fn expire_cursors(&self) {
        self.personal(Collection::expire_tokens);
    }

    fn reads(&self) -> Vec<Read> {
        self.personal(|c| c.reads.clone())
    }
}

/// A source with the suite's write answers: the suite's fakes answer a write with a retry, so
/// a queued change stays while a case reads (Graph writes come in P-20d). This wrapper does the
/// same for a source that writes; the CalDAV write cases use the source itself.
pub struct ReadOnly<S>(pub S);

fn retry() -> Error {
    Error::Server {
        message: "The fake takes no changes.".into(),
        retry_after: None,
    }
}

impl<S: CalendarSource> CalendarSource for ReadOnly<S> {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarSource::capabilities(&self.0)
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        CalendarSource::calendars(&self.0)
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        CalendarSource::changes(&self.0, calendar, window, cursor)
    }

    fn respond<'a>(
        &'a self,
        _: &'a str,
        _: &'a ItemKey,
        _: Rsvp,
        _: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async { Err(retry()) })
    }

    fn put<'a>(
        &'a self,
        _: &'a str,
        _: &'a CalendarObject,
        _: Option<&'a CalendarObject>,
        _: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async { Err(retry()) })
    }

    fn delete<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async { Err(retry()) })
    }
}
