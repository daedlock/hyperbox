//! How the heap gives memory back to the system.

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
/// threads, Chromium's and Qt's made about 50, and the holes of their short blocks stayed in each
/// (190 MB after four minutes of reading, against 110 MB at the start). Two arenas held 100 MB
/// less after the same reading, and 140 MB less at rest, with the same frame times and open
/// latency.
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
