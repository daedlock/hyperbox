#!/usr/bin/env python3
"""Run a pull request in the app, fast: `python3 tools/pr.py <number> [app args]`.

The PR runs in one fixed review worktree (.claude/worktrees/review) that keeps a warm target/.
A debug app reads its QML from the source tree it was built in (HYPERBOX_QML_SOURCE), so a PR
that changes only QML starts in seconds with the binary that is already there: no build. A PR
that changes what goes into the binary (Rust, C++, build scripts, Cargo) gets an incremental
build in the warm worktree. The PR runs merged into origin/main, as it would land.

    python3 tools/pr.py 324                  # the PR in the demo (default --demo)
    python3 tools/pr.py 324 --fresh          # the real app with no account, in a temp home
    HYPERBOX_DEMO_STATE=slow python3 tools/pr.py 324   # any app environment passes through
    python3 tools/pr.py warm                 # build origin/main there (slot.py warm runs it)

The tools that build and run it are this checkout's, never the PR's. A PR that changes a build
script, Cargo or the cargo config runs its own code at build time: read those files, then run
again with --build.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import hb  # noqa: E402
from disk_clean import busy_paths, git, is_busy  # noqa: E402
from slot import copy_env, repo_root  # noqa: E402

BUILT = "hb-built"  # in target/: the commit the binary was built from
BUILD_CODE = ("build.rs", "Cargo.toml", "Cargo.lock", ".cargo/")


def review_path(repo):
    return repo / ".claude" / "worktrees" / "review"


def needs_build(path):
    """True when the file goes into the binary. QML and JS load from the source tree; a new
    singleton is the exception, as its qmldir comes from the build."""
    if path.endswith(BUILD_CODE) or path.startswith(".cargo/"):
        return True
    if not path.startswith("crates/") or "/tests/" in path or path.endswith(".md"):
        return False
    return not path.endswith((".qml", ".js"))


def new_singletons(review, base):
    added = git("diff", "--name-only", "--diff-filter=A", base, "HEAD", "--", "*.qml", cwd=review).stdout.split()
    return [f for f in added if "/tests/" not in f and "pragma Singleton" in (review / f).read_text(errors="replace")]


def prepare(repo, review):
    """The review worktree, idle and clean; made from origin/main the first time."""
    if not review.exists():
        r = git("worktree", "add", "--detach", str(review), "origin/main", cwd=repo)
        if r.returncode != 0:
            sys.exit(r.stderr.strip())
    if is_busy(review, busy_paths()):
        sys.exit(f"pr: an app or a build still runs from {review}; close it first")
    if git("status", "--porcelain", cwd=review).stdout:
        sys.exit(f"pr: {review} has uncommitted changes; keep them elsewhere, then run again")
    copy_env(repo, review)


def build(review):
    hb.ROOT = review
    hb.match_qt(review, review / "target")
    hb.cargo("build", "-p", "hyperbox", "--bin", "hyperbox")
    (review / "target" / BUILT).write_text(git("rev-parse", "HEAD", cwd=review).stdout)


def warm(repo, review):
    prepare(repo, review)
    if git("switch", "-q", "--detach", "origin/main", cwd=review).returncode != 0:
        sys.exit("pr: could not switch the review worktree to origin/main")
    build(review)


def checkout(review, number):
    """The PR's head merged into origin/main, on a detached HEAD; the PR's head alone on a conflict."""
    if git("fetch", "-q", "origin", f"+pull/{number}/head:refs/hb-pr/{number}", cwd=review).returncode != 0:
        sys.exit(f"pr: no pull request {number} on origin")
    git("switch", "-q", "--detach", "origin/main", cwd=review)
    merge = git("merge", "-q", "--no-edit", "-m", f"Test PR {number} on main", f"refs/hb-pr/{number}", cwd=review)
    if merge.returncode != 0:
        git("merge", "--abort", cwd=review)
        git("switch", "-q", "--detach", f"refs/hb-pr/{number}", cwd=review)
        print(f"pr: PR {number} conflicts with main; running its own head", file=sys.stderr)


def main():
    args = sys.argv[1:]
    if not args or args[0] in ("-h", "--help"):
        sys.exit(__doc__)
    repo = repo_root()
    review = review_path(repo)
    if git("fetch", "-q", "origin", "main", cwd=repo).returncode != 0:
        sys.exit("pr: git fetch failed")
    if args[0] == "warm":
        warm(repo, review)
        return
    if not args[0].isdigit():
        sys.exit(__doc__)
    number, rest = args[0], args[1:]
    allow_build = "--build" in rest
    rest = [a for a in rest if a != "--build"]

    prepare(repo, review)
    checkout(review, number)
    stamp = review / "target" / BUILT
    built = stamp.read_text().strip() if stamp.exists() else ""
    if built and git("cat-file", "-e", f"{built}^{{commit}}", cwd=review).returncode == 0:
        changed = git("diff", "--name-only", built, "HEAD", cwd=review).stdout.split()
        inputs = [f for f in changed if needs_build(f)] + new_singletons(review, built)
    else:
        changed, inputs = [], ["(no binary built here yet)"]
    if inputs:
        risky = [f for f in changed if f.endswith(BUILD_CODE) or f.startswith(".cargo/")]
        if risky and not allow_build:
            print("pr: this PR changes code that runs at build time. Read it, then run again with --build:", file=sys.stderr)
            for f in risky:
                print(f"      {f}", file=sys.stderr)
            sys.exit(2)
        print(f"pr: building, as {len(inputs)} file(s) go into the binary: {' '.join(inputs[:5])}", file=sys.stderr)
        build(review)
    else:
        print("pr: QML only, no build", file=sys.stderr)

    hb.ROOT = review
    if rest == ["--fresh"]:
        hb.run_fresh(hb.metadata())
    app = hb.binary("app", hb.metadata())
    sys.exit(hb.run_app([app, *(rest or ["--demo"])], hb.qml_env(hb.NO_ANALYTICS)))


if __name__ == "__main__":
    main()
