#!/usr/bin/env python3
"""Holes or live data: what malloc_trim(0) gives back from a running process (Linux, glibc).

    trimsplit.py <pid> --log <file>     one split: memory, trim, memory again

The process runs with the trim hook loaded (tools/mem/trimhook.c; build it with `build()` or the
command in its header) and `TRIMHOOK_LOG=<file>`:

    LD_PRELOAD=<trimhook.so> TRIMHOOK_LOG=<file> hyperbox-bench …

A split samples the PSS of the process tree and the main process's anonymous memory by class
(memtree.py, anonclass.py), sends SIGUSR2, waits for the hook's line (the trim's time and glibc's
counters before and after), and samples again. What the trim gives back is free memory inside the heap
(holes); what stays is live data, or free memory that a trim cannot reach (a page with a live block).
soak.py --trim uses `split()`.
"""
import argparse
import json
import os
import pathlib
import signal
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import anonclass  # noqa: E402
import memtree  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
HEAP = 'glibc main heap'
ARENAS = 'glibc thread arena (64 MiB aligned)'


def build(out_dir):
    """Compiles the trim hook into `out_dir` and gives the library's path."""
    lib = pathlib.Path(out_dir) / 'trimhook.so'
    subprocess.run(['cc', '-O2', '-shared', '-fPIC', '-o', lib, HERE / 'trimhook.c', '-lpthread'], check=True)
    return lib


def _memory(pid):
    s = memtree.sample(pid)
    c = anonclass.classify(pid)
    return {'total': round(s['total'], 1), 'anon': round(s['main']['pss_anon'], 1),
            'heap': round(c.get(HEAP, 0), 1), 'arenas': round(c.get(ARENAS, 0), 1)}


def split(pid, log, timeout=30):
    """{'before': memory, 'after': memory, 'ms': trim time, 'malloc': glibc counters before and after}."""
    log = pathlib.Path(log)
    seen = log.read_text().count('MEMTRIM') if log.exists() else 0
    before = _memory(pid)
    os.kill(pid, signal.SIGUSR2)
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        lines = [x for x in log.read_text().splitlines() if x.startswith('MEMTRIM')] if log.exists() else []
        if len(lines) > seen:
            hook = json.loads(lines[-1].split(' ', 1)[1])
            return {'before': before, 'after': _memory(pid), 'ms': hook['ms'],
                    'malloc': {'before': hook['before'], 'after': hook['after']}}
        time.sleep(0.1)
    raise TimeoutError('no MEMTRIM line: is the trim hook loaded, with TRIMHOOK_LOG set?')


def text(r):
    b, a, m = r['before'], r['after'], r['malloc']['before']
    return (f"trim {r['ms']:.0f} ms: total {b['total']:.0f} -> {a['total']:.0f} MB, main heap {b['heap']:.0f} -> "
            f"{a['heap']:.0f}, arenas {b['arenas']:.0f} -> {a['arenas']:.0f}; malloc used {m['used']:.0f}, "
            f"free {m['free']:.0f}, mmapped {m['mmapped']:.0f} MB")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('pid', type=int)
    ap.add_argument('--log', required=True, help="the process's TRIMHOOK_LOG file")
    ap.add_argument('--json', action='store_true')
    args = ap.parse_args()
    r = split(args.pid, args.log)
    print(json.dumps(r) if args.json else text(r))


if __name__ == '__main__':
    main()
