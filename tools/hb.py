#!/usr/bin/env python3
"""Fast Hyperbox dev loop: compile only what the change needs, and skip cargo for QML.

    hb check [crate ...]          cargo check --tests for the crates you changed (default: from git)
    hb build [app|capture|bench]  build only these binaries (default: app)
    hb test <crate> [filter]      cargo test -p <crate> [filter]
    hb qmltest <tst_Name> ...     run QML tests from the source tree, several at once: no cargo build
    hb qmltest --changed          the tests that use what the branch changed (the dev loop)
    hb qmltest --all              every QML test but the `// nightly` ones (HYPERBOX_QML_JOBS or -j N: how many at once)
    hb qmltest --nightly          every QML test, the speed tests marked `// nightly` too
    hb qmltest --retry ...        a failed test runs up to twice more, alone: a pass then is flaky, not failed
    hb gate [--full]              the checks CI runs, on what the branch changed (tools/ci.py)
    hb capture <file.qml> <out.png> [w h theme]   screenshot a driver, QML from the source tree
    hb run [args]                 start the app (default --demo), QML from the source tree
    hb run --fresh                the real app with no account (first-run setup), in a new temp
                                  folder with its own keyring: your data and keyring stay untouched

QML tests and captures run on a private D-Bus session: a Hyperbox that already runs on the desktop
owns the app's bus name, and a second copy waited for it until its time limit (33 min lost once).
`hb run` sees only xdg-desktop-portal on the desktop's bus (file dialogs, links), owns no name.
They read QML from crates/*/qml (HYPERBOX_QML_SOURCE=1, debug builds), so a QML edit needs
no build: run the command again. They build the binary once if it is missing. Rust edits need
`hb build`. Every cargo run is niced and uses 4 jobs, and prints its time.
On macOS there is no bus, and `hb run` starts the binary inside its dev app bundle
(target/debug/Hyperbox Devel.app), so notifications, the Keychain and the Dock work as installed.

Every command first compares Qt's version with target/qt-version: after a Qt upgrade it cleans
the packages that compile Qt's headers, so no build links C++ of two Qt versions.
"""

import itertools
import json
import re
import os
import shutil
import socket as sock
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINS = {"app": "hyperbox", "capture": "hyperbox-capture", "bench": "hyperbox-bench"}
CARGO_ENV = {**os.environ, "CARGO_BUILD_JOBS": os.environ.get("CARGO_BUILD_JOBS", "4")}
MACOS = sys.platform == "darwin"

# Lines that are not test failures; the same lists as crates/app/tests/qml.rs.
NOT_FAILURES = (
    # Qt still built an item in the background (an asynchronous Loader) when the test ended and
    # its window went. A slow machine builds longer; the app drops the item in the same way.
    "Object or context destroyed during incubation",
    "This plugin does not support createPlatformVulkanInstance",
    "QVulkanInstance: Failed to initialize Vulkan",
    "GBM is not supported with the current configuration and Vulkan is not available. Fallback to software rendering.",
    "GPUInfo not initialized on GpuInfoUpdate",
    "GLX: No XCB Connection.",
    # The offscreen platform cannot raise a window (AddAccount asks when Google answers).
    "This plugin does not support raise()",
    # Nor pass on size hints: Main's minimum width changes when the shell loads, after the window
    # shows (the store opens on the worker).
    "This plugin does not support propagateSizeHints()",
    "Sandboxing disabled by user.",
    # A web view removed while Chromium still hands it a frame (HtmlBody's view leaves a card that
    # goes far): the frame was for a view that is gone.
    "SharedImageManager::ProduceMemory: Trying to Produce a Memory representation from a non-existent mailbox.",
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
    if MACOS and name == "app":
        return mac_bundle(path)
    return path


def profile_name():
    """The build's dev profile (crates/core/build.rs): HYPERBOX_PROFILE, else the project's .env, else Devel."""
    chosen = os.environ.get("HYPERBOX_PROFILE")
    env_file = ROOT / ".env"
    if chosen is None and env_file.exists():
        for line in env_file.read_text().splitlines():
            key, sep, value = line.partition("=")
            if sep and key.strip() == "HYPERBOX_PROFILE":
                chosen = value.strip().strip("'\"")
    chosen = (chosen or "").strip()
    return "" if chosen == "release" else chosen or "Devel"


def mac_bundle(path):
    """The debug binary in its own app bundle (packaging/macos/bundle.py): macOS gives notifications, the
    Keychain's app name and the Dock icon only to a bundle. Made again when the binary changed."""
    profile = profile_name()
    app = path.parent / (f"Hyperbox {profile}.app" if profile else "Hyperbox.app")
    exe = app / "Contents" / "MacOS" / "hyperbox"
    if not exe.exists() or exe.stat().st_mtime < path.stat().st_mtime:
        cmd = [sys.executable, ROOT / "packaging/macos/bundle.py", path, app, "--version", "0.0.0-dev"]
        subprocess.run([*cmd, *(["--dev", profile] if profile else [])], check=True, stdout=subprocess.DEVNULL)
    return exe


PRIVATE_BUS = ["dbus-run-session", f"--config-file={ROOT / 'tools/dbus/session.conf'}", "--"]


def run_private(cmd, env, stderr=None, timeout=None):
    """Runs `cmd` on its own D-Bus session (Linux; macOS has no bus); on timeout kills it with the bus
    services it started."""
    bus = [] if MACOS else PRIVATE_BUS
    proc = subprocess.Popen([*bus, *cmd], env=env, stdout=subprocess.DEVNULL if stderr else None,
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


def run_app(cmd, env):
    """Runs the app for a person to use. On Linux it gets a filtered view of the desktop's session
    bus (xdg-dbus-proxy) that lets through only xdg-desktop-portal: file dialogs are the desktop's
    own (on the private bus Qt draws its fallback dialog), and links open through the portal. It
    owns no name and reaches no keyring, notifications or tray, as on the private bus. Without the
    proxy or a desktop bus, it runs on the private bus."""
    desktop_bus = os.environ.get("DBUS_SESSION_BUS_ADDRESS")
    proxy_bin = shutil.which("xdg-dbus-proxy")
    if MACOS or not desktop_bus or not proxy_bin:
        return run_private(cmd, env)
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR") or tempfile.gettempdir())
    for old in runtime.glob("hyperbox-bus-*"):
        # A killed hb.py leaves its folder; its proxy is gone, so nothing answers on the socket.
        if time.time() - old.stat().st_mtime < 10:
            continue
        with sock.socket(sock.AF_UNIX) as probe:
            if probe.connect_ex(str(old / "bus")) != 0:
                shutil.rmtree(old, ignore_errors=True)
    folder = Path(tempfile.mkdtemp(prefix="hyperbox-bus-", dir=runtime))
    socket = folder / "bus"
    # The proxy stops when this process ends and its end of the socket pair closes, a killed hb.py too.
    keep, alive = sock.socketpair()
    proxy = subprocess.Popen([proxy_bin, f"--fd={alive.fileno()}", desktop_bus, str(socket), "--filter",
                              "--talk=org.freedesktop.portal.Desktop"], pass_fds=[alive.fileno()],
                             start_new_session=True)
    alive.close()
    try:
        for _ in range(100):
            if socket.exists() or proxy.poll() is not None:
                break
            time.sleep(0.02)
        if not socket.exists():
            print("hb: xdg-dbus-proxy did not start; using the private bus", file=sys.stderr)
            return run_private(cmd, env)
        app = subprocess.Popen(cmd, env={**env, "DBUS_SESSION_BUS_ADDRESS": f"unix:path={socket}"},
                               start_new_session=True)
        try:
            return app.wait()
        except KeyboardInterrupt:
            # Its own session gets no Ctrl+C from the terminal: stop the app with it.
            os.killpg(app.pid, 15)
            app.wait()
            return 130
    finally:
        keep.close()
        proxy.terminate()
        proxy.wait()
        shutil.rmtree(folder, ignore_errors=True)


# A dev run never sends usage analytics (docs/adr/0026): the app shows its switch off and disabled.
NO_ANALYTICS = {"HYPERBOX_NO_ANALYTICS": "1"}


def qml_env(extra=()):
    # The caller's logging rules stay (`QT_LOGGING_RULES=hyperbox.page.debug=true` times each mail's layout).
    rules = ";".join(filter(None, [os.environ.get("QT_LOGGING_RULES"), "qml.info=false"]))
    return {**os.environ, "HYPERBOX_QML_SOURCE": "1", "QT_LOGGING_RULES": rules, **dict(extra)}


def run_fresh(meta):
    """The real app as on a new computer: its home folder, the desktop's folders and a GNOME
    keyring in a temp folder. The private bus has no keyring, and the desktop's keyring holds the
    real accounts' passwords. On macOS the Keychain is the system's: only the home folder is new."""
    home = Path(tempfile.mkdtemp(prefix="hyperbox-fresh-"))
    if MACOS:
        print(f"hb: fresh profile in {home} (delete it when done)", file=sys.stderr)
        sys.exit(run_private([binary("app", meta)], qml_env({**NO_ANALYTICS, "HYPERBOX_HOME": str(home)})))
    for d in ("data", "config", "cache", "keyring"):
        (home / d).mkdir()
    print(f"hb: fresh profile in {home} (delete it when done)", file=sys.stderr)
    # The keyring's unlock password protects only this temp keyring.
    script = ('printf scratch | gnome-keyring-daemon --foreground --unlock --components=secrets '
              f'--control-directory="{home}/keyring" >/dev/null 2>&1 & "$0"; s=$?; '
              f'pkill -f "^gnome-keyring-daemon .*--control-directory={home}/keyring"; exit $s')
    env = qml_env({**NO_ANALYTICS, **{f"XDG_{d.upper()}_HOME": str(home / d) for d in ("data", "config", "cache")},
                   "HYPERBOX_HOME": str(home / "hyperbox")})
    sys.exit(run_private(["sh", "-c", script, binary("app", meta)], env))


TEST_DIRS = (ROOT / "crates/ui/tests", ROOT / "crates/app/tests/qml")


def find_test(name):
    stem = name.removesuffix(".qml")
    for d in TEST_DIRS:
        if (d / f"{stem}.qml").exists():
            return d / f"{stem}.qml"
    sys.exit(f"hb: no test {stem}.qml in crates/ui/tests or crates/app/tests/qml")


def all_tests():
    return sorted((t for d in TEST_DIRS for t in d.glob("tst_*.qml")), key=lambda t: t.name)


def directives(test):
    """The test's leading `// ` lines: `env: KEY=VALUE`, `args: --flag`, `serial`, `nightly` and
    `quarantine: <why>` (crates/app/tests/qml.rs, docs/ci.md)."""
    return [l.removeprefix("// ") for l in itertools.takewhile(lambda l: l.startswith("// "), test.read_text().splitlines())]


def qml_code(path):
    """A QML file without its comments and strings: a type named only in a comment or in a
    string (a log line, an object name) is not used there. A string that loads a QML file
    ("qrc:/…/Main.qml") keeps the file's type."""
    def keep(m):
        file = re.search(r"(\w+)\.qml[\"']$", m.group(0))
        return f" {file.group(1)} " if file else " "
    text = path.read_text(errors="replace")
    return re.sub(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'', keep, text, flags=re.S)


def registered_types(path):
    """The QML types a Rust or C++ file registers: a cxx-qt `#[qml_element]` (its `type Name =`
    line), or a C++ class with QML_ELEMENT or QML_NAMED_ELEMENT(Name). A C++ source file
    registers what its header does."""
    if path.suffix in (".cpp", ".mm"):
        path = path.with_suffix(".h")
    if not path.exists():
        return set()
    text = path.read_text(errors="replace")
    if path.suffix == ".rs":
        # The attributes right above each `type Name =`, without the comments between them.
        code = re.sub(r"//[^\n]*", "", text)
        found = set()
        for m in re.finditer(r"\btype\s+(\w+)\s*=", code):
            start = max(code.rfind(c, 0, m.start()) for c in ";{}")
            if "#[qml_element]" in code[start + 1:m.start()]:
                found.add(m.group(1))
        return found
    named = set(re.findall(r"QML_NAMED_ELEMENT\((\w+)\)", text))
    return named | set(re.findall(r"class\s+(?:\w+\s+)?(\w+)\b[^;{]*\{(?:(?!\bclass\b).)*?\bQML_(?:ELEMENT|SINGLETON)\b", text, flags=re.S))


def changed_types(files):
    """The QML types behind the changed files. A QML file is its type (Format.qml: Format). A Rust
    or C++ file is the types it registers; an app Rust file that registers none is the types of
    the app files that use its module. Other crates' Rust has its own tests and no QML type."""
    types = {Path(f).stem for f in files if f.endswith(".qml") and not Path(f).name.startswith("tst_")}
    app = ROOT / "crates/app/src"
    for f in files:
        path = ROOT / f
        if path.suffix not in (".rs", ".h", ".cpp", ".mm") or "/tests/" in f or not path.exists():
            continue
        found = registered_types(path)
        if not found and path.suffix == ".rs" and path.is_relative_to(app):
            module = re.compile(rf"\b{re.escape(path.stem)}::")
            for user in app.rglob("*.rs"):
                if user != path and module.search(user.read_text(errors="replace")):
                    found |= registered_types(user)
        types |= found
    return types


def changed_tests():
    """The tests that use a type the branch changed, or a QML type that uses one (one step out).
    A changed test always runs; a change to the demo data runs every test. The base is the
    branch's merge base with origin/main, or HYPERBOX_CI_BASE (CI's main)."""
    base = os.environ.get("HYPERBOX_CI_BASE") or subprocess.run(
        ["git", "merge-base", "HEAD", "origin/main"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    files = subprocess.run(["git", "diff", "--name-only", base], cwd=ROOT, capture_output=True, text=True).stdout.split()
    files += subprocess.run(["git", "ls-files", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True).stdout.split()
    if any(f.startswith("crates/demo/") for f in files):
        return all_tests()
    tests = {Path(f).name for f in files if Path(f).name.startswith("tst_") and f.endswith(".qml")}
    types = changed_types(files)
    word = lambda names: re.compile(r"\b(" + "|".join(map(re.escape, sorted(names))) + r")\b")
    if types:
        used = word(types)
        qml = [q for c in (ROOT / "crates").glob("*/qml") for q in c.rglob("*.qml")]
        types |= {q.stem for q in qml if used.search(qml_code(q))}
        named = word(types)
        tests |= {t.name for t in all_tests() if named.search(qml_code(t))}
    return [t for t in all_tests() if t.name in tests]


def run_test(capture, test):
    d = directives(test)
    # Each leading `// env: KEY=VALUE` line sets a variable for the run, and `// args: --flag`
    # gives the host a flag of the app (crates/app/tests/qml.rs).
    env = [l.removeprefix("env: ").strip().split("=", 1) for l in d if l.startswith("env: ")]
    args = [a for l in d if l.startswith("args: ") for a in l.removeprefix("args: ").split()]
    with tempfile.TemporaryDirectory() as scratch:
        start = time.monotonic()
        log = Path(scratch) / "stderr.log"  # a file, not a pipe: bus services keep a pipe open
        with log.open("w") as err:
            cmd = [capture, f"file://{test}", str(Path(scratch) / "out.png"), "1280", "800", *args]
            # Errors only, as the logger printed before the log file: the app's info and
            # warning lines (a private bus has no tray or keyring) are not test failures.
            code = run_private(cmd, {**qml_env([("RUST_LOG", "error"), *env]), "TMPDIR": scratch},
                               stderr=err, timeout=90)
        took = time.monotonic() - start
        stderr = log.read_text(errors="replace")
        if code is None:
            code, stderr = -1, f"killed: still running after 90 s\n{stderr}"
    lines = [l for l in stderr.splitlines() if l.strip() and not any(n in l for n in NOT_FAILURES)]
    return test, code, lines, took


def qml_jobs():
    """Tests at once: they mostly wait on timers and animations, not the CPU. Half the cores, at
    most 8, leaves room for a build; HYPERBOX_QML_JOBS sets it (1: one at a time)."""
    return int(os.environ.get("HYPERBOX_QML_JOBS") or max(1, min(8, (os.cpu_count() or 2) // 2)))


def qmltest(names, meta):
    jobs = qml_jobs()
    if names and names[0] in ("-j", "--jobs"):
        jobs, names = int(names[1]), names[2:]
    retry = "--retry" in names
    names = [n for n in names if n != "--retry"]
    # A test of speed (`// nightly`) depends on the machine's load: it runs at night, not at each merge.
    if names == ["--changed"]:
        tests = [t for t in changed_tests() if "nightly" not in directives(t)]
        print(f"hb: {len(tests)} tests use the changed files: {' '.join(t.stem for t in tests) or '(none)'}")
    elif names == ["--all"]:
        tests = [t for t in all_tests() if "nightly" not in directives(t)]
    elif names == ["--nightly"]:
        tests = all_tests()
    else:
        tests = [find_test(n) for n in names]
    capture = binary("capture", meta)
    # A test that times motion on the wall clock marks itself `// serial`: it runs alone, after the rest.
    serial = [t for t in tests if "serial" in directives(t)]
    start, results = time.monotonic(), []

    def report(result):
        test, code, lines, took = result
        ok = code == 0 and not lines
        results.append((test, ok, took))
        # A test that exits 0 fails on what it printed: a QML warning is a bug (crates/app/tests/qml.rs).
        why = "" if ok else f"  ({'killed' if code == -1 else f'exit {code}'}, {len(lines)} stderr line{'s'[:len(lines) != 1]}; a warning is a failure)"
        print(f"{'pass' if ok else 'FAIL'}  {test.name}  {took:.1f} s{why}", flush=True)
        for line in lines:
            print(f"      {line}")

    with ThreadPoolExecutor(jobs) as pool:
        for done in as_completed([pool.submit(run_test, capture, t) for t in tests if t not in serial]):
            report(done.result())
    for test in serial:
        report(run_test(capture, test))
    failed = [t.name for t, ok, _ in results if not ok]
    # A test marked `// quarantine: <why>` fails on some machines for a known reason (docs/ci.md):
    # it still runs, and its failure is printed, but it fails no run. Fix it and lift the mark.
    quarantined = [n for n in failed if any(d.startswith("quarantine") for d in directives(find_test(n)))]
    failed = [n for n in failed if n not in quarantined]
    flaky = []
    if retry and failed:
        # Alone, with no other test's load, up to twice: a test that passes now failed on timing,
        # not on the code.
        print(f"hb: running the {len(failed)} failed tests again, one at a time", flush=True)
        for name in list(failed):
            for _ in range(2):
                test, code, lines, took = run_test(capture, find_test(name))
                if code == 0 and not lines:
                    failed.remove(name)
                    flaky.append(name)
                    break
    if len(results) > 1:
        slow = sorted(results, key=lambda r: -r[2])[:5]
        print(f"hb: {len(results)} tests, {len(failed)} failed, {time.monotonic() - start:.0f} s with {jobs} at once;"
              f" slowest: {', '.join(f'{t.stem} {took:.0f} s' for t, _, took in slow)}")
    for name in flaky:
        print(f"hb: FLAKY {name} (failed with the others, passed alone)")
    for name in quarantined:
        print(f"hb: QUARANTINED {name} failed (docs/ci.md: it fails no run until it is fixed)")
    for name in failed:
        print(f"hb: FAIL {name}")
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
    elif cmd == "gate":
        sys.exit(subprocess.run([sys.executable, str(ROOT / "tools/ci.py"), *rest], cwd=ROOT).returncode)
    elif cmd == "capture" and len(rest) >= 2:
        qml = Path(rest[0]).resolve()
        sys.exit(run_private([binary("capture", meta), f"file://{qml}", *rest[1:]], qml_env()))
    elif cmd == "run" and rest == ["--fresh"]:
        run_fresh(meta)
    elif cmd == "run":
        sys.exit(run_app([binary("app", meta), *(rest or ["--demo"])], qml_env(NO_ANALYTICS)))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
