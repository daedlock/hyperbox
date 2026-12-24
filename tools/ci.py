#!/usr/bin/env python3
"""The checks a change needs, the same on this machine and in CI (.github/workflows/ci.yml).

    ci.py [--full] [--base REF] [--plan] [--step fmt|clippy|test|mailbox|qml ...]

Finds the files the branch changed against `--base` (default: its merge base with origin/main,
with the uncommitted and new files), and from them the crates to check: the changed crates and
every crate that depends on one. Then it runs, in this order, and stops at the first failure:

  fmt     cargo fmt --all --check
  clippy  cargo clippy on those crates, all targets, -D warnings
  test    their tests: cargo nextest (profile ci: one retry, a pass on it is reported as flaky)
  mailbox the mailbox Worker: its tests, that its built file (crates/cloudflare/data) is not old,
          and our JMAP and CalDAV clients and the engine against it, when one of them changed
          (MAILBOX below); needs Node 24 or later
  qml     the QML tests that use what changed (hb.py qmltest --changed), 8 at a time, when QML,
          the kit, the app or the demo data changed; every QML test with --full (nightly)

A change to the build setup (Cargo.toml, Cargo.lock, .cargo/, rust-toolchain.toml, ci.yml, the CI
tools and image) checks everything, as `--full` does. A file outside the crates (docs, packaging) checks only fmt.
A .qml file runs no Rust job: the QML tests read QML from the source folders.
`--plan` prints the plan and runs nothing (in a workflow it also sets the step output `qt`:
the change needs Qt); `--step` runs only the named steps. `--no-qt` leaves
out the crates that build Qt's C++ (cxx-qt), the crates that use them and the QML tests: GitHub's
own runner, which checks pull requests from forks, has no Qt.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Their tst_*.qml run in the qml step: the kit, the app and the demo data the app tests show.
QML = {"hyperbox", "hyperbox-ui", "hyperbox-demo"}
EVERYTHING = ("Cargo.toml", "Cargo.lock", ".cargo/", ".config/nextest.toml", "rust-toolchain.toml",
              ".github/workflows/ci.yml", "tools/ci.py", "tools/hb.py", "packaging/ci/")
STEPS = ("fmt", "clippy", "test", "mailbox", "qml")
MAILBOX = ("services/mailbox/", "crates/cloudflare/", "crates/jmap/", "crates/caldav/", "crates/sync/", "crates/backends/",
           "crates/providers/src/cloudflare.rs", "crates/conformance/src/calendar_suite.rs", "crates/conformance/tests/cloudflare_")
# The client's tests do nothing without the server, so a server that does not start fails the step.
MAILBOX_CHECKS = """node --test 'services/mailbox/test/*.test.ts'
node services/mailbox/build.ts --check
env=$(node services/mailbox/test/serve.ts up)
eval "$env"
trap "kill $HYPERBOX_MAILBOX_PID" EXIT
cargo test -p hyperbox-conformance --test cloudflare_reminders --test cloudflare_calendar --test cloudflare_invitations
cargo test -p hyperbox-jmap --test cloudflare"""


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


def changed_files(base):
    base = base or git("merge-base", "HEAD", "origin/main").strip()
    return sorted(set(git("diff", "--name-only", base).split() + git("ls-files", "--others", "--exclude-standard").split()))


def workspace():
    """Each package's folder, the packages that use each one (every dependency kind), and the
    packages that build Qt's C++."""
    # Metadata runs no rustc: the wrapper in .cargo/config.toml (sccache) may not exist here.
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT, check=True,
        capture_output=True, text=True, env={**os.environ, "CARGO_BUILD_RUSTC_WRAPPER": ""}).stdout)
    dirs = {p["name"]: Path(p["manifest_path"]).parent.relative_to(ROOT) for p in meta["packages"]}
    users = {name: set() for name in dirs}
    for p in meta["packages"]:
        for d in p["dependencies"]:
            if d.get("path") and d["name"] in users and d["name"] != p["name"]:
                users[d["name"]].add(p["name"])
    qt = {p["name"] for p in meta["packages"] if any(d["name"] == "cxx-qt-build" for d in p["dependencies"])}
    return dirs, users, closure(qt, users)


def closure(names, users):
    """The packages and every package that uses one of them."""
    found, todo = set(), list(names)
    while todo:
        name = todo.pop()
        if name not in found:
            found.add(name)
            todo.extend(users[name])
    return found


def owner(path, dirs):
    """The deepest package whose folder holds the file, or None."""
    hits = [(len(d.parts), name) for name, d in dirs.items() if Path(path).is_relative_to(d)]
    return max(hits)[1] if hits else None


def is_qml(path):
    return path.endswith(".qml") or "/qml/" in path


def plan(files, full, no_qt=False):
    dirs, users, qt = workspace()
    full = full or any(f == e or (e.endswith("/") and f.startswith(e)) for f in files for e in EVERYTHING)
    owned = {f: o for f in files if (o := owner(f, dirs))}
    qml_only = {o for f, o in owned.items() if is_qml(f)}
    changed = set(dirs) if full else {o for f, o in owned.items() if not is_qml(f)}
    crates = closure(changed, users) - (qt if no_qt else set())
    qml = not no_qt and bool((closure(changed, users) | qml_only) & QML)
    mailbox = full or any(f.startswith(MAILBOX) for f in files)
    return {"full": full, "crates": sorted(crates), "mailbox": mailbox, "qml": qml, "qt": qml or bool(crates & qt)}


def run(step, cmd, env=None):
    print(f"ci: {step}: {' '.join(cmd)}", flush=True)
    start = time.monotonic()
    code = subprocess.run(cmd, cwd=ROOT, env={**os.environ, **(env or {})}).returncode
    print(f"ci: {step}: {'passed' if code == 0 else f'FAILED (exit {code})'} in {time.monotonic() - start:.0f} s", flush=True)
    return code == 0


def need_node():
    """Stops when there is no Node that runs TypeScript and can take its types out."""
    found = shutil.which("node") and subprocess.run(["node", "--version"], capture_output=True, text=True, check=True).stdout.strip()
    if not found or int(found.lstrip("v").split(".")[0]) < 24:
        sys.exit(f"ci: mailbox needs Node 24 or later (found: {found or 'none'}); install it, then run again")


def packages(crates):
    return [a for c in crates for a in ("-p", c)]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--base")
    parser.add_argument("--plan", action="store_true")
    parser.add_argument("--step", action="append", choices=STEPS)
    parser.add_argument("--no-qt", action="store_true")
    args = parser.parse_args()
    files = changed_files(args.base)
    p = plan(files, args.full, args.no_qt)
    steps = args.step or STEPS
    print(f"ci: {len(files)} changed files; {'everything' if p['full'] else f'{len(p['crates'])} crates'}:"
          f" {' '.join(p['crates']) or '(none)'};"
          f" mailbox: {'yes' if p['mailbox'] else 'no'}; QML tests: {'yes' if p['qml'] else 'no'}", flush=True)
    if args.plan:
        # The workflow picks the runner from it: only ours has Qt.
        if output := os.environ.get("GITHUB_OUTPUT"):
            with open(output, "a") as f:
                f.write(f"qt={'true' if p['qt'] else 'false'}\n")
        return
    if p["mailbox"] and "mailbox" in steps:
        need_node()
    # The QML tests are the qml step's (hb.py: 8 at a time, each on its own bus), not cargo's.
    nextest = shutil.which("cargo-nextest")
    # GitHub's runner (`--no-qt`) leaves out the Rust tests of speed (`…_within_N_ms`,
    # `…_under_N_ms`: it is too slow for them) and the native crash tests: on its Ubuntu the
    # unwinder in the signal handlers wrote no report or crashed (they pass on Arch, where the gate
    # runs them; docs/ci.md, Known gap).
    quick = r" and not test(/_(within|under)_\d+_ms$/) and not binary_id(hyperbox-crash::native)"
    tests = "not test(qml_tests)" + (quick if args.no_qt else "")
    test = (["cargo", "nextest", "run", "--profile", "ci", *packages(p["crates"]), "-E", tests]
            if nextest else ["cargo", "test", *packages(p["crates"]), "--", "--skip", "qml_tests"])
    # A pull request runs the QML tests that use what changed; the nightly run runs all of them
    # (docs/ci.md: on the shared runner a few of the 339 hit timing races in each full run).
    qml = ["python3", "tools/hb.py", "qmltest", "--retry", "--all" if p["full"] else "--changed"]
    if sys.platform == "linux":
        # Tests that start the app's host need a display and a session bus (single_instance); the
        # desktop's GLX on Xwayland fails on and off ("Failed to create temporary context").
        if shutil.which("xvfb-run"):
            test, qml = ["xvfb-run", "-a", *test], ["xvfb-run", "-a", *qml]
        if shutil.which("dbus-run-session"):
            test = ["dbus-run-session", "--", *test]
    todo = {
        "fmt": ["cargo", "fmt", "--all", "--check"],
        "clippy": p["crates"] and ["cargo", "clippy", *packages(p["crates"]), "--all-targets", "--", "-D", "warnings"],
        "test": p["crates"] and test,
        "mailbox": p["mailbox"] and ["bash", "-euc", MAILBOX_CHECKS],
        "qml": p["qml"] and qml,
    }
    for step in steps:
        if not todo[step]:
            print(f"ci: {step}: nothing to check", flush=True)
        elif not run(step, todo[step], {"HYPERBOX_CI_BASE": args.base or ""}):
            sys.exit(f"ci: {step} failed")
    print("ci: all checks passed")


if __name__ == "__main__":
    main()
