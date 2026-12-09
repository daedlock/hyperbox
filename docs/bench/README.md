# Bench baselines

The latest measured numbers for speed and memory, on Linux and macOS. Compare a new run against these
before you merge a change to lists, the reader, the render path, caches or threads. A new run that is
the new baseline replaces the table here, in the same PR, with its date and build.

## Baseline and limits, Linux (2026-12-09)

The baseline that `tools/bench.py --compare` checks against: [2026-12-09-linux-baseline.json](2026-12-09-linux-baseline.json).
Build: release, `main` at 2bcfa2ca (litehtml pages, two malloc arenas). Every scenario, on a copy of a real
store (3,233 threads loaded), in a headless Weston on the GPU (`--headless`: NVIDIA GeForce RTX 5080,
OpenGL, threaded render loop, 60 Hz, budget 16.67 ms), window 1600 × 1000. The machine was not idle (a
game ran on the desktop for some of the runs). The file is the worst value of each compared measure over
three runs (`--merge`); a fourth run and an earlier one pass `--compare` against it.

Memory, PSS of the process tree (one process), MB, with the main process's anonymous PSS:

| Point | Total | Anonymous |
| --- | ---: | ---: |
| Start (the list has loaded) | 391 | 266 |
| Peak | 669 | 526 |
| Rest (after `read`, 80 threads, and 2 min of `rest`) | 617 | 474 |

The five runs of the day: start 390 to 391, peak 640 to 669, rest 599 to 617. Rest is 50 MB above the
start of `read` (566), and nothing comes back during the 2 minutes of rest: the growth is kept, not cache
that goes. On 2026-12-06 the same bench had 515 MB after 80 reads; it now has about 605 MB.

Per scenario: frames, p99 ms, missed frames, latency median / p95 ms, memory start / peak / end MB.

| Scenario | Frames | p99 | Missed | Latency | Memory |
| --- | ---: | ---: | ---: | --- | --- |
| idle | 121 | 17.97 | 0 |  | 391 / 391 / 391 |
| scroll | 301 | 18.97 | 0 |  | 391 / 404 / 404 |
| scroll-comfortable | 302 | 18.24 | 1 |  | 406 / 407 / 407 |
| density | 184 | 35.44 | 2 |  | 407 / 411 / 411 |
| flick | 271 | 18.4 | 0 |  | 411 / 412 / 412 |
| jump | 180 | 32.79 | 2 |  | 413 / 416 / 416 |
| open-thread | 245 | 33.94 | 7 |  | 416 / 479 / 479 |
| expand-message | 241 | 18.29 | 0 |  | 492 / 522 / 522 |
| open-html | 242 | 18.15 | 1 |  | 522 / 527 / 527 |
| scroll-html | 241 | 17.92 | 0 |  | 484 / 484 / 484 |
| resize | 172 | 71.36 | 44 |  | 484 / 484 / 484 |
| resize-pane | 181 | 18.57 | 0 |  | 490 / 492 / 492 |
| resize-list | 181 | 18.16 | 0 |  | 492 / 493 / 493 |
| tooltip | 181 | 19.17 | 0 |  | 493 / 493 / 493 |
| skeleton | 260 | 56.49 | 4 |  | 493 / 495 / 493 |
| theme | 192 | 42.9 | 9 |  | 493 / 509 / 509 |
| open-all | 372 | 33.8 | 15 | 33.73 / 50.86 | 509 / 566 / 566 |
| read | 7215 | 18.79 | 15 | 17.32 / 34.03 | 566 / 650 / 618 |
| rest | 7201 | 17.95 | 0 |  | 618 / 618 / 616 |
| reader-scroll | 246 | 20.6 | 2 | 100.64 / 100.64 | 616 / 617 / 617 |
| compact-open | 92 | 23.05 | 0 |  | 617 / 617 / 617 |
| swipe-back | 360 | 18.43 | 2 |  | 617 / 617 / 617 |
| page-back | 361 | 18.07 | 0 |  | 617 / 617 / 617 |
| compact-close | 91 | 18.29 | 0 |  | 617 / 617 / 617 |
| history-swipe | 361 | 18.75 | 0 |  | 617 / 669 / 669 |
| archive | 244 | 33.6 | 3 | 34.99 / 51.46 | 669 / 669 / 630 |
| calendar-open | 92 | 22.61 | 0 |  | 631 / 631 / 631 |
| calendar-swipe | 361 | 19.79 | 1 |  | 631 / 631 / 631 |
| calendar-wheel | 241 | 18.07 | 0 |  | 631 / 631 / 630 |
| calendar-month | 96 | 54.88 | 4 |  | 630 / 631 / 631 |
| calendar-month-swipe | 375 | 34.5 | 19 |  | 631 / 640 / 637 |

### The limits of --compare

`tools/bench.py --compare <baseline.json>` exits with code 1 and prints one `FAIL` line per measure when:

- the p99 frame interval of a scenario is more than 10% above the baseline and more than one refresh
  interval (16.67 ms at 60 Hz) above it;
- the missed frames of a scenario are more than 10% and more than 5 frames above the baseline;
- the latency (median or p95) of a scenario is more than 10% and more than 2 ms above the baseline;
- memory at start, peak or rest is above the baseline by more than 5% or 25 MB, whichever is larger.

The floors are the noise of runs of the same build: a short scenario has 90 to 370 frames, so one late
frame moves its p99 by a refresh interval and its missed count by a few frames. A run of the same `main`
passes; a run that keeps 2 MB on each of the 80 reads (160 MB) fails at peak and rest. A scenario that is
not in the run, or a run on another GPU, display or store, prints a `note:` line.

## Soak, Linux (2026-12-09)

The bench measures minutes on a store copy, offline. The soak measures hours of use with sync over the
network: `tools/soak.py` (one command, below). Raw data of the run here:
[2026-12-09-linux-soak-30min.json](2026-12-09-linux-soak-30min.json).

What it runs:

- A Dovecot in Docker on 127.0.0.1 with TLS (a certificate made for the run, in a tmpfs). It has 2
  accounts with 1,500 made-up messages each (example.com addresses; a third of them HTML with 1 to 3
  inline images; some replies; Inbox, Archive and Sent), over the last 60 days.
- The release `hyperbox-bench` in a headless Weston on the GPU, on a private D-Bus with a GNOME keyring
  of its own, with an empty data folder. It adds the accounts as the setup screen does
  (`AccountSetup.save`; the run's certificate is trusted by fingerprint, as for a server on this computer)
  and syncs them. The owner's profile, keyring and session bus are not used. The only app change: the
  bench syncs when `HYPERBOX_BENCH_SYNC=1` (it stays offline otherwise).
- The bench's `soak` scenario, a 6-minute cycle until the end: read (the next thread every 3 s, 2 min),
  search (a word, open two results, 30 s), switch (the Unified Inbox and each account's Inbox, Archive,
  Sent, Trash and Spam, 30 s), rest (no input and no forced frames, 3 min).
- During the run, 3 new messages per minute arrive in the Inboxes over IMAP, and every third delivery
  marks an older message read on the server.
- Memory: the PSS of the process tree every minute and at each phase's start; the main process's
  anonymous memory by class (glibc main heap, thread arenas, other) every 5 minutes.

The 30-minute run (build: this branch on `main` at 2bcfa2ca, release; the machine was not idle):

| Point | Total MB | Main anonymous MB |
| --- | ---: | ---: |
| Start (the first rows show, 443) | 355 | 222 |
| 1 min | 372 | 239 |
| 2 min | 378 | 245 |
| End of the first rest (6 min) | 393 | 267 |
| Peak (21 min) | 402 | 274 |
| Rest level, end of the run | 390 | 272 |

The glibc main heap went from 150 MB to 170 MB in the first cycle, then to 173 MB at 17 min, and stayed
there; the thread arenas from 24 to 39 MB. After the first cycle the total stayed between 390 and 402 MB.
The flat line passed: rest level 397 MB at 12 min, 390 MB at 30 min (-5.8% per hour). 93 new messages
arrived during the run.

So this soak does not show the owner's 1 GB after hours. The growth that the owner sees is not in sync
of small new mail, reading the same kind of made-up mail, search or mailbox changes. What the soak does
not have yet: real mail (large HTML, many different senders and pictures), the start sync of a large
real account (thousands of messages with bodies), and the parts of `Main.qml` that the bench does not
load (sidebar rail, notifications, tray, compose). The next memory steps look there, with this soak and
the bench as the measure.

Break-check: the same soak with a deliberate leak of 512 KB per opened thread (12 minutes) failed with
`FAIL flat line: +58.4% per hour > 5.0%`; the leak was then removed.

### The limits of the soak

`tools/soak.py` exits with code 1 and prints one `FAIL` line per limit (the `LIMITS` table in the script):

| Limit | Linux | macOS |
| --- | ---: | --- |
| Start, MB of the process tree | 400 | not measured yet |
| Peak, MB | 450 | not measured yet |
| Rest level at the end, MB | 440 | not measured yet |
| Flat line, growth of the rest level | 5% per hour | 5% per hour |

The MB limits are the 30-minute run plus about 10%. The flat line compares two rest levels: the median of
the samples in the last rest phase that ends in the first half of the run, and the same for the last rest
phase of the run. For the 2-hour run that is "less than 5% growth from hour 1 to hour 2". A shorter run
scales the growth to an hour (linear): a 30-minute run compares levels about 18 minutes apart, so it is
about three times as sensitive to noise. Use a short run to try a change, the 2-hour run to judge.

macOS is not supported yet: the bench would keep the test password in the login Keychain, beside the
installed app's items. It needs a keychain of its own for the run first.

### How to run it

- The 2-hour soak (about 2 h 5 min: a release build if needed, about 30 s to seed the server, 2 h of
  soak), solo, with Docker, Weston and GNOME Keyring installed:
  `python3 tools/soak.py --label <name>`
- A short try: `python3 tools/soak.py --minutes 30 --label <name>`.
- It writes `target/bench/<name>.soak.json` and `.soak.md` (every sample with a bar, the phases with
  the list rows and the sync status, the anonymous split). Check a saved run again with
  `python3 tools/soak.py --report target/bench/<name>.soak.json`.
- Options: `--accounts`, `--messages` (per account), `--deliver` (messages per minute), `--every`
  (sample s), `--anon-every` (split s), `--desktop` (show the window on the desktop).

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

## Memory history (for the record)

Every earlier memory number in one table, in MB. Linux: PSS of the whole process tree; the main process's
anonymous PSS in brackets where it was measured. macOS: footprint. Bench runs are `read,rest` on a copy of
the store (80 threads opened at 1.5 s each, then rest): start is about 15 s after launch, peak the highest
sample, rest the last sample (245 s). The client comparison served the same store copy to Geary and
Thunderbird from a local Dovecot, on a nested KWin. Experiments of 2026-12-05 changed one thing against the
Qt WebEngine build of that day; they were not merged unless the note says so.

| Date | What | Where | Start | Peak | Rest |
| --- | --- | --- | ---: | ---: | ---: |
| 2026-12-05 | Geary | nested KWin | 320 | 387 | 382 |
| 2026-12-05 | Thunderbird | nested KWin | 474 | 643 | 585 |
| 2026-12-05 | Hyperbox debug, Qt WebEngine pages | nested KWin | 789 | 1021 | |
| 2026-12-05 | Hyperbox release, Qt WebEngine pages | nested KWin | 784 | 1000 | 958 |
| 2026-12-05 | release, before the arena limit | headless Weston | 773 (368) | 988 | 984 (549) |
| 2026-12-05 | release, before the arena limit, again | headless Weston | 759 (360) | 972 | 972 (539) |
| 2026-12-05 | release, two malloc arenas (merged, PR #152) | headless Weston | 712 (327) | 888 | 840 (464) |
| 2026-12-05 | release, two arenas, not solo | headless Weston | 624 (331) | 826 | 814 (507) |
| 2026-12-05 | release, another run | headless Weston | 832 (363) | 996 | 996 (497) |
| 2026-12-05 | release, renderer process limit 2 | headless Weston | 672 (356) | 1112 | 1019 (533) |
| 2026-12-05 | release, another run | headless Weston | 766 (366) | 1008 | 970 (534) |
| 2026-12-05 | debug, no mail pages at all | headless Weston | 557 (310) | 625 | 625 (372) |
| 2026-12-05 | debug, mail pages | headless Weston | 790 (365) | 994 | 988 (535) |
| 2026-12-05 | debug, base URL per page | headless Weston | 847 (387) | 1085 | 1070 (574) |
| 2026-12-05 | debug, `history.clear()` | headless Weston | 754 (368) | 922 | 922 (532) |
| 2026-12-05 | debug, mimalloc v2 | headless Weston | 835 (421) | 1042 | 933 (473) |
| 2026-12-05 | debug, page pool: no change | headless Weston | 797 (368) | 1009 | 1009 (540) |
| 2026-12-05 | debug, page pool: no prepared pages | headless Weston | 637 (403) | 836 | 818 (550) |
| 2026-12-05 | debug, page pool: no kept pages | headless Weston | 713 (408) | 976 | 892 (567) |
| 2026-12-05 | debug, page pool: 2 far pages | headless Weston | 666 (365) | 991 | 991 (530) |
| 2026-12-05 | debug, page pool: all three cuts | headless Weston | 710 (350) | 907 | 872 (494) |
| 2026-12-05 | debug, reused web views (4 variants) | headless Weston | 1006 to 1131 | 1879 to 1931 | 1668 to 1820 (185 s) |
| 2026-12-05 | one web view, 80 mails, one shared base URL | headless Weston | 512 | 1462 | 1462 (125 s) |
| 2026-12-05 | one web view, 80 mails, a base URL per mail | headless Weston | 326 | 354 | 354 (125 s) |
| 2026-12-05 | macOS release, Qt WebEngine pages, page pool cuts | Mac mini | 524 | 1626 | 1625 |
| 2026-12-05 | macOS release, base URL per page | Mac mini | 822 | 2473 | 2425 |
| 2026-12-05 | macOS release, reused web views | Mac mini | 1160 | 3617 | 2779 |
| 2026-12-06 | Hyperbox release, litehtml pages (PR #155) | headless Weston | 402 (289) | 515 (372) at 185 s | |
| 2026-12-06 | installed 0.1.25, Linux, 39 min of daily use | Hyprland | | 1030 RSS | 757 |
| 2026-12-06 | installed 0.1.25, macOS, 22 min of daily use | Mac mini | | 352 | 317 |
| 2026-12-09 | installed release, Linux, 1 and 2 min after start | Hyprland | 531 | 654 at 2 min | |
| 2026-12-09 | **baseline**, release bench, all scenarios (see above) | headless Weston | 391 (266) | 669 (526) | 617 (474) |
| 2026-12-09 | release soak, 30 min, 2 accounts syncing from a local IMAP server (see above) | headless Weston | 355 (222) | 402 (274) | 390 (272) |

Where the litehtml build's memory was at start (406 MB, heaptrack and smaps, 2026-12-06): C heap 193 MB
(117 MB live: QML and Qt Quick about 65, SQLite 13, NVIDIA EGL 10, litehtml 4), the NVIDIA driver about
35 MB, the binary 39 MB, the QML JavaScript heap 13 MB.

The installed 0.1.25 of 2026-12-06 in detail (normal use on real accounts, so the two platforms do not
compare directly): Linux glibc main heap about 250 MB and one thread arena about 320 MB, mapped files
104 MB, other anonymous 35 MB; macOS 214 MB live in 1.11 M malloc blocks (14% fragmentation), IOSurface
20 MB, IOAccelerator 10 MB, QML JavaScript 19 MB. The installed release of 2026-12-09 had a glibc main
heap of 268 MB at 2 min.

## How to measure again

- Make a store copy outside the repo, consistent while the app runs:
  `sqlite3 ~/.hyperbox/mail.sqlite ".backup <copy>/mail.sqlite"`. Never commit it.
- Check a change against the baseline (about 7 minutes; solo, with nothing else on the GPU or CPU):
  `python3 tools/bench.py --headless --data <copy> --label <name> --compare docs/bench/2026-12-09-linux-baseline.json`.
  It writes `target/bench/<name>.md` and `.json`, prints the table and then the `FAIL` and `note:` lines.
- Compare a saved run again with no new run: `python3 tools/bench.py --compare <baseline.json> --report target/bench/<name>.json`.
- Make a new baseline: three runs of the same build, then
  `python3 tools/bench.py --merge target/bench/a.json target/bench/b.json target/bench/c.json --out docs/bench/<date>-linux-baseline.json`.
  A change that is meant to use more memory or to cost frames replaces the baseline in the same PR, with the reason.
- On the real display, leave out `--headless` (the refresh then comes from hyprctl); the numbers do not
  compare with a headless baseline.
- macOS: run the same command in a terminal of the GUI session, with no `--headless`; memory is the
  footprint, and the refresh comes from the idle frames. There is no macOS baseline yet.
- Hours of use with sync: the soak (see "Soak, Linux").
- Memory of any running client, and where it is: `tools/mem/README.md`.
