//! Hyperbox Booking (`product/journeys/booking.md`): people book meetings from the host's
//! calendars through a link. The booking service holds copies of the calendar access and makes
//! the bookings; the desktop app manages everything through the service's Desktop API
//! (`services/booking/API.md`). No Qt.
//!
//! - [`Client`]: one method per call of the Desktop API, errors as the core contract's kinds.
//! - [`wire`]: one request and its answer; over HTTPS ([`wire::HttpWire`]) or in memory.
//! - [`DemoService`]: an in-memory service for the demo, the captures and tests.
//! - [`Local`]: the local copy (event types, schedules, bookings) and its queue of edits, so the
//!   screens show offline and edits wait for the network.

mod client;
pub mod demo;
mod error;
pub mod local;
pub mod model;
pub mod wire;

pub use client::Client;
pub use demo::DemoService;
pub use error::{Failure, Result, UNREACHABLE};
pub use local::{Edit, Local};
