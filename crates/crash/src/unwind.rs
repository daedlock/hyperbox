//! The return addresses of a thread, innermost first, without allocation or locks of ours, so
//! a signal handler can call these. The calling thread unwinds through the platform's unwinder
//! (`_Unwind_Backtrace`: libgcc on Linux, libunwind on macOS), which reads each library's
//! unwind tables. A signal's interrupted thread starts from the registers the kernel saved: on
//! Linux the unwinder steps through the signal frame; on macOS the frame pointers are walked,
//! as the platform ABI keeps them in every function.

use std::ffi::{c_int, c_void};

#[repr(C)]
struct UnwindContext {
    _private: [u8; 0],
}

type TraceFn = extern "C" fn(*mut UnwindContext, *mut c_void) -> c_int;

unsafe extern "C" {
    fn _Unwind_Backtrace(trace: TraceFn, data: *mut c_void) -> c_int;
    fn _Unwind_GetIP(ctx: *mut UnwindContext) -> usize;
}

const URC_NO_REASON: c_int = 0;
const URC_NORMAL_STOP: c_int = 4;

struct Buf<'a> {
    frames: &'a mut [u64],
    len: usize,
}

/// The calling thread's stack into `frames`; returns how many it filled.
#[inline(never)]
pub(crate) fn here(frames: &mut [u64]) -> usize {
    extern "C" fn each(ctx: *mut UnwindContext, data: *mut c_void) -> c_int {
        // SAFETY: `data` is the `Buf` passed below, alive during the call.
        let buf = unsafe { &mut *data.cast::<Buf>() };
        // SAFETY: `ctx` is the unwinder's context for this frame.
        let ip = unsafe { _Unwind_GetIP(ctx) } as u64;
        if ip == 0 || buf.len == buf.frames.len() {
            return URC_NORMAL_STOP;
        }
        buf.frames[buf.len] = ip;
        buf.len += 1;
        URC_NO_REASON
    }
    let mut buf = Buf { frames, len: 0 };
    // SAFETY: the callback only writes into `buf`, which outlives the call.
    unsafe { _Unwind_Backtrace(each, (&raw mut buf).cast()) };
    buf.len
}

/// The stack of the thread a signal interrupted, from the handler's `ucontext` argument; the
/// handler's own frames are not in it.
#[cfg(target_os = "linux")]
pub(crate) fn interrupted(context: *mut c_void, frames: &mut [u64]) -> usize {
    let pc = context_pc(context);
    let len = here(frames);
    // The unwinder passes the handler and the kernel's signal frame, then reaches the
    // interrupted instruction itself.
    match frames[..len].iter().position(|&ip| ip == pc) {
        Some(at) => {
            frames.copy_within(at..len, 0);
            len - at
        }
        None if pc != 0 && len > 0 => {
            frames.copy_within(0..len - 1, 1);
            frames[0] = pc;
            len
        }
        None => len,
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn context_pc(context: *mut c_void) -> u64 {
    // SAFETY: the kernel passes a valid ucontext to an SA_SIGINFO handler.
    unsafe {
        (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_RIP as usize] as u64
    }
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn context_pc(context: *mut c_void) -> u64 {
    // SAFETY: the kernel passes a valid ucontext to an SA_SIGINFO handler.
    unsafe { (*context.cast::<libc::ucontext_t>()).uc_mcontext.pc }
}

#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
fn context_pc(_: *mut c_void) -> u64 {
    0
}

#[cfg(target_os = "macos")]
pub(crate) fn interrupted(context: *mut c_void, frames: &mut [u64]) -> usize {
    use macos::*;
    if context.is_null() || frames.is_empty() {
        return 0;
    }
    // SAFETY: the kernel passes a valid ucontext whose machine context it filled.
    let (pc, mut fp) = unsafe { registers(&*(*context.cast::<UContext>()).mcontext) };
    // SAFETY: plain reads of this thread's own stack bounds.
    let (top, size) = unsafe {
        let me = libc::pthread_self();
        (
            libc::pthread_get_stackaddr_np(me) as u64,
            libc::pthread_get_stacksize_np(me) as u64,
        )
    };
    let bottom = top.saturating_sub(size);
    frames[0] = pc;
    let mut len = 1;
    // Each frame record is the caller's frame pointer and the return address, at higher
    // addresses than the last: a record outside the stack or out of order ends the walk.
    while len < frames.len() && fp % 8 == 0 && fp >= bottom && fp + 16 <= top {
        // SAFETY: `fp` is aligned and inside this thread's stack, so the record is readable.
        let (next, ret) = unsafe { (*(fp as *const u64), *((fp + 8) as *const u64)) };
        let ret = strip_pointer_auth(ret);
        if ret == 0 {
            break;
        }
        frames[len] = ret;
        len += 1;
        if next <= fp {
            break;
        }
        fp = next;
    }
    len
}

#[cfg(target_os = "macos")]
mod macos {
    /// The start of Darwin's `ucontext_t` up to its machine context pointer.
    #[repr(C)]
    pub(super) struct UContext {
        onstack: libc::c_int,
        sigmask: u32,
        stack: libc::stack_t,
        link: *mut UContext,
        mcsize: usize,
        pub(super) mcontext: *const MContext,
    }

    #[cfg(target_arch = "aarch64")]
    #[repr(C)]
    pub(super) struct MContext {
        far: u64,
        esr: u32,
        exception: u32,
        x: [u64; 29],
        fp: u64,
        lr: u64,
        sp: u64,
        pc: u64,
    }

    #[cfg(target_arch = "aarch64")]
    pub(super) fn registers(m: &MContext) -> (u64, u64) {
        (strip_pointer_auth(m.pc), m.fp)
    }

    #[cfg(target_arch = "x86_64")]
    #[repr(C)]
    pub(super) struct MContext {
        trapno: u16,
        cpu: u16,
        err: u32,
        faultvaddr: u64,
        /// rax, rbx, rcx, rdx, rdi, rsi, rbp, rsp, r8 to r15, rip.
        regs: [u64; 17],
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn registers(m: &MContext) -> (u64, u64) {
        (m.regs[16], m.regs[6])
    }

    /// System libraries on Apple silicon sign their return addresses; the signature is in the
    /// bits above the 47-bit user address space.
    pub(super) fn strip_pointer_auth(addr: u64) -> u64 {
        addr & 0x0000_7fff_ffff_ffff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[inline(never)]
    fn deeper(frames: &mut [u64]) -> usize {
        std::hint::black_box(here(frames))
    }

    #[test]
    fn the_calling_thread_unwinds_into_its_callers() {
        let mut frames = [0u64; 64];
        let len = deeper(&mut frames);
        assert!(len > 3, "only {len} frames");
        let test = the_calling_thread_unwinds_into_its_callers as *const () as usize as u64;
        // A return address into this test is a few bytes after its start.
        assert!(
            frames[..len]
                .iter()
                .any(|&ip| ip > test && ip - test < 4096),
            "no frame in the test"
        );
    }
}
