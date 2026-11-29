#!/usr/bin/env python3
"""Build slots: a fixed set of worktrees that keep their warm target/ from task to task.

A new worktree compiles every crate and all cxx-qt C++ again (minutes). A slot keeps its path, so
cargo and sccache reuse almost everything and a new task builds in about the time of a rebuild.

    python3 tools/slot.py claim <task-branch>   # print the path of a free slot, on a new branch from origin/main
    python3 tools/slot.py join <task-branch>    # print the slot that holds this branch (review, fix rounds)
    python3 tools/slot.py warm                  # build origin/main in every free slot, lowest priority
    python3 tools/slot.py list

A claim is written to the slot's git dir. A slot is free when no process uses it, it has no
uncommitted work, and its claimed branch has commits that are all in origin/main. Nothing is
deleted: `git switch` refuses if work is left.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

SLOTS = 4  # at most 2 cargo-heavy agents run at once; reviewers take the other slots

sys.path.insert(0, str(Path(__file__).parent))
from disk_clean import busy_paths, git, is_busy  # noqa: E402
from hb import match_qt  # noqa: E402


def repo_root():
    return Path(git("rev-parse", "--path-format=absolute", "--git-common-dir").stdout.strip()).parent


def slot_paths(repo):
    return [repo / ".claude" / "worktrees" / f"slot-{n}" for n in range(1, SLOTS + 1)]


def claim_file(path):
    return Path(git("rev-parse", "--path-format=absolute", "--git-dir", cwd=path).stdout.strip()) / "hb-slot-claim"


def state(path, busy):
    if not path.exists():
        return "free (new)"
    if is_busy(path, busy):
        return "in use"
    if git("status", "--porcelain", cwd=path).stdout:
        return "uncommitted work"
    head = git("rev-parse", "HEAD", cwd=path).stdout.strip()
    claim = claim_file(path)
    base = claim.read_text().split()[1] if claim.exists() else None
    if head == base:
        return "claimed, no commits"  # a new task looks merged too; it is not free
    if git("merge-base", "--is-ancestor", "HEAD", "origin/main", cwd=path).returncode == 0:
        return "free"
    return "work not merged"


def main():
    repo = repo_root()
    if git("fetch", "-q", "origin", cwd=repo).returncode != 0:
        sys.exit("git fetch failed; cannot tell which slots are free")
    busy = busy_paths()
    if sys.argv[1:2] == ["list"]:
        for p in slot_paths(repo):
            branch = git("branch", "--show-current", cwd=p).stdout.strip() if p.exists() else ""
            print(f"{p.name}  {state(p, busy):18} {branch}")
        return
    if sys.argv[1:2] == ["warm"]:
        warm(repo, busy)
        return
    if len(sys.argv) != 3 or sys.argv[1] not in ("claim", "join"):
        sys.exit(__doc__)
    branch = sys.argv[2]
    if sys.argv[1] == "join":
        for p in slot_paths(repo):
            if p.exists() and git("branch", "--show-current", cwd=p).stdout.strip() == branch:
                print(p)
                return
        sys.exit(f"no slot holds {branch}")
    for p in slot_paths(repo):
        s = state(p, busy)
        if s == "free (new)":
            r = git("worktree", "add", "-b", branch, str(p), "origin/main", cwd=repo)
        elif s.startswith("free"):
            r = git("switch", "-c", branch, "origin/main", cwd=p)
        else:
            continue
        if r.returncode != 0:
            sys.exit(r.stderr.strip())
        copy_env(repo, p)
        claim_file(p).write_text(f"{branch} {git('rev-parse', 'HEAD', cwd=p).stdout.strip()}\n")
        print(p)
        return
    sys.exit("no free slot; use a normal worktree (it builds cold) or wait")


def copy_env(repo, slot):
    env = repo / ".env"  # local keys (gitignored); a checkout without it builds a different app
    copy = slot / ".env"
    # Again when the project's .env changed (a new key): an old copy builds without it.
    if env.exists() and (not copy.exists() or copy.stat().st_mtime < env.stat().st_mtime):
        shutil.copy2(env, copy)


def warm(repo, busy):
    """After a merge: each free slot moves to origin/main and builds the app and capture tool, so
    the next agent starts warm. A slot that is building counts as in use, so claim skips it."""
    for p in slot_paths(repo):
        s = state(p, busy)
        if s == "free (new)":
            r = git("worktree", "add", "--detach", str(p), "origin/main", cwd=repo)
        elif s.startswith("free"):
            r = git("switch", "--detach", "origin/main", cwd=p)
        else:
            print(f"{p.name}: {s}, not warmed")
            continue
        if r.returncode != 0:
            print(f"{p.name}: {r.stderr.strip()}")
            continue
        copy_env(repo, p)
        match_qt(p, p / "target")
        # `check` compiles every dependency again in its own form (about 7 min cold), so warm both.
        env = {**os.environ, "CARGO_BUILD_JOBS": "2"}
        for args in (["build", "--bin", "hyperbox", "--bin", "hyperbox-capture"], ["check", "--tests"]):
            code = subprocess.run(["nice", "-n", "19", "cargo", *args, "-p", "hyperbox"], cwd=p, env=env).returncode
            print(f"{p.name}: warm {args[0]} {'done' if code == 0 else 'failed'}")


if __name__ == "__main__":
    main()
