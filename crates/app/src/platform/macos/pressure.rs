//! The system's memory pressure: a dispatch source on the main queue (the GUI thread, which
//! Qt's Cocoa event loop serves) calls back on each warning, so the app drops its caches before
//! macOS compresses or swaps its memory.

use std::ffi::{CStr, c_int, c_void};
use std::sync::OnceLock;

/// `DISPATCH_MEMORYPRESSURE_WARN | DISPATCH_MEMORYPRESSURE_CRITICAL` (`dispatch/source.h`).
const WARN_OR_CRITICAL: usize = 0x02 | 0x04;

/// The major version of macOS on which Hyperbox empties the heap's reclaim ring ([`empty_ring`]).
///
/// The functions for it are private: Apple can change their arguments in any version, a lookup by
/// name does not show that, and a call with the wrong arguments can crash the app. They were
/// measured on 27.0 and 27.4. Before you raise this number, compare the header of the new xnu and
/// run the test `free_memory_goes_back_to_the_system` on the new version.
const RING_MACOS: u32 = 27;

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
    /// This process, as `mach_task_self()` gives it.
    static mach_task_self_: u32;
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

/// `mach_vm_reclaim_ring_ref_s` of libsystem_kernel: where a process has a reclaim ring.
#[repr(C)]
struct Ring {
    at: *mut c_void,
    size: u64,
}

/// The heap gives back its free pages.
///
/// An older malloc does that when its zones are asked. The malloc of macOS 27 does nothing then:
/// it puts free pages in a ring that it shares with the kernel, and they count as the app's memory
/// until the kernel takes them. A small program kept about 125 MB of small blocks there, and 400 MB
/// of large ones. So there the kernel is asked to take them now ([`RING_MACOS`]).
pub fn relieve_heap() {
    let before = crate::platform::current().memory_mb();
    // SAFETY: a plain call; null means every zone.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    if macos_version().is_some_and(|version| ring_is_known(&version)) {
        empty_ring();
    }
    if let (Some(before), Some(after)) = (before, crate::platform::current().memory_mb()) {
        log::info!("the heap gave back {} MB", before.saturating_sub(after));
    }
}

/// Whether the private functions of [`empty_ring`] were measured on this version of macOS ("27.4").
fn ring_is_known(version: &str) -> bool {
    let major = version.split('.').next().unwrap_or_default();
    major.parse() == Ok(RING_MACOS)
}

/// The version of macOS ("27.4"), from the kernel: `sw_vers` would start a process, and this runs
/// on the GUI thread of a system that is short of memory.
fn macos_version() -> Option<String> {
    let mut text = [0_u8; 32];
    let mut size = text.len();
    // SAFETY: the name is a C string, `size` is the room in `text`, and nothing is written to the
    // system.
    let answer = unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            text.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    let text = CStr::from_bytes_until_nul(&text).ok()?;
    (answer == 0).then(|| text.to_string_lossy().into_owned())
}

/// The kernel takes all that is in the heap's reclaim ring; nothing where there is no ring.
///
/// The two functions are in libsystem_kernel, in no public header (xnu, `mach/vm_reclaim.h`; safe
/// while other threads use the heap). The flush is there since macOS 15.4, the search for the ring
/// since macOS 26. Both are looked up at run time, so the app starts on a macOS without them. Call
/// this only on [`RING_MACOS`].
fn empty_ring() {
    type Rings = unsafe extern "C" fn(u32, *mut Ring, *mut u32) -> c_int;
    type Flush = unsafe extern "C" fn(*mut c_void, u32) -> c_int;
    // SAFETY: the names are C strings, and the default handle searches the loaded libraries.
    let (rings, flush) = unsafe {
        (
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"mach_vm_reclaim_get_rings_for_task".as_ptr(),
            ),
            libc::dlsym(libc::RTLD_DEFAULT, c"mach_vm_reclaim_ring_flush".as_ptr()),
        )
    };
    if rings.is_null() || flush.is_null() {
        return;
    }
    let mut ring = Ring {
        at: std::ptr::null_mut(),
        size: 0,
    };
    let mut count = 1;
    // SAFETY: the types are those of xnu's header. `count` says there is room for one ring, and
    // the flush gets the ring that the first call found in this process.
    unsafe {
        let rings = std::mem::transmute::<*mut c_void, Rings>(rings);
        let flush = std::mem::transmute::<*mut c_void, Flush>(flush);
        if rings(mach_task_self_, &mut ring, &mut count) == 0 && count == 1 && !ring.at.is_null() {
            // An error is a race with a thread that took a page back: the rest did go.
            flush(ring.at, u32::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_emptied_only_on_the_measured_macos() {
        for version in ["27", "27.0", "27.4", "27.4.1"] {
            assert!(ring_is_known(version), "{version}");
        }
        for version in [
            "15.4", "26.6", "28.0", "2.7", "127.0", "270", "", "x", "27x",
        ] {
            assert!(!ring_is_known(version), "{version}");
        }
    }

    #[test]
    fn the_kernel_tells_the_version_of_sw_vers() {
        assert_eq!(macos_version(), hyperbox_desktop::info::os_version());
    }

    #[test]
    fn free_memory_goes_back_to_the_system() {
        const MB: usize = 1024 * 1024;
        // Another macOS keeps what its own malloc keeps.
        if !macos_version().is_some_and(|version| ring_is_known(&version)) {
            return;
        }
        let platform = crate::platform::current();
        let blocks: Vec<Vec<u8>> = (0..1000).map(|_| vec![1; 200 * 1024]).collect();
        let full = platform.memory_mb().unwrap();
        drop(std::hint::black_box(blocks));
        relieve_heap();
        let left = platform.memory_mb().unwrap();
        // The other tests of this process use the heap too, so not all of the 195 MB is asked.
        assert!(left + 130 < full, "{full} MB when full, {left} MB after");
        // The heap still works.
        let again = std::hint::black_box(vec![2_u8; 8 * MB]);
        assert!(again.iter().all(|byte| *byte == 2));
    }
}
