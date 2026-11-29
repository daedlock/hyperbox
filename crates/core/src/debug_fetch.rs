//! `HYPERBOX_DEBUG_FETCH=1`: each body download writes its stages and their times to stderr
//! (HB-150). A line names a body by a short hash of its id, salted per run, so a log never
//! holds an id, a subject, an address, a token or a URL.

use std::fmt::{self, Display};
use std::hash::{BuildHasher, RandomState};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

struct Debug {
    salt: RandomState,
    start: Instant,
}

fn debug() -> Option<&'static Debug> {
    static DEBUG: OnceLock<Option<Debug>> = OnceLock::new();
    DEBUG
        .get_or_init(|| {
            (crate::env::var_os("HYPERBOX_DEBUG_FETCH").is_some_and(|v| v == "1")).then(|| Debug {
                salt: RandomState::new(),
                start: Instant::now(),
            })
        })
        .as_ref()
}

/// Whether the switch is on.
pub fn on() -> bool {
    debug().is_some()
}

/// A body's name in the log: 8 hex digits, the same for the same id during one run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tag(u32);

impl Tag {
    pub fn of(id: impl std::hash::Hash) -> Self {
        Self(debug().map_or(0, |d| d.salt.hash_one(id) as u32))
    }
}

impl Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}", self.0)
    }
}

/// Writes one stage: `what` took `took` (None for an event without a duration).
pub fn stage(tag: Tag, what: &str, took: Option<Duration>) {
    let Some(d) = debug() else { return };
    let at = d.start.elapsed().as_secs_f64() * 1000.0;
    match took {
        Some(took) => eprintln!(
            "hyperbox-fetch {at:>10.1} ms  {tag}  {what}: {:.1} ms",
            took.as_secs_f64() * 1000.0
        ),
        None => eprintln!("hyperbox-fetch {at:>10.1} ms  {tag}  {what}"),
    }
}
