//! The fatal signals (a segfault, a bus error, an illegal instruction, a division by zero, an
//! abort or a trap) write the interrupted thread's stack to a file before the process ends, and
//! a sampling signal asks a hung thread for its stack.
//!
//! The crash handler does only what is safe in a signal handler: it unwinds into a buffer on
//! its stack, reads the breadcrumbs, and writes with `open`, `write` and `close`. It then puts
//! back the handler that was there before (Rust's stack overflow report, or the default) and
//! returns: the fault happens again and that handler ends the process, so a crash still dumps
//! core and reaches the system's crash reporter.

use std::ffi::{CString, c_int, c_void};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::{crumbs, unwind};

const FATAL: [c_int; 6] = [
    libc::SIGSEGV,
    libc::SIGBUS,
    libc::SIGILL,
    libc::SIGFPE,
    libc::SIGABRT,
    libc::SIGTRAP,
];
/// The name of a fatal signal, as reports name it.
pub fn signal_name(signal: c_int) -> Option<&'static str> {
    let name = match signal {
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGBUS => "SIGBUS",
        libc::SIGILL => "SIGILL",
        libc::SIGFPE => "SIGFPE",
        libc::SIGABRT => "SIGABRT",
        libc::SIGTRAP => "SIGTRAP",
        _ => return None,
    };
    Some(name)
}

/// Whether the calling thread is the one [`watch_thread`] named.
pub fn on_watched_thread() -> bool {
    let watched = WATCHED.load(Ordering::Acquire);
    // SAFETY: pthread_self has no preconditions.
    watched != 0 && watched == unsafe { libc::pthread_self() } as usize
}

/// The most frames kept of a stack.
pub(crate) const MAX_FRAMES: usize = 128;

struct Previous([libc::sigaction; FATAL.len()]);
// SAFETY: written once before any handler can read it, then only read.
unsafe impl Sync for Previous {}
unsafe impl Send for Previous {}

static PATH: OnceLock<CString> = OnceLock::new();
static PREVIOUS: OnceLock<Previous> = OnceLock::new();
static CRASHING: AtomicBool = AtomicBool::new(false);
/// The watched thread (`pthread_t`), 0 before [`watch_thread`].
static WATCHED: AtomicUsize = AtomicUsize::new(0);

static SAMPLE: [AtomicU64; MAX_FRAMES] = [const { AtomicU64::new(0) }; MAX_FRAMES];
static SAMPLE_LEN: AtomicUsize = AtomicUsize::new(0);
static SAMPLE_READY: AtomicBool = AtomicBool::new(false);

/// Writes the stack of a fatal signal to `path` from now on. Call once, early in `main`.
pub fn install(path: &Path) -> io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    if PATH.set(path).is_err() {
        return Ok(());
    }
    // SAFETY: zeroed sigaction structs are valid to fill.
    let mut previous: [libc::sigaction; FATAL.len()] = unsafe { std::mem::zeroed() };
    for (signal, old) in FATAL.iter().zip(previous.iter_mut()) {
        // SAFETY: reads the current action into a valid struct.
        unsafe { libc::sigaction(*signal, std::ptr::null(), old) };
    }
    let _ = PREVIOUS.set(Previous(previous));
    for signal in FATAL {
        set_handler(signal, on_crash as *const () as usize)?;
    }
    Ok(())
}

/// Names the calling thread as the one [`sample`] asks. Call it from that thread (the GUI
/// thread).
pub fn watch_thread() -> io::Result<()> {
    // SAFETY: pthread_self has no preconditions.
    WATCHED.store(unsafe { libc::pthread_self() } as usize, Ordering::Release);
    set_handler(sample_signal(), on_sample as *const () as usize)
}

/// The watched thread's stack now, innermost first, or `None` when it did not answer within
/// `wait` (a thread that blocks signals) or no thread is watched.
pub fn sample(wait: Duration) -> Option<Vec<u64>> {
    let thread = WATCHED.load(Ordering::Acquire);
    if thread == 0 {
        return None;
    }
    SAMPLE_READY.store(false, Ordering::Release);
    // SAFETY: the watched thread lives as long as the app's GUI.
    if unsafe { libc::pthread_kill(thread as libc::pthread_t, sample_signal()) } != 0 {
        return None;
    }
    let until = Instant::now() + wait;
    while !SAMPLE_READY.load(Ordering::Acquire) {
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let len = SAMPLE_LEN.load(Ordering::Acquire);
    Some(
        SAMPLE[..len]
            .iter()
            .map(|f| f.load(Ordering::Relaxed))
            .collect(),
    )
}

#[cfg(target_os = "linux")]
fn sample_signal() -> c_int {
    // A real-time signal that nothing else in the process uses.
    libc::SIGRTMIN() + 6
}

#[cfg(target_os = "macos")]
fn sample_signal() -> c_int {
    libc::SIGUSR2
}

fn set_handler(signal: c_int, handler: usize) -> io::Result<()> {
    // SAFETY: a zeroed sigaction is valid; the handler has the SA_SIGINFO signature.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handler;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

extern "C" fn on_sample(_: c_int, _: *mut libc::siginfo_t, context: *mut c_void) {
    let mut frames = [0u64; MAX_FRAMES];
    let len = unwind::interrupted(context, &mut frames);
    for (slot, frame) in SAMPLE.iter().zip(&frames[..len]) {
        slot.store(*frame, Ordering::Relaxed);
    }
    SAMPLE_LEN.store(len, Ordering::Release);
    SAMPLE_READY.store(true, Ordering::Release);
}

extern "C" fn on_crash(signal: c_int, _: *mut libc::siginfo_t, context: *mut c_void) {
    // A second fatal signal (in this handler, or on another thread at the same time) leaves
    // the first report as it is.
    if !CRASHING.swap(true, Ordering::AcqRel) {
        write_report(signal, context);
    }
    restore(signal);
}

fn restore(signal: c_int) {
    let Some(previous) = PREVIOUS.get() else {
        return;
    };
    if let Some(at) = FATAL.iter().position(|s| *s == signal) {
        // SAFETY: puts back the action read at install.
        unsafe { libc::sigaction(signal, &previous.0[at], std::ptr::null_mut()) };
    }
}

fn write_report(signal: c_int, context: *mut c_void) {
    let Some(path) = PATH.get() else {
        return;
    };
    let mut frames = [0u64; MAX_FRAMES];
    let len = unwind::interrupted(context, &mut frames);
    // SAFETY: open(2) with a NUL-terminated path.
    let fd = unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return;
    }
    let mut out = Out(fd);
    out.text(b"hyperbox stack 1\nkind signal\nsignal ");
    out.dec(signal as u64);
    out.text(if on_watched_thread() {
        b"\nthread gui\ntime "
    } else {
        b"\nthread other\ntime "
    });
    out.dec(crumbs::now_ms());
    out.text(b"\n");
    crumbs::each(|at, name| {
        out.text(b"crumb ");
        out.dec(at);
        out.text(b" ");
        out.text(name);
        out.text(b"\n");
    });
    for frame in &frames[..len] {
        out.text(b"frame ");
        out.hex(*frame);
        out.text(b"\n");
    }
    out.text(b"end\n");
    // SAFETY: closes the file opened above.
    unsafe { libc::close(fd) };
}

/// Writes to a file with no allocation.
struct Out(c_int);

impl Out {
    fn text(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            // SAFETY: writes from a valid slice.
            let n = unsafe { libc::write(self.0, bytes.as_ptr().cast(), bytes.len()) };
            if n <= 0 {
                return;
            }
            bytes = &bytes[n as usize..];
        }
    }

    fn dec(&mut self, mut n: u64) {
        let mut buf = [0u8; 20];
        let mut at = buf.len();
        loop {
            at -= 1;
            buf[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.text(&buf[at..]);
    }

    fn hex(&mut self, n: u64) {
        let mut buf = [0u8; 16];
        let mut at = buf.len();
        let mut n = n;
        loop {
            at -= 1;
            buf[at] = b"0123456789abcdef"[(n & 15) as usize];
            n >>= 4;
            if n == 0 {
                break;
            }
        }
        self.text(&buf[at..]);
    }
}
