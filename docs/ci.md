# Checks and CI

Every change passes the same checks before it reaches `main`, on a developer's machine and in CI.
A pull request merges only when CI's `ci-ok` passes, and every push to `main` runs everything.

## The checks: `tools/ci.py`

`python3 tools/hb.py gate` (or `tools/ci.py`) finds the files the branch changed against
`origin/main` and checks the crates they touch and every crate that uses one:

| Step | What runs | When |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | always |
| clippy | `cargo clippy -p … --all-targets -- -D warnings` | a crate changed |
| test | `cargo nextest run --profile ci -p …` | a crate changed |
| qml | `hb.py qmltest --retry --changed`: the QML tests that use what changed, 8 at a time; with `--full`, all of them | QML, the kit, the app or the demo data changed |

- A change to the build setup (`Cargo.toml`, `Cargo.lock`, `.cargo/`, the CI files) checks
  everything, as `--full` does. A change outside the crates (docs, packaging) checks only fmt. A
  `.qml` change compiles nothing: the QML tests read QML from the source folders.
- `--plan` prints what would run; `--step qml` runs one step.
- With a warm cache, a full gate takes about 5 minutes on a 16-core machine (fmt 2 s, clippy 30 s,
  3,069 Rust tests in 55 s, 339 QML tests in 3 minutes).

## Flaky tests

A test that fails runs again (nextest once; a QML test up to twice, alone). If it then passes, the run passes and reports it as **flaky**
(nextest: `FLAKY`, `hb.py`: `hb: FLAKY tst_Name`). A flaky test is a bug in the test or the code:
fix it soon, never leave it to retry for good.

QML tests take two marks in their first lines:

- `// serial`: the test times motion on the wall clock; it runs alone, after the others.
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
  - `tst_CalendarDockResize`: it samples the panel's motion in windows of 80 px; on the CI
    runner's slower cores a frame jumps past one, and the step waits until the host's limit.

## CI (`.github/workflows/ci.yml`)

| Event | Runner | What |
| --- | --- | --- |
| pull request from a branch of this repo | ours (`hyperbox-ci`) | the gate on the pull request merged onto `main`; the QML tests that use what changed |
| pull request from a fork | GitHub's `ubuntu-24.04` | `ci.py --no-qt`: fmt, clippy and tests of the plain Rust crates |
| push to `main`, and each night | ours | the whole gate (`--full`): every QML test; a red run shows a break at once |

`ci-ok` is the one required check: a pull request merges only when it passes. There is no merge
queue (GitHub has one only for repositories of an organization; the owner chose plain CI,
2026-12-20), so two pull requests that pass alone can still break `main` together: the run on
`main` shows it at once, and the next pull request fixes it.

A pull request runs only the QML tests that use what changed (owner, 2026-12-20): on the shared
runner, a few of the 339 hit timing races in every full run, a different few each time, and they
would block most changes. `main` and the nightly run still run all of them.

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
- **The image** is `packaging/ci/Dockerfile` (Arch Linux, Qt, Rust 1.95.0, nextest, sccache). The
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
with the log. A red run on `main` is everyone's first task.
