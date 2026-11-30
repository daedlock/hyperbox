# 0018: Logs and crash reports

Date: 2026-11-30. Status: accepted.

## Context
Before this decision, Hyperbox wrote its reports only to stderr. A person who started it from the desktop had them only in the journal, mixed with other programs. A panic left no record, and a panic in a cxx-qt invokable stopped the app with no message that a person could find. Some lines held mail addresses. A person had nothing to attach to a bug report.

## Decision
- **One logger, the `log` facade.** The engine crates (`hyperbox-sync`, `hyperbox-graph`), rustls, reqwest and Velopack already write to `log`. `crates/app/src/diagnostics/logger.rs` is a small `log::Log`: each line goes to stderr and to the log file. `RUST_LOG` sets the levels (`env_filter` syntax); the default is `info,velopack=warn`. We did not take `tracing`: no crate of ours uses its spans, and `tracing-appender` rotates by time, not by size. `zbus`, `hyper` and `hickory` write `tracing` events, which nothing collects, as before.
- **The log file** is `hyperbox.log` in `hyperbox_core::profile::logs()`: `~/.hyperbox/logs/` for the release app, `~/.hyperbox-devel/logs/` for a debug build, `$HYPERBOX_HOME/logs/` when that is set. At 1 MiB it becomes `hyperbox.log.1`; 3 old files stay (at most 4 MiB).
- **No personal data in a log line.** Code never logs an address, a subject, a body, a token, a password or a server id: it names an account by its local number (`account 3`). Every line also goes through `diagnostics::redact`, because an error's text holds what a server or a library put in it. It removes mail addresses, the user, path and query of URLs (the host stays), the value after a secret key (`password=`, `"access_token":`, `Bearer`), opaque ids of 32 or more characters with letters and digits, and the home folder (`~`).
- **Crash reports.** The panic hook writes `crash-<time>.txt` next to the log: the message and the place (redacted), the thread, a backtrace, the version, the profile, the install type, the system, the Qt version and the desktop. Then Rust's default hook runs. The next start logs a warning with the newest report that it did not log before (`crash-noted` holds its name), and keeps the 5 newest reports.
- **A panic on the GUI thread still stops the app.** A panic in a cxx-qt invokable cannot unwind into C++, so cxx aborts the process. The hook writes the crash report first, so the stop is not silent. We do not catch panics at each invokable: a panic can stop in the middle of a change to a QObject's state or a Qt model (between `begin_insert_rows` and `end_insert_rows`), and the app would then show or save wrong mail. Data safety comes before staying alive. A panic in a worker thread or a tokio task ends only that thread or task; the hook writes a report for it too.
- **Tool binaries** (`hyperbox-capture`, `hyperbox-bench`) log to stderr only. Command-line output (`--register`, `--apparmor-profile`, `--test-notification`, usage lines) stays on stderr as plain text: it is the command's answer, not a log.

## Consequences
- docs/bug-report.md tells a person where the files are, how to get more detail, and what to remove before they attach them. The bug report form (`.github/ISSUE_TEMPLATE/bug_report.yml`) asks for them.
- The redaction can remove a useful value (a long id in an error). Then a developer runs the case again with a test account.
- A "Copy diagnostics" action in the app needs an artboard first; it can use `redact` and the same system text.
