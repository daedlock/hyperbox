//! [`CalDav`] as the engine's calendar source: the calendar list (P-17b), the read (P-17d,
//! `read.rs`), the writes of whole objects (P-18a, `change.rs`) and a guest's answer (P-18b,
//! `respond.rs`). Each calendar list and each write first asks who sends the invitations and
//! answers, until the server answers (`scheduling.rs`): `capabilities` gives it from then on,
//! `None` before. So the first list after an app start teaches it, and a queued change that
//! needs it does not wait for another write.

use std::time::Duration;

use hyperbox_core::contract::calendar::{
    CalendarCapabilities, CalendarCursor, CalendarInfo, CalendarObject, CalendarPage,
    CalendarRange, CalendarSource, ItemKey, Rsvp, WriteResult,
};
use hyperbox_core::contract::{BoxFuture, Result};

use crate::{CalDav, Calendar};

/// How often the engine lists the calendars when nothing wakes it.
const POLL: Duration = Duration::from_secs(300);

impl CalendarSource for CalDav {
    fn capabilities(&self) -> CalendarCapabilities {
        CalendarCapabilities {
            scheduling: self.known_scheduling(),
            conferences: Vec::new(),
            poll: POLL,
            writes: true,
        }
    }

    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>> {
        Box::pin(async move {
            let calendars = CalDav::calendars(self).await?;
            // The list is good without it: a failed question stays unknown, and a write asks
            // again.
            let _ = self.schedules().await;
            Ok(calendars.into_iter().map(info).collect())
        })
    }

    fn changes<'a>(
        &'a self,
        calendar: &'a str,
        window: &'a CalendarRange,
        cursor: Option<&'a CalendarCursor>,
    ) -> BoxFuture<'a, Result<CalendarPage>> {
        Box::pin(self.read(calendar, window, cursor))
    }

    fn put<'a>(
        &'a self,
        calendar: &'a str,
        object: &'a CalendarObject,
        previous: Option<&'a CalendarObject>,
        _request: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            self.schedules().await?;
            self.put_object(calendar, object, previous).await
        })
    }

    fn delete<'a>(
        &'a self,
        calendar: &'a str,
        uid: &'a str,
        revision: &'a str,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            self.schedules().await?;
            self.delete_object(calendar, uid, revision).await
        })
    }

    fn respond<'a>(
        &'a self,
        calendar: &'a str,
        key: &'a ItemKey,
        answer: Rsvp,
        _notify: bool,
    ) -> BoxFuture<'a, Result<WriteResult>> {
        Box::pin(async move {
            self.schedules().await?;
            self.respond_to(calendar, key, answer).await
        })
    }
}

/// CalDAV names no primary calendar and no time zone here.
fn info(calendar: Calendar) -> CalendarInfo {
    CalendarInfo {
        remote_id: calendar.href,
        name: calendar.name,
        primary: false,
        writable: calendar.writable,
        color: calendar.color,
        timezone: None,
    }
}
