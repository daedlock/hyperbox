# Checks and CI

Every change passes the same checks before it reaches `main`, on a developer's machine and in CI.
A pull request merges only when CI's `ci-ok` passes, and each night CI runs everything on `main`.

## The checks: `tools/ci.py`

`python3 tools/hb.py gate` (or `tools/ci.py`) finds the files the branch changed against
`origin/main` and checks the crates they touch and every crate that uses one:

| Step | What runs | When |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | always |
| clippy | `cargo clippy -p … --all-targets -- -D warnings` | a crate changed |
| test | `cargo nextest run --profile ci -p …` | a crate changed |
| mailbox | the mailbox Worker: its tests (`node --test`), that its built file is not old (`node services/mailbox/build.ts --check`), and `crates/jmap`, `crates/caldav` and the engine (`crates/conformance`: reminders, the calendar, invitations) against it on a local server | the Worker, the crates that talk to it (`crates/cloudflare`, `jmap`, `caldav`, `sync`, `backends`), its rule in `crates/providers`, or these tests changed (`MAILBOX` in `tools/ci.py`) |
| qml | `hb.py qmltest --retry --changed`: the QML tests that use what changed (see below), 8 at a time; with `--full`, all of them | QML, the kit, the app or the demo data changed |

- A change to the build setup (`Cargo.toml`, `Cargo.lock`, `.cargo/`, `ci.yml`, `tools/ci.py`,
  `tools/hb.py`, `packaging/ci/`) checks everything, as `--full` does. The other workflows
  (`release.yml`) do not. A change outside the crates (docs, packaging) checks only fmt; one
  in `services/mailbox/` runs the mailbox step too. A `.qml` change compiles nothing: the QML tests read QML from the source folders.
- The mailbox step needs Node 24 or later. When it is not there, the run stops at the start and says
  so. A change that checks everything runs this step too.
- **The built Worker** (`crates/cloudflare/data/mailbox-worker.json`) is made from
  `services/mailbox/`. After a change there, run `node services/mailbox/build.ts` and commit the
  file. The mailbox step fails when it is old, or when a module imports one that it does not have.
- `--plan` prints what would run; `--step qml` runs one step.
- With a warm cache, a full gate takes about 5 minutes on a 16-core machine (fmt 2 s, clippy 30 s,
  3,069 Rust tests in 55 s, 339 QML tests in 3 minutes).

## Flaky tests

A test that fails runs again (nextest once; a QML test up to twice, alone). If it then passes, the run passes and reports it as **flaky**
(nextest: `FLAKY`, `hb.py`: `hb: FLAKY tst_Name`). A flaky test is a bug in the test or the code:
fix it soon, never leave it to retry for good.

## No motion in QML tests

A QML test checks what the app does, never how it moves (owner, 2026-12-21). The test host
(`hyperbox-capture`) runs every `tst_*.qml` with reduced motion, `Theme.motionScale` 0, and sets
it back to 0 when the test changes it: the app then skips movement and keeps only very short
fades. A test checks the end state (the card is in the thread, the pill is gone), never a frame
in between or the length of a motion. The look of motion is checked by eye in the running app.

Only a test marked `// motion: <why>` may turn motion on, for one of three reasons: input that
moves (the glide after a fast lift, the overscroll stretch, a page that follows the fingers), the
Motion setting itself, or a check that a hidden part runs no animation (the idle CPU bug). Now:
`tst_Scrolling`, `tst_WheelInput`, `tst_ReaderZoom`, `tst_NavStackSwipe`, `tst_SettingsNavigation`,
`tst_Theme`, `tst_SkeletonHidden`, `tst_OnboardSceneHidden`, `tst_SendEdgeHidden`.

Running at reduced motion also tests that setting, which most tests never did: it found a theme
change that did not apply with Reduced motion on, and the two `tst_ThreadFold` bugs below.

QML tests take these marks in their first lines:

- `// motion: <why>`: see above.
- `// serial`: the test depends on the wall clock (a timer, a hidden part that must not run); it
  runs alone, after the others.
- `// nightly`: the test measures speed (it depends on the machine's load); it runs only in the
  nightly run (`hb.py qmltest --nightly`, or `HYPERBOX_QML_NIGHTLY=1` for `cargo test`), never in
  the gate.
- `// quarantine: <why>`: the test fails on some machines for a known reason that is not fixed
  yet. It still runs in every gate and its failure prints (`hb: QUARANTINED`), but it fails no
  run. Each one is a bug: fix it and remove the mark. Now in quarantine:
  - `tst_ComposeCcBcc`: on the CI runner's slower cores, Z after a send leaves the message in the
    Outbox in 4 runs of 6 (the undo toast shows; the focus is on a thread row).
  - `tst_SettingsSending`: on the CI runner's slower cores, Make a signature opens no window in
    5 runs of 6, even in 10 s.
  - `tst_ThreadFold`: at reduced motion, Show more scrolls before the page grows, so the first
    new row is cut, and one wheel notch moves about 123 px too far while older cards are made.

## CI (`.github/workflows/ci.yml`)

| Event | Runner | What |
| --- | --- | --- |
| pull request from a branch of this repo | ours (`hyperbox-ci`) | the gate on the pull request merged onto `main`; the QML tests that use what changed |
| the same, when the change needs no Qt (docs, packaging) | GitHub's `ubuntu-24.04` | the same as for a fork |
| pull request from a fork | GitHub's `ubuntu-24.04` | `ci.py --no-qt`: fmt, clippy and tests of the plain Rust crates, and the mailbox step |
| each night (02:30 UTC), or by hand | ours | the whole gate (`--full`) on `main`: every QML test |

The job `plan` picks the runner (`ci.py --plan`). There is one runner of ours, and a docs change
waited up to 14 minutes in its line for 11 s of work. The gate itself stays on ours when it is
busy too: on GitHub's runner, with 4 cores and an empty cache, clippy and the build of the tests
took over 30 minutes (measured 2026-12-22), longer than the wait.

`ci-ok` is the one required check: a pull request merges only when it passes. There is no merge
queue (GitHub has one only for repositories of an organization; the owner chose plain CI,
2026-12-20), so two pull requests that pass alone can still break `main` together: the run on
`main` shows it at once, and the next pull request fixes it.

A pull request runs only the QML tests that use what changed (owner, 2026-12-20): on the shared
runner, a few of the 339 hit timing races in every full run, a different few each time, and they
would block most changes. The nightly run still runs all of them.

A push to `main` runs no CI: its pull request already ran the gate on the same merge onto
`main`, and the one runner then stayed busy for 10 minutes after each merge while new pull
requests waited (owner, 2026-12-21). Two pull requests that pass alone and break together show
in the next nightly run.

**Which QML tests use a change** (`hb.py qmltest --changed`): a changed test; the tests that
use a changed QML type (the file's name); the tests that use a QML type that a changed Rust or
C++ file registers (a cxx-qt `#[qml_element]`, a C++ `QML_ELEMENT`), or, for an app Rust file
that registers none, the types of the app files that use its module; and, one step out, the
tests that use a QML type that uses one of those. A word in a comment or a string does not
count, except a string that loads a QML file. A change to the demo data runs every test. Rust
outside the app crate has its own tests and picks no QML test.

- **Fork code never runs on our machines.** A pull request from a fork runs on GitHub's runner
  only. Our runner runs only branches of this repo, which only its maintainers can push.
- **Our runner** is `agent-env` (Hetzner, 12 vCPU, 22 GB), which also runs Plane and Penpot. The
  runner service has a systemd cap (`MemoryMax=15G`, `CPUQuota=1000%`, in
  `/etc/systemd/system/actions.runner.daedlock-hyperbox.agent-env.service.d/limits.conf`). The
  gate runs in rootless Podman (`crun`, no cgroups of its own, so the service's cap holds for it).
- **Speed tests.** A QML test of speed is `// nightly`; a Rust test of speed is named
  `…_within_N_ms` or `…_under_N_ms`, and GitHub's runner (`--no-qt`) leaves it out: a debug build there is too slow.
- **Known gap.** GitHub's runner also leaves out the native crash tests (`hyperbox-crash::native`):
  on its Ubuntu the unwinder in the signal handlers (libgcc's `_Unwind_Backtrace`, which is not
  safe in a signal handler) wrote no report, or crashed the process. They pass on Arch, where the
  gate runs them. This is a bug in the crash reporter to fix, not in the tests.
- **The image** is `packaging/ci/Dockerfile` (Arch Linux, Qt, Rust 1.95.0, nextest, sccache, Node). The
  runner builds it once for each version of the file (about 80 s). The volume `hyperbox-ci-cache`
  keeps the cargo registry, sccache and `target/` warm between runs; each image has its own
  `target/` (a build script's choices, such as the linker qt-build-utils finds, stay in it), and
  the gate removes the `target/` of older images.
- **The Rust version** is pinned in the image and the workflow (`RUST_VERSION`): a new stable
  release cannot turn `main` red with new lints. Raise both together, in a pull request that
  passes the gate.

## Merging

Push the branch, open the pull request, and merge it with `gh pr merge --auto --merge`: GitHub
merges it when `ci-ok` passes. Nobody waits for it; a failed gate leaves the pull request open,
with the log. A red nightly run is everyone's first task.
