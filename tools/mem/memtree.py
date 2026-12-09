#!/usr/bin/env python3
"""Memory of a process and all its children, in MB.

Linux: PSS from /proc/<pid>/smaps_rollup, summed over the tree (never RSS: RSS counts shared pages once
per process). The main process's PSS is also split into anonymous, file and shared memory.
macOS: phys_footprint from `footprint` (what Activity Monitor shows as Memory), summed over the tree,
and the main process's footprint peak.

    memtree.py <pid>                 one sample
    memtree.py <pid> --every 60      a sample every 60 s until the process ends
    memtree.py <pid> --json          JSON lines in place of text

bench.py imports `sample()`.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time

MACOS = sys.platform == 'darwin'
MB = 1024 * 1024


def _children_linux(pid):
    kids = []
    try:
        for task in os.listdir(f'/proc/{pid}/task'):
            with open(f'/proc/{pid}/task/{task}/children') as f:
                kids += [int(k) for k in f.read().split()]
    except OSError:
        pass
    return kids


def _children_macos(pid):
    out = subprocess.run(['ps', '-ax', '-o', 'pid=,ppid='], capture_output=True, text=True).stdout
    return [int(p) for p, pp in (line.split() for line in out.splitlines() if line.strip()) if int(pp) == pid]


def tree(pid):
    """The pid and all its descendants, the pid first."""
    children = _children_macos if MACOS else _children_linux
    found, todo = [], [pid]
    while todo:
        p = todo.pop(0)
        found.append(p)
        todo += children(p)
    return found


def _name(pid):
    if MACOS:
        out = subprocess.run(['ps', '-o', 'comm=', '-p', str(pid)], capture_output=True, text=True).stdout.strip()
        return out.rsplit('/', 1)[-1]
    try:
        with open(f'/proc/{pid}/comm') as f:
            return f.read().strip()
    except OSError:
        return '?'


def rollup(pid):
    """Linux: the fields of /proc/<pid>/smaps_rollup in MB ({'Pss': …, 'Pss_Anon': …}), or None when gone."""
    try:
        with open(f'/proc/{pid}/smaps_rollup') as f:
            text = f.read()
    except OSError:
        return None
    return {k: int(v) / 1024 for k, v in re.findall(r'^(\w+):\s+(\d+) kB', text, re.M)}


def footprint(pid):
    """macOS: (footprint, peak footprint) in MB, or None when the process is gone or not readable."""
    run = subprocess.run(['footprint', '-f', 'bytes', '--noCategories', '--pid', str(pid)],
                         capture_output=True, text=True)
    now = re.search(r'phys_footprint:\s+(\d+) B', run.stdout)
    peak = re.search(r'phys_footprint_peak:\s+(\d+) B', run.stdout)
    if run.returncode != 0 or not now:
        return None
    return int(now.group(1)) / MB, int(peak.group(1)) / MB if peak else None


def sample(pid):
    """{'total': MB of the tree, 'main': {…}, 'processes': [[name, MB], …]}, or None when pid is gone."""
    processes, main = [], None
    for p in tree(pid):
        if MACOS:
            fp = footprint(p)
            if fp is None:
                continue
            mb = fp[0]
            if p == pid:
                main = {'footprint': round(fp[0], 1), 'footprint_peak': round(fp[1], 1) if fp[1] else None}
        else:
            r = rollup(p)
            if r is None:
                continue
            mb = r.get('Pss', 0)
            if p == pid:
                main = {k.lower(): round(r.get(k, 0), 1) for k in ('Rss', 'Pss', 'Pss_Anon', 'Pss_File', 'Pss_Shmem')}
        processes.append([_name(p), round(mb, 1)])
    if main is None:
        return None
    return {'total': round(sum(mb for _, mb in processes), 1), 'main': main, 'processes': processes}


def line(s, label=''):
    main = ' '.join(f'{k}={v:.0f}' for k, v in s['main'].items() if v is not None)
    procs = ' '.join(f'{n}={mb:.0f}' for n, mb in s['processes'])
    return f"{label}{' ' if label else ''}total={s['total']:.0f} MB main[{main}] :: {procs}"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('pid', type=int)
    ap.add_argument('--every', type=float, help='seconds between samples; runs until the process ends')
    ap.add_argument('--json', action='store_true')
    args = ap.parse_args()
    start = time.monotonic()
    while True:
        s = sample(args.pid)
        if s is None:
            if args.every:
                return
            sys.exit(f'memtree: no process {args.pid}')
        t = round(time.monotonic() - start, 1)
        print(json.dumps({'t': t, **s}) if args.json else line(s, f't={t:.0f}'), flush=True)
        if not args.every:
            return
        time.sleep(args.every)


if __name__ == '__main__':
    main()
