//! The calendar conformance suite on the Google Calendar adapter and [`FakeGoogle`].
use hyperbox_conformance::google_calendar::FakeGoogle;

hyperbox_conformance::calendar_suite!(FakeGoogle::start);
