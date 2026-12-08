//! A real fatal signal in a child process: the handler writes the stack, the process still ends
//! by the signal, and the report reads back with its frames in the crashing function. And a
//! hung thread answers the sampling signal with its stack.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hyperbox_crash::{Kind, Stack};

const CHILD: &str = "HYPERBOX_CRASH_TEST_CHILD";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hyperbox-crash-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[inline(never)]
fn crash_here() {
    let null = std::hint::black_box(std::ptr::null_mut::<u64>());
    // SAFETY: none: the test wants the segfault.
    unsafe { null.write_volatile(1) };
}

/// The child's side: runs only when the parent starts this test with the child variable.
#[test]
fn child_crashes() {
    let Some(dir) = std::env::var_os(CHILD) else {
        return;
    };
    let dir = PathBuf::from(dir);
    hyperbox_crash::save_modules(&dir.join("modules.txt")).unwrap();
    hyperbox_crash::install(&dir.join("native.txt")).unwrap();
    hyperbox_crash::crumb("app.mail.thread.opened");
    crash_here();
}

#[test]
fn a_segfault_leaves_its_stack() {
    let dir = scratch("segv");
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_crashes",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, &dir)
        .status()
        .unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(libc::SIGSEGV), "{status:?}");

    let stack = hyperbox_crash::read_native(&dir.join("native.txt"), &dir.join("modules.txt"))
        .expect("a native report");
    assert_eq!(stack.kind, Kind::Signal);
    assert_eq!(stack.signal, Some(libc::SIGSEGV));
    assert_eq!(stack.crumbs.last().unwrap().name, "app.mail.thread.opened");
    // The innermost frame is the faulting instruction, in this binary.
    let own = stack
        .module_of(&stack.frames[0])
        .expect("a module for the crash");
    let exe = std::env::current_exe().unwrap();
    assert_eq!(own.file, exe.file_name().unwrap().to_string_lossy());
    assert!(stack.frames.len() > 3, "{} frames", stack.frames.len());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_hung_thread_answers_with_its_stack() {
    static STOP: AtomicBool = AtomicBool::new(false);
    let (ready, started) = std::sync::mpsc::channel();
    let hung = std::thread::spawn(move || {
        hyperbox_crash::watch_thread().unwrap();
        ready.send(()).unwrap();
        // A thread that waits for a lock, as a hung GUI thread does.
        while !STOP.load(Ordering::Acquire) {
            std::thread::park_timeout(Duration::from_millis(50));
        }
    });
    started.recv().unwrap();
    let frames = hyperbox_crash::sample(Duration::from_secs(2)).expect("an answer");
    STOP.store(true, Ordering::Release);
    hung.thread().unpark();
    hung.join().unwrap();
    let stack = Stack::live(Kind::Hang, true, None, &frames);
    assert!(stack.frames.len() > 2, "{} frames", stack.frames.len());
    // The thread waits inside the system's wait call, a named exported function.
    assert!(
        stack.frames.iter().take(4).any(|f| f.function.is_some()),
        "{:?}",
        stack.frames
    );
}
