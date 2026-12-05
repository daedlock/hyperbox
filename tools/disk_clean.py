#!/usr/bin/env python3
"""Free disk space from Hyperbox worktrees. Every agent may run it without asking (owner, 2026-11-20).

It deletes only what git or cargo can make again:
  1. A worktree that is idle, clean, and has all its commits in origin/main: `git worktree remove`.
  2. The target/ of a worktree that is idle for a day (its work stays).
  3. Old test binaries and incremental data in any other target/.
It never touches the main checkout, a worktree that a process uses, uncommitted work or unmerged commits.

    python3 tools/disk_clean.py          # show the plan
    python3 tools/disk_clean.py --apply  # do it
"""

import argparse
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HOUR = 3600
REMOVE_IDLE = 2 * HOUR  # a fresh worktree is clean and "merged" too; give its agent time to start
TARGET_IDLE = 24 * HOUR
PRUNE_AGE = 48 * HOUR


def git(*args, cwd=None):
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)


def worktrees(repo):
    out, path, branch = [], None, None
    for line in git("worktree", "list", "--porcelain", cwd=repo).stdout.splitlines() + [""]:
        if line.startswith("worktree "):
            path = Path(line[9:])
        elif line.startswith("branch "):
            branch = line[7:].removeprefix("refs/heads/")
        elif not line and path:
            out.append((path, branch))
            path, branch = None, None
    return out


def busy_paths():
    """Each path that a process has as its working directory or names in its command line."""
    if not os.path.isdir("/proc"):
        return busy_paths_ps()
    paths = []
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            paths.append(os.readlink(f"/proc/{pid}/cwd"))
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                paths += f.read().decode(errors="replace").split("\0")
        except OSError:
            continue
    return paths


def busy_paths_ps():
    """macOS has no /proc: the working directories come from lsof, the command lines from ps."""
    cwd = subprocess.run(["lsof", "-a", "-d", "cwd", "-Fn"], capture_output=True, text=True).stdout
    paths = [line[1:] for line in cwd.splitlines() if line.startswith("n")]
    cmd = subprocess.run(["ps", "-axww", "-o", "command="], capture_output=True, text=True).stdout
    return paths + cmd.split()


def is_busy(path, busy):
    root = str(path)
    return any(p == root or (root + "/") in p for p in busy)


def last_activity(path, gitdir):
    """Newest of: git index, HEAD log, target/ build dirs. Read before any `git status` touches the index."""
    candidates = [gitdir / "index", gitdir / "logs" / "HEAD", gitdir / "HEAD"]
    target = path / "target"
    if target.is_dir():
        candidates += [d for d in target.iterdir() if d.is_dir()]
    return max((c.stat().st_mtime for c in candidates if c.exists()), default=0)


def size(path):
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(root, f)).st_size
            except OSError:
                pass
    return total


def prune_target(target, now):
    """Old test executables in deps/ and old incremental sessions; cargo builds them again if needed."""
    victims = []
    for profile in (d for d in target.iterdir() if d.is_dir()):
        deps = profile / "deps"
        if deps.is_dir():
            for f in deps.iterdir():
                st = f.lstat()
                is_exe = f.is_file() and os.access(f, os.X_OK) and f.suffix not in (".so", ".rlib", ".rmeta", ".d")
                if is_exe and now - st.st_mtime > PRUNE_AGE:
                    victims.append((f, st.st_size))
        inc = profile / "incremental"
        if inc.is_dir():
            for d in inc.iterdir():
                if now - d.stat().st_mtime > PRUNE_AGE:
                    victims.append((d, size(d)))
    return victims


def gb(n):
    return f"{n / 1e9:.1f} GB"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--apply", action="store_true", help="delete; without it, only show the plan")
    args = ap.parse_args()

    repo = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir").stdout.strip()).parent
    if git("fetch", "-q", "origin", "main", cwd=repo).returncode != 0:
        sys.exit("git fetch failed: without a current origin/main no worktree counts as merged. Nothing done.")

    now, busy = time.time(), busy_paths()
    plan = []  # (action, path, bytes)
    for path, branch in worktrees(repo):
        if path == repo or not path.exists():
            continue
        if is_busy(path, busy):
            print(f"keep   {path}  (in use)")
            continue
        gitdir = Path(git("rev-parse", "--path-format=absolute", "--git-dir", cwd=path).stdout.strip())
        idle = now - last_activity(path, gitdir)
        clean = git("status", "--porcelain", cwd=path).stdout == ""
        merged = git("merge-base", "--is-ancestor", "HEAD", "origin/main", cwd=path).returncode == 0
        target = path / "target"
        slot = path.name.startswith("slot-")  # tools/slot.py: its warm target/ is the point
        if slot and target.is_dir():
            plan += [("prune", p, n) for p, n in prune_target(target, now)]
        elif clean and merged and branch != "main" and idle > REMOVE_IDLE:
            plan.append(("remove worktree", path, size(path)))
        elif target.is_dir() and idle > TARGET_IDLE:
            plan.append(("delete target", target, size(target)))
        elif target.is_dir():
            plan += [("prune", p, n) for p, n in prune_target(target, now)]
        else:
            print(f"keep   {path}  (idle {idle / HOUR:.0f} h, clean={clean}, merged={merged})")

    for action in ("remove worktree", "delete target"):
        for _, p, n in (x for x in plan if x[0] == action):
            print(f"{action:16} {gb(n):>8}  {p}")
    pruned = [x for x in plan if x[0] == "prune"]
    if pruned:
        print(f"{'prune':16} {gb(sum(n for *_, n in pruned)):>8}  {len(pruned)} old test binaries and incremental dirs")
    print(f"total {gb(sum(n for *_, n in plan))}, free now {gb(shutil.disk_usage(repo).free)}")

    if not args.apply:
        print("plan only; run with --apply to delete")
        return
    for action, p, _ in plan:
        if action == "remove worktree":
            r = git("worktree", "remove", str(p), cwd=repo)  # never --force: git refuses if work is left
            if r.returncode != 0:
                print(f"skipped {p}: {r.stderr.strip()}")
        elif p.is_dir():
            shutil.rmtree(p, ignore_errors=True)
        else:
            p.unlink(missing_ok=True)
    git("worktree", "prune", cwd=repo)
    print(f"done, free now {gb(shutil.disk_usage(repo).free)}")


if __name__ == "__main__":
    main()
