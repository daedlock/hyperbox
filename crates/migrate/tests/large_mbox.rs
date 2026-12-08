//! A large mbox file reads in bounded memory: the reader streams it and holds one message at a
//! time. Alone in its test binary, so the process's peak memory is this test's.

use hyperbox_migrate::{Item, LocalStore, Position, count, read};
use std::io::{BufWriter, Write};
use std::sync::atomic::AtomicBool;

const MESSAGES: usize = 2_600;
const BODY_LINES: usize = 1_700;

/// The process's peak resident memory in KiB (Linux), `None` where the system does not say.
fn peak_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[test]
fn a_large_mbox_reads_in_bounded_memory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Big");
    let line = format!("{}\n", "a".repeat(76));
    let long_line = "b".repeat(3 * 1024 * 1024);
    {
        let mut out = BufWriter::new(std::fs::File::create(&path).unwrap());
        for i in 0..MESSAGES {
            write!(
                out,
                "From - Mon Jan  1 00:00:00 2024\nX-Mozilla-Status: 0001\nSubject: number {i}\n\n"
            )
            .unwrap();
            if i == MESSAGES / 2 {
                // One line of 3 MiB with no line break in it.
                out.write_all(long_line.as_bytes()).unwrap();
                out.write_all(b"\n").unwrap();
            }
            for _ in 0..BODY_LINES {
                out.write_all(line.as_bytes()).unwrap();
            }
            out.write_all(b"\n").unwrap();
        }
        out.flush().unwrap();
    }
    let size = std::fs::metadata(&path).unwrap().len();
    assert!(size > 300 * 1024 * 1024, "{size}");

    let store = LocalStore::from_path(&path).unwrap();
    let counts = count(&store, &AtomicBool::new(false)).unwrap();
    assert_eq!(counts[0].messages as usize, MESSAGES);
    assert_eq!(counts[0].bytes, size);

    let mut seen = 0;
    let mut last = Position::START;
    for item in read(&store, Position::START) {
        let Item::Message(message) = item else {
            panic!("{item:?}");
        };
        let expected = format!("Subject: number {seen}\n\n");
        assert!(message.raw.starts_with(expected.as_bytes()));
        let extra = if seen == MESSAGES / 2 {
            long_line.len() + 1
        } else {
            0
        };
        assert_eq!(
            message.raw.len(),
            expected.len() + BODY_LINES * line.len() + extra
        );
        assert!(message.flags.seen);
        assert!(message.next.offset > last.offset);
        last = message.next;
        seen += 1;
    }
    assert_eq!(seen, MESSAGES);
    assert_eq!(last.offset, size);

    if let Some(peak) = peak_kib() {
        // The file is over 300 MiB; the reader holds a 64 KiB buffer and one message.
        assert!(peak < 64 * 1024, "peak memory {peak} KiB");
    }
}
