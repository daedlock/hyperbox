# Bench baselines

The latest measured numbers for speed and memory, on Linux and macOS. Compare a new run against these
before you merge a change to lists, the reader, the render path, caches or threads. A new run that is
the new baseline replaces the table here, in the same PR, with its date and build.

## Frame times, Linux (2026-12-01)

`tools/bench.py --data <store copy>` on the real display. Build: release, Qt WebEngine mail pages (before
docs/adr/0022). The scenarios outside the reader (list, density, tooltip, theme) still apply; the reader rows
(`open-html`, `scroll-html`, `open-all`, `reader-scroll`) are from the old page engine. Raw data:
[2026-12-01-linux-frames.json](2026-12-01-linux-frames.json).

NVIDIA GeForce RTX 5080, OpenGL, threaded render loop, 240 Hz (budget 4.17 ms), Hyprland, window
1600 × 1000, 10,000 rows, a copy of a real store (3,090 threads).

Intervals between presented frames in ms. Missed: intervals over 1.5 refresh intervals. Cost: CPU ms per
frame (median / p99 / max). Latency: ms from the action to the first frame that shows its result
(median / max (count)).

| Scenario | Frames | FPS | Median | p95 | p99 | Max | Missed | GUI cost | Render cost | GUI stall | Latency |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | --- |
| idle | 481 | 240.0 | 4.16 | 4.36 | 4.52 | 6.19 | 0 | 0 / 0 / 0 | 0 / 0 / 0 | 6.18 | |
| scroll | 1346 | 240.0 | 4.08 | 6.76 | 15.46 | 74.5 | 72 | 0 / 8 / 52 | 0 / 1 / 1 | 74.41 | |
| scroll-comfortable | 1229 | 241.5 | 4.16 | 4.87 | 7.49 | 15.49 | 17 | 0 / 2 / 11 | 0 / 1 / 2 | 12.69 | |
| density | 852 | 279.2 | 4.15 | 4.43 | 5.88 | 18.16 | 6 | 0 / 0 / 6 | 0 / 0 / 2 | 18.16 | |
| flick | 1084 | 237.3 | 4.17 | 4.85 | 6.51 | 28.12 | 13 | 0 / 0 / 3 | 0 / 0 / 2 | 28.16 | |
| jump | 923 | 234.6 | 4.14 | 8.82 | 30.52 | 176.52 | 59 | 0 / 13 / 23 | 0 / 2 / 3 | 176.49 | |
| open-thread | 1090 | 240.5 | 4.15 | 6.3 | 21.65 | 46.11 | 55 | 0 / 6 / 12 | 0 / 2 / 9 | 46.11 | |
| expand-message | 962 | 239.0 | 4.17 | 4.49 | 5.79 | 14.39 | 8 | 0 / 0 / 0 | 0 / 0 / 2 | 14.35 | |
| open-html | 989 | 237.0 | 4.17 | 4.71 | 9.04 | 26.64 | 23 | 0 / 1 / 6 | 0 / 1 / 2 | 26.01 | |
| scroll-html | 962 | 240.0 | 4.16 | 4.35 | 5.17 | 10.27 | 5 | 0 / 0 / 0 | 0 / 0 / 0 | 10.25 | |
| resize-list | 799 | 239.4 | 0.41 | 8.93 | 11.42 | 313.73 | 334 | 3 / 7 / 308 | 0 / 2 / 3 | 313.64 | |
| tooltip | 722 | 239.7 | 4.17 | 4.42 | 5.57 | 9.72 | 2 | 0 / 0 / 1 | 0 / 0 / 1 | 9.71 | |
| skeleton | 1590 | 250.9 | 4.03 | 8.06 | 14.36 | 575.49 | 92 | 0 / 10 / 19 | 0 / 1 / 2 | 568.2 | |
| theme | 786 | 208.0 | 4.13 | 9.76 | 34.41 | 158.6 | 73 | 0 / 4 / 36 | 0 / 7 / 24 | 122.71 | |
| open-all | 1217 | 188.5 | 0.06 | 26.11 | 66.78 | 175.4 | 251 | 0 / 51 / 57 | 0 / 8 / 42 | 143.97 | 43.97 / 175.32 (46) |
| reader-scroll | 996 | 233.6 | 4.16 | 7.0 | 16.95 | 89.2 | 56 | 0 / 9 / 22 | 0 / 4 / 23 | 107.54 | 215.78 / 215.78 (1) |
| archive | 1053 | 241.9 | 4.15 | 4.86 | 12.34 | 30.99 | 39 | 0 / 7 / 26 | 0 / 1 / 3 | 35.29 | 25.86 / 34.99 (9) |

## Reading with litehtml pages, Linux (2026-12-06)

Release bench `read,rest` (80 opened threads, 1.5 s each, then rest) on the same store copy, headless
Weston on the GPU, solo. Build: litehtml pages (docs/adr/0022, PR #155).

| Measure | Value |
| --- | --- |
| Frames over 33 ms while reading (7,200 frames) | 23, worst 70 ms |
| Open latency, click to first frame | p50 17 ms, p90 34 ms, max 52 ms |
| Layout per mail, in the layout thread | average 23 ms, max 407 ms (a 128k-character newsletter) |

## Memory, Linux (2026-12-05 and 2026-12-06)

PSS of the whole process tree (`/proc/<pid>/smaps_rollup`), never RSS. The same mail for every client
(the store copy served by a local Dovecot), 80 messages read at 1.5 s each, then rest.

| Client | At start | After 80 reads | At rest | Processes |
| --- | ---: | ---: | ---: | --- |
| Geary | 320 MB | 387 MB | 382 MB | main + WebKit web and network processes |
| Thunderbird | 474 MB | 643 MB (peak) | 585 MB | main + WebExtensions + RDD |
| Hyperbox, Qt WebEngine pages (after PR #152) | 624 MB | 888 MB | 840 MB | main + one renderer per page |
| Hyperbox, litehtml pages (PR #155) | 402 MB | 515 MB | | one |

Where the litehtml build's memory is at start (406 MB, heaptrack and smaps): C heap 193 MB (117 MB live:
QML and Qt Quick about 65, SQLite 13, NVIDIA EGL 10, litehtml 4), the NVIDIA driver about 35 MB, the binary
39 MB, the QML JavaScript heap 13 MB.

## Memory of the installed release, Linux and macOS (2026-12-06)

Version 0.1.25 (litehtml pages), normal daily use on real accounts, not the bench scenario. The two runs had
different use, so they do not compare directly; they show what the bench does not.

| | Linux (AppImage, Hyprland, NVIDIA) | macOS (Mac mini M1) |
| --- | --- | --- |
| Time running | 39 min | 22 min |
| Now | 757 MB PSS | 317 MB footprint |
| Peak | 1.03 GB RSS | 352 MB footprint |
| Allocator | glibc: main heap ~250 MB, one thread arena ~320 MB | malloc zone: 214 MB live in 1.11 M blocks, 14% fragmentation |
| Other | mapped files 104 MB, other anonymous 35 MB | IOSurface 20 MB, IOAccelerator 10 MB, QML JavaScript 19 MB |

The Linux app grows about 240 MB beyond the bench's 515 MB. The bench has no scenario of that length yet.

## How to measure again

- Frame times: `python3 tools/bench.py --label <name> --data <store copy>` on the real display. It writes
  `target/bench/<name>.md` and `.json`.
- Memory, Linux: sum `Pss` from `/proc/<pid>/smaps_rollup` for each process of the client's tree, at fixed times
  of the same scenario.
- Memory, macOS: `footprint <pid>` (what Activity Monitor shows) and `vmmap --summary <pid>` for the parts
  (IOSurface, malloc zones).
- Run solo: a build or a capture on the same machine changes both frame times and memory.
