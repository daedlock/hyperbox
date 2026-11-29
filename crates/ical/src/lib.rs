//! Hyperbox calendar data (ADR 0016 D1, D5): iCalendar parse and build with calcard, the
//! [`Event`] model of a VEVENT, the expansion of a series into occurrences, and the mapping of
//! every TZID to an IANA zone. Pure: no network, no store.
//!
//! ```text
//! bytes ──parse──▶ Parsed { objects: [Object { master, overrides }] } ──to_ics──▶ VCALENDAR
//!                                         │
//!                                         └─expand(master, overrides, window)──▶ [Occurrence]
//! ```

mod calendar;
mod event;
mod expand;
pub mod itip;
mod lines;
pub mod repeat;
pub mod scope;
mod time;
pub mod tz;

pub use calendar::{Object, ParseError, Parsed, parse};
pub use event::{Attendee, Event, PartStat, Person, Recurrence, Status};
pub use expand::{ExpandError, Expansion, Occurrence, expand, when_at};
pub use lines::recurrence_from_lines;
