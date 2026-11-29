#!/usr/bin/env python3
"""Which CI jobs a change needs (.github/workflows/ci.yml, the orchestrate job).

    ci_plan.py [--full] [changed file ...]

Reads the changed files (arguments, or one per line on stdin) and the workspace (cargo metadata),
and prints `key=value` lines for $GITHUB_OUTPUT:
  rust    true when a crate changed: the Rust jobs run
  plain   `-p` arguments: the changed crates without Qt and their reverse dependencies
  qt      `-p` arguments: the same for the Qt crates (hyperbox, hyperbox-ui)
  filter  the nextest filterset: rdeps() of each changed crate, or all()
  qml     true when the QML tests run (the UI kit, the app or the demo data changed)
A change to the build setup (Cargo.toml, Cargo.lock, .cargo/, the CI files) runs everything. A
file outside the crates (docs, product, design, packaging, services) runs no Rust job. A QML file
(a .qml, or anything in a qml/ folder) runs only the qml job: the tests read QML from the source
folders, and a new QML file is also a change to its crate's build.rs.
"""

import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
QT = {"hyperbox", "hyperbox-ui"}
# Not product code (crates/spikes/html): never checked.
SKIP = {"hyperbox-html-spike"}
# Their tst_*.qml run in the qml job: the kit, the app and the demo data that the app tests show.
QML = {"hyperbox", "hyperbox-ui", "hyperbox-demo"}
EVERYTHING = ("Cargo.toml", "Cargo.lock", ".cargo/", ".config/nextest.toml", "rust-toolchain",
              ".github/workflows/ci.yml", "tools/ci_plan.py", "tools/hb.py", "packaging/ci/")


def workspace():
    """Each package's folder, and the packages that depend on each one (every dependency kind)."""
    # Metadata runs no rustc; the wrapper in .cargo/config.toml (sccache) may not exist here.
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT, check=True,
        capture_output=True, text=True, env={**os.environ, "CARGO_BUILD_RUSTC_WRAPPER": ""}).stdout)
    dirs = {p["name"]: Path(p["manifest_path"]).parent.relative_to(ROOT) for p in meta["packages"]}
    users = {name: set() for name in dirs}
    for p in meta["packages"]:
        for d in p["dependencies"]:
            if d.get("path") and d["name"] in users and d["name"] != p["name"]:
                users[d["name"]].add(p["name"])
    return dirs, users


def owner(path, dirs):
    """The deepest package whose folder holds the file, or None."""
    hits = [(len(d.parts), name) for name, d in dirs.items() if Path(path).is_relative_to(d)]
    return max(hits)[1] if hits else None


def is_qml(path):
    return path.endswith(".qml") or "/qml/" in path


def plan(files, full):
    dirs, users = workspace()
    full = full or any(f == e or (e.endswith("/") and f.startswith(e)) for f in files for e in EVERYTHING)
    owned = {f: o for f in files if (o := owner(f, dirs))}
    qml_only = {o for f, o in owned.items() if is_qml(f)}
    changed = (set(dirs) if full else {o for f, o in owned.items() if not is_qml(f)}) - SKIP
    affected, todo = set(), list(changed)
    while todo:
        name = todo.pop()
        if name not in affected:
            affected.add(name)
            todo.extend(users[name])
    affected -= SKIP

    def packages(names):
        return " ".join(f"-p {n}" for n in sorted(names))

    return {
        "rust": str(bool(affected)).lower(),
        "plain": packages(affected - QT),
        "qt": packages(affected & QT),
        "filter": "all()" if full else " | ".join(f"rdeps(={n})" for n in sorted(changed)) or "none()",
        "qml": str(bool((changed | qml_only) & QML)).lower(),
    }


def main():
    args = sys.argv[1:]
    full = "--full" in args
    files = [a for a in args if a != "--full"] or ([] if full else sys.stdin.read().split())
    for key, value in plan(files, full).items():
        print(f"{key}={value}")


if __name__ == "__main__":
    main()
