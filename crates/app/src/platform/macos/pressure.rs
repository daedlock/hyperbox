//! The system's memory pressure: a dispatch source on the main queue (the GUI thread, which
//! Qt's Cocoa event loop serves) calls back on each warning, so the app drops its caches before
//! macOS compresses or swaps its memory.

use std::ffi::c_void;
use std::sync::OnceLock;

/// `DISPATCH_MEMORYPRESSURE_WARN | DISPATCH_MEMORYPRESSURE_CRITICAL` (`dispatch/source.h`).
const WARN_OR_CRITICAL: usize = 0x02 | 0x04;

#[repr(C)]
struct Opaque {
    _private: [u8; 0],
}

unsafe extern "C" {
    /// `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE` is the address of this.
    static _dispatch_source_type_memorypressure: Opaque;
    /// `dispatch_get_main_queue()` is the address of this.
    static _dispatch_main_q: Opaque;
    fn dispatch_source_create(
        kind: *const Opaque,
        handle: usize,
        mask: usize,
        queue: *const Opaque,
    ) -> *mut c_void;
    fn dispatch_source_set_event_handler_f(
        source: *mut c_void,
        handler: extern "C" fn(*mut c_void),
    );
    fn dispatch_resume(object: *mut c_void);
    /// Gives free memory of a malloc zone (all zones with null) back to the system, up to `goal`
    /// bytes (0: all it can).
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
}

/// The callback of the source (set once).
static RELIEVE: OnceLock<extern "C" fn()> = OnceLock::new();

extern "C" fn on_pressure(_context: *mut c_void) {
    if let Some(relieve) = RELIEVE.get() {
        relieve();
    }
}

/// Calls `relieve` on the main thread at each memory pressure warning. Once per process; the
/// source lives as long as the process.
pub fn watch(relieve: extern "C" fn()) {
    if RELIEVE.set(relieve).is_err() {
        return;
    }
    // SAFETY: the type and the queue are libdispatch's own statics; the handler is a plain
    // function that lives for the process. The source is never released: it watches until the
    // process ends.
    unsafe {
        let source = dispatch_source_create(
            &_dispatch_source_type_memorypressure,
            0,
            WARN_OR_CRITICAL,
            &_dispatch_main_q,
        );
        if source.is_null() {
            log::warn!("no memory pressure source");
            return;
        }
        dispatch_source_set_event_handler_f(source, on_pressure);
        dispatch_resume(source);
    }
}

/// Every malloc zone gives back its free pages.
pub fn relieve_heap() {
    // SAFETY: a plain call; null means every zone.
    let freed = unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    log::info!("the heap gave back {} MB", freed / (1024 * 1024));
}
