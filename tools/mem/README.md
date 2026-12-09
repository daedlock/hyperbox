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

## trimhook.c and trimsplit.py: holes or live data (Linux, glibc)

```sh
cc -O2 -shared -fPIC -o <dir>/trimhook.so tools/mem/trimhook.c -lpthread
LD_PRELOAD=<dir>/trimhook.so TRIMHOOK_LOG=<file> <command>     # the process to measure
python3 tools/mem/trimsplit.py <pid> --log <file>               # one split
```

The hook is a measuring tool, never shipped: on SIGUSR2 a thread of its own calls `malloc_trim(0)`
and writes glibc's counters before and after (`mallinfo2`: in use, free, mmapped) and the trim's time.
`trimsplit.py` samples the PSS and the anonymous classes, sends the signal and samples again. What the
trim gives back was free memory inside the heap (holes); what stays is live data. Put the hook only on
the measured process: a preloaded thread makes `unshare` and other tools that need one thread fail.
`soak.py --trim` runs a split near the end of each rest phase.

## heapclass.py: the owners of the C heap (heaptrack)

```sh
heaptrack --record-only -o <file> <command>        # or soak.py --wrap "heaptrack --record-only -o <file>"
python3 tools/mem/heapclass.py <file>.zst          # live at the end and at the peak, by owner
python3 tools/mem/heapclass.py <file>.zst --cost leaked --stacks
```

Stop the recorded process with SIGKILL at the moment to measure (at rest): its "leaked" memory is then
the live data at that moment. A normal quit frees most of it first. Each stack goes to the owner of
the frame nearest the allocation (litehtml, SQLite, images, fonts, QML, Qt Quick, the GPU driver, a
Hyperbox Rust crate); see the script's rules. heaptrack counts the bytes asked for: glibc's "in use"
(trimhook) is higher by the chunk headers and rounding, by allocations inside libc and, under
heaptrack, by heaptrack's own tables.

## export_maildir.py: real mail for the soak

```sh
python3 tools/mem/export_maildir.py <copy>/mail.sqlite <dir>      # Maildir++, a folder per Account
chmod -R a+rwX <dir>                                               # Dovecot's user writes its index there
python3 tools/soak.py --maildir <dir> --minutes 25 --trim
```

It writes a store copy's messages (text and HTML parts, folders, seen flags) so the soak's local
Dovecot serves them and the app's first sync fetches them. Make a new export for each run you compare:
Dovecot keeps its index in the export, and a second run then measures a warm server (lower all the way). The output is real mail: keep it outside
the repo, never commit or print it, and delete it after the run (Dovecot writes its index files into
it as another user: `docker run --rm -v <dir>:/d alpine rm -rf /d/acct1 …` if a plain `rm` fails).

## Where to run

- `tools/bench.py --headless --data <store copy>` runs the bench in a headless Weston on the GPU
  (Linux) and samples its memory: the baseline in `docs/bench/` comes from this.
- `tools/soak.py --minutes 120` runs hours of mixed use on accounts that sync from a local IMAP server
  (new mail arrives during the run) and records the memory every minute, with the main process's
  anonymous memory by class every 5 minutes. See `docs/bench/README.md` ("Soak"). `--maildir` serves
  real mail (export_maildir.py), `--trim` adds the trim splits, `--wrap` runs the bench under heaptrack.
- A store copy is a copy of `mail.sqlite` made with `sqlite3 <store>/mail.sqlite ".backup <copy>/mail.sqlite"`
  (consistent while the app runs). Keep it outside the repo and never commit it.
- macOS: run the bench from a terminal in the GUI session (Terminal on the Mac, or
  `launchctl asuser <uid> …`): a shell over SSH has no window server.
