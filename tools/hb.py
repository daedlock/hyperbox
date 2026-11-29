#!/usr/bin/env python3
"""Fast Hyperbox dev loop: compile only what the change needs, and skip cargo for QML.

    hb check [crate ...]          cargo check --tests for the crates you changed (default: from git)
    hb build [app|capture|bench]  build only these binaries (default: app)
    hb test <crate> [filter]      cargo test -p <crate> [filter]
    hb qmltest <tst_Name> ...     run QML tests from the source tree: no cargo build
    hb qmltest --all [-j N] [--shard I/M]   every tst_*.qml, N at a time (default: the CPU count);
                                  with --shard, only every M-th from the I-th (CI's runners)
    hb capture <file.qml> <out.png> [w h theme]   screenshot a driver, QML from the source tree
    hb run [args]                 start the app (default --demo), QML from the source tree
    hb run --fresh                the real app with no account (first-run setup), in a new temp
                                  folder with its own keyring: your data and keyring stay untouched

QML commands run on a private D-Bus session: a Hyperbox that already runs on the desktop owns the
app's bus name, and a second copy waited for it until its time limit (33 min lost in HB-268).
They read QML from crates/*/qml (HYPERBOX_QML_SOURCE=1, debug builds), so a QML edit needs
no build: run the command again. They build the binary once if it is missing. Rust edits need
`hb build`. Every cargo run is niced and uses 4 jobs, and prints its time.

Every command first compares Qt's version with target/qt-version: after a Qt upgrade it cleans
the packages that compile Qt's headers, so no build links C++ of two Qt versions.
"""

import json
import os
from concurrent.futures import ThreadPoolExecutor
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINS = {"app": "hyperbox", "capture": "hyperbox-capture", "bench": "hyperbox-bench"}
CARGO_ENV = {**os.environ, "CARGO_BUILD_JOBS": os.environ.get("CARGO_BUILD_JOBS", "4")}

# Lines that are not test failures: how Qt WebEngine starts without a GPU (tst_Reader; the GLX line
# on Xvfb), Chromium as root in CI's container, and a private bus with no tray host.
NOT_FAILURES = (
    "This plugin does not support createPlatformVulkanInstance",
    "QVulkanInstance: Failed to initialize Vulkan",
    "GBM is not supported with the current configuration and Vulkan is not available. Fallback to software rendering.",
    "GPUInfo not initialized on GpuInfoUpdate",
    "GLX: No XCB Connection.",
    "Sandboxing disabled by user.",
    "hyperbox: no tray icon: ",
)


def cargo(*args):
    start = time.monotonic()
    code = subprocess.run(["nice", "-n", "15", "cargo", *args], cwd=ROOT, env=CARGO_ENV).returncode
    print(f"hb: cargo {' '.join(args)}: {time.monotonic() - start:.0f} s", file=sys.stderr)
    if code:
        sys.exit(code)


def qt_packages(root):
    """The packages whose build script compiles C++ with Qt's headers (through cxx-qt-build)."""
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1"], cwd=root, capture_output=True, text=True, check=True
    ).stdout
    return sorted(
        p["name"]
        for p in json.loads(out)["packages"]
        if any(d["name"] == "cxx-qt-build" and d["kind"] == "build" for d in p["dependencies"])
    )


def match_qt(root, target):
    """Cleans the packages that compile Qt's headers when Qt changed after target/ was built.

    Cargo runs a build script again only when its own inputs change, so after a Qt upgrade the
    objects of the old headers stay and link with new ones: one inline Qt class in two layouts.
    The thread list crashed in QList::append that way (2026-11-28: Qt 6.11 objects in cxx-qt-lib,
    Qt 6.12 objects in the app)."""
    qmake = os.environ.get("QMAKE", "qmake6")  # the qmake that cxx-qt's build scripts use
    version = subprocess.run([qmake, "-query", "QT_VERSION"], capture_output=True, text=True, check=True).stdout.strip()
    stamp = Path(target) / "qt-version"
    built = stamp.read_text().strip() if stamp.exists() else "an unknown Qt"
    if built == version:
        return
    if (Path(target) / "debug").exists():
        packages = qt_packages(root)
        print(f"hb: Qt is {version}, target/ has C++ of {built}: cleaning {' '.join(packages)}", file=sys.stderr)
        subprocess.run(["cargo", "clean", "-q", *(a for p in packages for a in ("-p", p))], cwd=root, check=True)
    stamp.parent.mkdir(parents=True, exist_ok=True)
    stamp.write_text(f"{version}\n")


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    return json.loads(out)


def changed_crates(meta):
    """Packages with a file changed against origin/main: committed, staged, unstaged or new."""
    base = subprocess.run(["git", "merge-base", "HEAD", "origin/main"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    files = subprocess.run(["git", "diff", "--name-only", base], cwd=ROOT, capture_output=True, text=True).stdout.split()
    files += subprocess.run(
        ["git", "ls-files", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True
    ).stdout.split()
    dirs = {p["name"]: Path(p["manifest_path"]).parent for p in meta["packages"]}
    hits = set()
    for f in files:
        path = (ROOT / f).resolve()
        owners = [(len(d.parts), name) for name, d in dirs.items() if path.is_relative_to(d)]
        if owners:
            hits.add(max(owners)[1])  # the deepest package that holds the file
    return sorted(hits)


def binary(name, meta):
    path = Path(meta["target_directory"]) / "debug" / BINS[name]
    if not path.exists():
        cargo("build", "-p", "hyperbox", "--bin", BINS[name])
    return path


PRIVATE_BUS = ["dbus-run-session", f"--config-file={ROOT / 'tools/dbus/session.conf'}", "--"]


def run_private(cmd, env, stderr=None, timeout=None):
    """Runs `cmd` on its own D-Bus session; on timeout kills it with the bus services it started."""
    proc = subprocess.Popen([*PRIVATE_BUS, *cmd], env=env, stdout=subprocess.DEVNULL if stderr else None,
                            stderr=stderr, start_new_session=True)
    try:
        return proc.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, 9)
        proc.wait()
        return None
    except KeyboardInterrupt:
        # Its own session gets no Ctrl+C from the terminal: stop the app with it.
        os.killpg(proc.pid, 15)
        proc.wait()
        return 130


def qml_env(extra=()):
    return {**os.environ, "HYPERBOX_QML_SOURCE": "1", "QT_LOGGING_RULES": "qml.info=false", **dict(extra)}


def run_fresh(meta):
    """The real app as on a new computer: data, settings and a GNOME keyring in a temp folder.
    The private bus has no keyring, and the desktop's keyring holds the real accounts' passwords."""
    home = Path(tempfile.mkdtemp(prefix="hyperbox-fresh-"))
    for d in ("data", "config", "cache", "keyring"):
        (home / d).mkdir()
    print(f"hb: fresh profile in {home} (delete it when done)", file=sys.stderr)
    # The keyring's unlock password protects only this temp keyring.
    script = ('printf scratch | gnome-keyring-daemon --foreground --unlock --components=secrets '
              f'--control-directory="{home}/keyring" >/dev/null 2>&1 & "$0"; s=$?; '
              f'pkill -f "^gnome-keyring-daemon .*--control-directory={home}/keyring"; exit $s')
    env = qml_env({f"XDG_{d.upper()}_HOME": str(home / d) for d in ("data", "config", "cache")})
    sys.exit(run_private(["sh", "-c", script, binary("app", meta)], env))


QML_TESTS = (ROOT / "crates/ui/tests", ROOT / "crates/app/tests/qml")
# A test process that runs longer than this is killed and fails: a layout loop that never leaves
# the GUI thread starves capture.qml's own QML timer (31 minutes in CI, HB-213).
TEST_LIMIT = 90


def find_test(name):
    stem = name.removesuffix(".qml")
    for d in QML_TESTS:
        if (d / f"{stem}.qml").exists():
            return d / f"{stem}.qml"
    sys.exit(f"hb: no test {stem}.qml in crates/ui/tests or crates/app/tests/qml")


def run_qml_test(capture, test):
    """Runs one tst_*.qml; returns (passed, seconds, failure lines). A test passes when it exits 0
    and prints nothing: a failed check, a QML error and a QML warning all print to stderr. A
    first line `// env: KEY=VALUE` sets that variable for the test."""
    first = test.read_text().splitlines()[0] if test.stat().st_size else ""
    env = [first.removeprefix("// env: ").strip().split("=", 1)] if first.startswith("// env: ") else []
    # Its own temp folder: settings and the window state start fresh for every test.
    with tempfile.TemporaryDirectory() as scratch:
        start = time.monotonic()
        log = Path(scratch) / "stderr.log"  # a file, not a pipe: bus services keep a pipe open
        with log.open("w") as err:
            cmd = [capture, f"file://{test}", str(Path(scratch) / "out.png"), "1280", "800"]
            code = run_private(cmd, {**qml_env(env), "TMPDIR": scratch}, stderr=err, timeout=TEST_LIMIT)
        stderr = log.read_text(errors="replace")
        if code is None:
            code, stderr = -1, f"killed: still running after {TEST_LIMIT} s\n{stderr}"
    lines = [l for l in stderr.splitlines() if l.strip() and not l.strip().startswith(NOT_FAILURES)]
    return code == 0 and not lines, time.monotonic() - start, lines


def qmltest(names, meta):
    def option(flag, default):
        nonlocal names
        if flag not in names:
            return default
        i = names.index(flag)
        value, names = names[i + 1], names[:i] + names[i + 2:]
        return value

    jobs = int(option("-j", os.cpu_count() or 2))
    shard, shards = map(int, option("--shard", "1/1").split("/"))
    if names == ["--all"]:
        tests = sorted(t for d in QML_TESTS for t in d.glob("tst_*.qml"))[shard - 1::shards]
    else:
        tests = [find_test(n) for n in names]
    capture = binary("capture", meta)
    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        results = list(pool.map(lambda t: (t, *run_qml_test(capture, t)), tests))
    failed = [r for r in results if not r[1]]
    for test, ok, seconds, lines in results:
        if not ok or len(tests) <= 10:
            print(f"{'pass' if ok else 'FAIL'}  {test.name}  {seconds:.1f} s")
        for line in lines:
            print(f"      {line}")
    if len(tests) > 10:
        slowest = sorted(results, key=lambda r: -r[2])[:5]
        print("slowest: " + ", ".join(f"{t.stem} {s:.1f} s" for t, _, s, _ in slowest))
    print(f"hb: {len(tests) - len(failed)} of {len(tests)} QML tests pass, {jobs} at a time, "
          f"in {time.monotonic() - start:.0f} s")
    sys.exit(1 if failed else 0)


def main():
    args = sys.argv[1:]
    if not args or args[0] in ("-h", "--help"):
        sys.exit(__doc__)
    cmd, rest = args[0], args[1:]
    meta = metadata()
    match_qt(ROOT, meta["target_directory"])
    if cmd == "check":
        crates = rest or changed_crates(meta)
        if not crates:
            sys.exit("hb: no changed crate; name one: hb check <crate>")
        cargo("check", "--tests", *(a for c in crates for a in ("-p", c)))
    elif cmd == "build":
        names = rest or ["app"]
        if unknown := [n for n in names if n not in BINS]:
            sys.exit(f"hb: unknown binary {unknown}; use {list(BINS)}")
        cargo("build", "-p", "hyperbox", *(a for n in names for a in ("--bin", BINS[n])))
    elif cmd == "test" and rest:
        cargo("test", "-p", *rest[:1], *(["--", *rest[1:]] if rest[1:] else []))
    elif cmd == "qmltest" and rest:
        qmltest(rest, meta)
    elif cmd == "capture" and len(rest) >= 2:
        qml = Path(rest[0]).resolve()
        sys.exit(run_private([binary("capture", meta), f"file://{qml}", *rest[1:]], qml_env()))
    elif cmd == "run" and rest == ["--fresh"]:
        run_fresh(meta)
    elif cmd == "run":
        sys.exit(run_private([binary("app", meta), *(rest or ["--demo"])], qml_env()))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
