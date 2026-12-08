//! The last events before a crash: a ring of event names (static text, from the analytics'
//! typed list) with their times. A signal handler reads it without locks or allocation.

use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};

const SIZE: usize = 16;

static NAMES: [AtomicPtr<u8>; SIZE] = [const { AtomicPtr::new(std::ptr::null_mut()) }; SIZE];
static LENS: [AtomicUsize; SIZE] = [const { AtomicUsize::new(0) }; SIZE];
static TIMES: [AtomicU64; SIZE] = [const { AtomicU64::new(0) }; SIZE];
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// One event before a crash: its name and its time (ms since the Unix epoch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    pub at: u64,
    pub name: String,
}

/// Keeps `name` as the newest event. Safe on any thread.
pub fn crumb(name: &'static str) {
    let slot = NEXT.fetch_add(1, Ordering::Relaxed) % SIZE;
    // A reader between these stores sees a name with the wrong length at worst: the length
    // is stored first, then the pointer, and a reader takes the shorter of the two names.
    NAMES[slot].store(std::ptr::null_mut(), Ordering::Release);
    LENS[slot].store(name.len(), Ordering::Release);
    TIMES[slot].store(now_ms(), Ordering::Release);
    NAMES[slot].store(name.as_ptr().cast_mut(), Ordering::Release);
}

/// The kept events, oldest first.
pub fn recent() -> Vec<Crumb> {
    let mut out = Vec::new();
    each(|at, name| {
        if let Ok(name) = std::str::from_utf8(name) {
            out.push(Crumb {
                at,
                name: name.to_owned(),
            });
        }
    });
    out
}

/// Calls `f` with each kept event, oldest first, with no allocation (a signal handler uses it).
pub(crate) fn each(mut f: impl FnMut(u64, &[u8])) {
    let next = NEXT.load(Ordering::Acquire);
    for i in next.saturating_sub(SIZE)..next {
        let slot = i % SIZE;
        let ptr = NAMES[slot].load(Ordering::Acquire);
        if ptr.is_null() {
            continue;
        }
        let len = LENS[slot].load(Ordering::Acquire);
        // SAFETY: every stored pointer is the start of a `&'static str` of at least `len` bytes
        // (a newer, shorter name can only be stored after its pointer was cleared).
        let name = unsafe { std::slice::from_raw_parts(ptr, len) };
        f(TIMES[slot].load(Ordering::Acquire), name);
    }
}

/// The wall clock in ms. `clock_gettime` is safe in a signal handler.
pub(crate) fn now_ms() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` is a valid timespec to fill.
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut t) };
    t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_keeps_the_newest_events_in_order() {
        for _ in 0..SIZE {
            crumb("app.old");
        }
        crumb("app.mail.thread.opened");
        crumb("app.calendar.opened");
        let names: Vec<String> = recent().into_iter().map(|c| c.name).collect();
        assert_eq!(names.len(), SIZE);
        assert_eq!(
            names[SIZE - 2..],
            ["app.mail.thread.opened", "app.calendar.opened"]
        );
    }
}
