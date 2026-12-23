# Memory

Numbers and baselines are in `docs/bench/README.md`. The owner's goal is memory as low as Geary.

## How to measure
- Measure the whole process tree's PSS from `smaps_rollup` (the main process's `Pss_Anon` apart), never RSS: `tools/mem/memtree.py`, and `tools/bench.py --compare` against the baseline in `docs/bench/`.
- Compare clients with the same mail on the same compositor. The harness is in `~/.cache/hyperbox-mem/README.md`: a nested `kwin_wayland --virtual`, input through its fake-input protocol, the store exported as Maildir to a Dovecot in Docker, `hyperbox-bench 10000 read,rest` on a copy of the store.
- `bench.py` and `soak.py` load the mail shell alone, not Main: they do not see parts that Main makes. Measure the real window with `python3 tools/mem/window.py`.
- Find what holds items with `crates/app/tests/capture/ItemTree.qml` and `tools/qml_objects.py --by file`. Group anonymous mappings with `tools/mem/anonclass.py`.
- The first run of a build in a new worktree holds about 50 MB more (the GPU driver compiles its shaders): measure the second run. Change one thing per measurement and run it twice.
- The real-mail soak (`soak.py --maildir`) needs a new export for each run you compare: Dovecot writes its index into the export, and a second run measures a warm server.
- On macOS, `footprint` (what Activity Monitor shows) counts GPU surfaces; `vmmap --summary` shows them.

## What we know
- Almost all of the main process's anonymous memory is glibc's heap. `crates/app/src/memory.rs` limits the arenas, trims the heap at idle (at most once per 10 s, soon after a burst) and drops the caches of what does not show when every window was hidden for 30 s (macOS: on memory pressure too).
- An idle moment is a second in which the GUI thread used at most 5% of a core, never a count of wakes: the sync spinner wakes the GUI thread on every frame.
- A part made before it shows costs its memory in every session. The calendar page is made hidden 1.5 s after the mail so that the first visit is instant (about 95 MB at start); the owner chose this. Make such a page lighter, do not remove its warm start. Settings makes every section at its first open and keeps them (about 100 MB).
- Before you make a part "warm", measure it and say the MB in the PR: the owner decides each trade of memory for speed.
- The headless bench did not see a scroll regression that the owner felt on the real display. Before a performance release, the owner tests the feel on the real display.
