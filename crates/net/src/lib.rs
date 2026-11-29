//! Hyperbox shared transport (docs/adr/0016 D1): what every backend client of one account shares.
//!
//! - [`Http`]: the one reqwest client (rustls, same-origin redirects, timeouts) and the answer
//!   path: a busy answer, seen by the backend's [`ResponseHook`], holds every lane of the
//!   account's limiter.
//! - [`Limiter`]: a token bucket with three lanes for a provider's per-account quota. The caller
//!   gives the cost of each request from its provider's table.
//! - [`Backoff`]: the wait between tries after `Offline` and `Server` errors.
//! - [`Gate`]: holds every runner of an account while one of them refreshes a token or sleeps
//!   on a throttle.

mod backoff;
#[cfg(feature = "fake")]
pub mod fake;
mod gate;
pub mod http;
mod limiter;

pub use backoff::Backoff;
pub use gate::{Gate, Hold, Pass};
pub use http::{Answer, ErrorStatusHook, Http, Received, ResponseHook, Transport};
pub use limiter::{Budget, Lane, Limiter};
