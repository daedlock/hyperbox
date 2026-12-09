//! How the heap gives memory back to the system.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Large blocks get their own mapping, which goes back to the system when freed.
///
/// glibc raises its mmap threshold to 32 MiB after the first large free, and from then on puts
/// large blocks in the heap. Reading mail makes many short large strings (a page's HTML, its
/// `data:` URL, JSON for QML) on several threads; in the heap, their holes stayed: four minutes of
/// reading left about 220 MB free inside the heap that no trim could give back. 512 KiB keeps
/// those blocks out of it (82 MB free after the same reading) with the same frame times; 256 KiB
/// and lower made opening a thread miss frames, as every mid-size block then costs a mapping.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MMAP_THRESHOLD: libc::c_int = 512 * 1024;

/// How many heaps (arenas) glibc keeps for the threads.
///
/// glibc gives each thread that allocates its own arena, up to 8 per core: the store's blocking
/// threads, Chromium's (then) and Qt's made about 50, and the holes of their short blocks stayed
/// in each (190 MB after four minutes of reading, against 110 MB at the start). Two arenas held
/// 100 MB less after the same reading (2026-12-05). Not one: while the list scrolls, the GUI
/// thread makes rows and the render thread makes their nodes at the same time, and each block
/// that a thread's own cache (tcache, 7 blocks per size) cannot serve takes the arena's lock; with
/// one arena both threads wait on the same lock. One arena held only 2 to 7 MB less than two at
/// each rest of the real-mail soak (2026-12-09), and the first release with it felt less snappy
/// in the list (owner, 2026-12-09).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const ARENAS: libc::c_int = 2;

/// Sets the heap's thresholds (glibc only; other systems' allocators give memory back
/// themselves).
///
/// # Safety
/// Call it before any other thread starts.
pub unsafe fn configure_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: the caller promises that no other thread allocates yet.
    if unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, MMAP_THRESHOLD) } == 0 {
        log::warn!("the heap's mmap threshold could not be set");
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: as above.
    if unsafe { libc::mallopt(libc::M_ARENA_MAX, ARENAS) } == 0 {
        log::warn!("the heap's arena count could not be set");
    }
}

/// The heap gives its free memory back at idle at most this often. A trim takes 0 to 6 ms on
/// the GUI thread (a 600 MB heap after reading real mail), and between two trims the heap's
/// holes grow: 130 to 150 MB at each rest of the real-mail soak without it (2026-12-09).
/// Telegram Desktop (glibc, Qt) trims on the same schedule.
const TRIM_EVERY: Duration = Duration::from_secs(10);
/// After a burst (a sync done, the reader closed, the window hidden), the trim comes at the next
/// idle moment instead of on the schedule, but never twice in this time.
const BURST_GAP: Duration = Duration::from_secs(1);
/// How long every window is hidden before the pages and caches that do not show go
/// ([`release_caches`]). On Wayland a window on another workspace is not exposed, so this time
/// also runs while the person works elsewhere; the release then costs a new layout of the shelved
/// pages and a new decode of every icon and picture when they come back. At 30 s it ran 16 times
/// in 100 minutes of the owner's day (2026-12-09): the app came back cold every few minutes.
const HIDDEN_FOR: Duration = Duration::from_secs(5 * 60);

/// When the app gives memory back: a trim of the heap at idle moments, at most once per
/// [`TRIM_EVERY`] and soon after a burst, and the caches of pages that do not show when every
/// window was hidden for [`HIDDEN_FOR`]. The GUI thread asks [`Relief::due`] each time it goes
/// to sleep and, when it is, waits for a real idle moment (`cpp/memory.cpp`), then runs
/// [`Relief::idle`].
#[derive(Debug, Default)]
pub struct Relief {
    trimmed: Option<Instant>,
    burst: bool,
    hidden_since: Option<Instant>,
    released: bool,
}

/// What an idle moment does.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Drop the caches of pages that do not show ([`release_caches`]).
    pub release: bool,
    /// Give the heap's free memory back to the system.
    pub trim: bool,
}

impl Relief {
    pub const fn new() -> Self {
        Self {
            trimmed: None,
            burst: false,
            hidden_since: None,
            released: false,
        }
    }

    /// A burst of work ended: the next idle moment trims.
    pub fn burst(&mut self) {
        self.burst = true;
    }

    /// Whether the next idle moment has work.
    pub fn due(&self, now: Instant) -> bool {
        self.trim_due(now) || self.release_due(now)
    }

    /// An idle moment at `now`; `hidden`: no window shows.
    pub fn idle(&mut self, now: Instant, hidden: bool) -> Step {
        if !hidden {
            self.hidden_since = None;
            self.released = false;
        } else if self.hidden_since.is_none() {
            self.hidden_since = Some(now);
        }
        let release = self.release_due(now);
        let trim = release || self.trim_due(now);
        if release {
            self.released = true;
        }
        if trim {
            self.trimmed = Some(now);
            self.burst = false;
        }
        Step { release, trim }
    }

    fn trim_due(&self, now: Instant) -> bool {
        self.trimmed.is_none_or(|at| {
            let since = now.saturating_duration_since(at);
            since >= TRIM_EVERY || (self.burst && since >= BURST_GAP)
        })
    }

    fn release_due(&self, now: Instant) -> bool {
        !self.released
            && self
                .hidden_since
                .is_some_and(|at| now.saturating_duration_since(at) >= HIDDEN_FOR)
    }
}

static RELIEF: Mutex<Relief> = Mutex::new(Relief::new());

fn relief() -> std::sync::MutexGuard<'static, Relief> {
    RELIEF.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" {
    fn hyperbox_app_watch_idle();
    fn hyperbox_app_release_qt_caches();
}

/// Starts giving memory back at idle moments and on the system's memory pressure. Call after the
/// QGuiApplication exists, from the GUI thread.
pub fn start() {
    // SAFETY: the app object exists and this is the GUI thread.
    unsafe { hyperbox_app_watch_idle() };
    crate::platform::current().watch_memory_pressure(relieve);
}

/// A burst of work ended (a sync, the reader closed): its short blocks left holes in the heap,
/// and the next idle moment gives them back. From any thread.
pub fn after_burst() {
    relief().burst();
}

#[unsafe(no_mangle)]
extern "C" fn hyperbox_memory_burst() {
    after_burst();
}

/// Whether the GUI thread waits for an idle moment (`cpp/memory.cpp`, each time it goes to
/// sleep: an uncontended lock and a clock read).
#[unsafe(no_mangle)]
extern "C" fn hyperbox_memory_due() -> bool {
    relief().due(Instant::now())
}

/// A real idle moment on the GUI thread (`cpp/memory.cpp`); `hidden`: no window shows.
#[unsafe(no_mangle)]
extern "C" fn hyperbox_memory_idle(hidden: bool) {
    let step = relief().idle(Instant::now(), hidden);
    if step.release {
        log::info!("every window is hidden: the caches of pages that do not show go");
        release_caches();
    }
    if step.trim {
        trim();
    }
}

/// The system is short of memory (macOS): the caches go and the heap gives back all it can.
/// GUI thread.
extern "C" fn relieve() {
    log::info!("the system is short of memory: the caches go");
    release_caches();
    crate::platform::current().relieve_heap();
}

/// Drops what does not show: the pages on the shelf, the decoded images of every page whose
/// textures exist (`hyperbox_render`), Qt's pixmap cache and the windows' cached graphics
/// resources. GUI thread.
fn release_caches() {
    hyperbox_render::release_memory();
    // SAFETY: called on the GUI thread, with the app object alive.
    unsafe { hyperbox_app_release_qt_caches() };
}

fn trim() {
    let started = Instant::now();
    if crate::platform::current().trim_heap() {
        log::debug!(
            "heap trimmed in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    const TRIM: Step = Step {
        release: false,
        trim: true,
    };
    const NOTHING: Step = Step {
        release: false,
        trim: false,
    };

    #[test]
    fn the_heap_trims_at_most_once_per_ten_seconds() {
        let start = Instant::now();
        let mut relief = Relief::new();
        assert_eq!(
            relief.idle(start, false),
            TRIM,
            "the first idle moment trims"
        );
        for ms in [1, 500, 5_000, 9_999] {
            assert!(!relief.due(at(start, ms)), "{ms} ms later");
            assert_eq!(relief.idle(at(start, ms), false), NOTHING, "{ms} ms later");
        }
        assert!(relief.due(at(start, 10_000)));
        assert_eq!(relief.idle(at(start, 10_000), false), TRIM);
        assert_eq!(relief.idle(at(start, 15_000), false), NOTHING);
    }

    #[test]
    fn a_burst_trims_at_the_next_idle_moment() {
        let start = Instant::now();
        let mut relief = Relief::new();
        relief.idle(start, false);
        relief.burst();
        assert!(!relief.due(at(start, 500)), "never twice in a second");
        assert!(relief.due(at(start, 2_000)));
        assert_eq!(relief.idle(at(start, 2_000), false), TRIM);
        assert!(!relief.due(at(start, 4_000)), "the burst is done");
        // Bursts close together trim once.
        relief.burst();
        relief.burst();
        assert_eq!(relief.idle(at(start, 4_000), false), TRIM);
        assert_eq!(relief.idle(at(start, 5_500), false), NOTHING);
    }

    #[test]
    fn hidden_windows_release_the_caches_once() {
        let hidden = u64::try_from(HIDDEN_FOR.as_millis()).unwrap();
        let start = Instant::now();
        let mut relief = Relief::new();
        relief.idle(start, true);
        assert_eq!(
            relief.idle(at(start, hidden - 10_000), true),
            TRIM,
            "hidden, not long enough"
        );
        assert!(relief.due(at(start, hidden)));
        let released = relief.idle(at(start, hidden), true);
        assert_eq!(
            released,
            Step {
                release: true,
                trim: true
            }
        );
        assert_eq!(
            relief.idle(at(start, hidden + 10_000), true),
            TRIM,
            "once per hidden time"
        );
        // Shown again, then hidden again: a new hidden time.
        relief.idle(at(start, hidden + 11_000), false);
        relief.idle(at(start, hidden + 20_000), true);
        assert!(!relief.idle(at(start, 2 * hidden + 10_000), true).release);
        assert!(relief.idle(at(start, 2 * hidden + 20_000), true).release);
    }
}
