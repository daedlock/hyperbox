//! [`FakeGraph`] as the calendar suite's fixture (`calendar_suite!`): a Microsoft account whose
//! default calendar `cal-main` the cases use, read by the real `CalendarSource for Graph` through
//! `/me/calendarView/delta`.

use std::sync::Arc;

use hyperbox_core::contract::calendar::CalendarSource;
use hyperbox_core::contract::model::{Account, ProfileId};
use hyperbox_graph::Graph;
use tokio::sync::Notify;

use crate::caldav_calendar::ReadOnly;
use crate::calendar_suite::{CalendarFixture, Read};
use crate::gmail::FakeToken;
use crate::graph::{FakeGraph, ORGANIZER, TOKEN, single};

/// The calendar the cases use: the mailbox's default calendar.
pub const MAIN: &str = "cal-main";

pub struct GraphFixture {
    pub fake: FakeGraph,
    /// The engine gets the source itself, which writes (P-20d), not [`ReadOnly`].
    writes: bool,
}

impl GraphFixture {
    pub async fn start() -> Self {
        Self {
            fake: FakeGraph::start().await,
            writes: false,
        }
    }

    /// The engine sends the queued changes to the fake.
    pub fn writing(mut self) -> Self {
        self.writes = true;
        self
    }

    /// The source as the app will build it (P-20c), on the fake.
    pub fn graph(&self) -> Graph {
        Graph::routed(FakeToken::new(TOKEN), &self.fake.uri())
            .unwrap()
            .with_address(ORGANIZER)
    }
}

/// `YYYY-MM-DDTHH:MM:SS` in UTC, as [`single`] takes it.
fn at(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .expect("a time in range")
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

impl CalendarFixture for GraphFixture {
    fn account(&self) -> Account {
        let mut account = crate::engine::imap_account();
        account.address = ORGANIZER.into();
        account.profile = ProfileId::Microsoft;
        account
    }

    fn source(&self) -> Arc<dyn CalendarSource> {
        match self.writes {
            true => Arc::new(self.graph()),
            false => Arc::new(ReadOnly(self.graph())),
        }
    }

    fn calendar(&self) -> String {
        MAIN.into()
    }

    fn windowed(&self) -> bool {
        true
    }

    fn put(&self, uid: &str, title: &str, start_ms: i64) {
        self.fake.put(
            MAIN,
            single(uid, title, &at(start_ms), &at(start_ms + 3_600_000)),
        );
    }

    fn delete(&self, uid: &str) {
        self.fake.delete(uid);
    }

    fn page_size(&self, n: usize) {
        self.fake.state().max_page = Some(n);
    }

    fn fail_after(&self, reads: usize, times: usize) {
        self.fake.state().fail = Some((reads, times));
    }

    fn cut_after(&self, reads: usize) -> Arc<Notify> {
        let notify = Arc::new(Notify::new());
        self.fake.state().cut = Some((reads, Arc::clone(&notify)));
        notify
    }

    fn expire_cursors(&self) {
        self.fake.expire_delta_links();
    }

    fn reads(&self) -> Vec<Read> {
        self.fake.state().reads.clone()
    }
}
