# Memory tools

Measure how much memory a running Hyperbox (or any client) uses, and where it is. `tools/bench.py` uses
`memtree.py` for its memory columns and its `--compare` limits (see `docs/bench/README.md`).

## Rules

- Measure PSS on Linux, never RSS: RSS counts a shared library once in each process, PSS shares it out.
  Sum the PSS of the whole process tree; keep the main process's anonymous PSS (`Pss_Anon`) apart, as
  most growth is there.
- Measure `phys_footprint` on macOS (`footprint`): it is what Activity Monitor shows, and it counts GPU
  surfaces (IOSurface) that RSS does not.
- Compare clients and builds with the same mail, the same scenario, the same display and at the same
  times. Run solo: a build or a capture on the same machine changes the numbers.

## memtree.py: the memory of a process tree

```sh
python3 tools/mem/memtree.py <pid>                 # one sample
python3 tools/mem/memtree.py <pid> --every 60      # a sample each minute until the process ends
python3 tools/mem/memtree.py <pid> --every 60 --json > run.jsonl
```

A text line is `t=<s> total=<MB> main[...] :: <process>=<MB> ...`. On Linux `main` holds the main
process's `rss`, `pss`, `pss_anon`, `pss_file` and `pss_shmem`; on macOS its `footprint` and
`footprint_peak` (the highest footprint since start). `memtree.sample(pid)` gives the same as a dict.

## anonclass.py: where one process's memory is (Linux)

```sh
python3 tools/mem/anonclass.py <pid>           # anonymous memory by class
python3 tools/mem/anonclass.py <pid> --files   # all memory by mapping (a library, [heap], a memfd)
```

The classes come from the shape of each mapping (see the script's help): the glibc main heap
(`[heap]`), glibc thread arenas (64 MiB aligned; `crates/app/src/memory.rs` limits them), thread
stacks, large 2 MiB spans, large reservations and the rest. A growth in the main heap or an arena is
malloc memory; to find its owners, record the process with `heaptrack` and group the stacks.

On macOS use `vmmap --summary <pid>` (malloc zones, IOSurface, IOAccelerator) and `footprint <pid>`
(the categories).

## Where to run

- `tools/bench.py --headless --data <store copy>` runs the bench in a headless Weston on the GPU
  (Linux) and samples its memory: the baseline in `docs/bench/` comes from this.
- `tools/soak.py --minutes 120` runs hours of mixed use on accounts that sync from a local IMAP server
  (new mail arrives during the run) and records the memory every minute, with the main process's
  anonymous memory by class every 5 minutes. See `docs/bench/README.md` ("Soak").
- A store copy is a copy of `mail.sqlite` made with `sqlite3 <store>/mail.sqlite ".backup <copy>/mail.sqlite"`
  (consistent while the app runs). Keep it outside the repo and never commit it.
- macOS: run the bench from a terminal in the GUI session (Terminal on the Mac, or
  `launchctl asuser <uid> …`): a shell over SSH has no window server.
