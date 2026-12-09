#!/usr/bin/env python3
"""Where one Linux process's memory is, from /proc/<pid>/smaps (PSS in MB).

    anonclass.py <pid>            anonymous memory, classed by the shape of each mapping
    anonclass.py <pid> --files    all memory, grouped by mapping name (a library, [heap], a memfd)

The classes of anonymous memory, from the mapping's name, size and alignment:
- glibc main heap: the [heap] mapping (brk), the allocator's main arena.
- glibc thread arena: anonymous mappings on a 64 MiB boundary (each arena reserves 64 MiB). memory.rs
  limits the arenas; a growth here is allocations from threads other than the main one.
- thread stack: rw mappings of exactly 2 or 8 MiB (with or without a guard page).
- anon, 2 MiB multiple: large allocator spans (mmap'd blocks of Qt, the GPU driver, SQLite).
- reservation >= 1 GiB: an address-space pool (PartitionAlloc, a GPU heap); only its touched pages count.
- anon, other: the rest (mmap'd allocations above the glibc mmap threshold, JIT, small pools).
"""
import argparse
import collections
import re
import sys

MIB = 1 << 20
MAPPING = re.compile(r'^([0-9a-f]+)-([0-9a-f]+) (\S+) \S+ \S+ \S+\s*(.*)$')


def mappings(pid):
    """(start, end, perms, name, pss kB) for each mapping."""
    cur = None
    with open(f'/proc/{pid}/smaps') as f:
        for line in f:
            m = MAPPING.match(line)
            if m:
                cur = (int(m.group(1), 16), int(m.group(2), 16), m.group(3), m.group(4).strip())
            elif line.startswith('Pss:') and cur:
                yield (*cur, int(line.split()[1]))
                cur = None


def anon_class(start, end, perms, name):
    """The class of an anonymous mapping, or None for a file mapping."""
    if name == '[heap]':
        return 'glibc main heap'
    if name and not name.startswith('[anon'):
        return None
    size = end - start
    if size >= 1 << 30:
        return 'reservation >= 1 GiB'
    if start % (64 * MIB) == 0 or end % (64 * MIB) == 0:
        return 'glibc thread arena (64 MiB aligned)'
    if size in (8 * MIB, 8 * MIB + 4096, 2 * MIB, 2 * MIB + 4096) and 'rw' in perms:
        return 'thread stack (2 or 8 MiB)'
    if size % (2 * MIB) == 0 and size <= 64 * MIB:
        return 'anon, 2 MiB multiple'
    return 'anon, other'


def classify(pid):
    """{class: PSS MB} of the process's anonymous memory."""
    out = collections.Counter()
    for start, end, perms, name, pss in mappings(pid):
        cls = anon_class(start, end, perms, name)
        if cls:
            out[cls] += pss / 1024
    return out


def groups(pid):
    """{mapping name: PSS MB}: a file by its base name, anonymous memory as [anon], every memfd as one."""
    out = collections.Counter()
    for _, _, _, name, pss in mappings(pid):
        if not name:
            name = '[anon]'
        elif name.startswith('/memfd:'):
            name = 'memfd:' + name[7:].split(' ')[0]
        elif name.startswith('/'):
            name = name.rsplit('/', 1)[1]
        out[name] += pss / 1024
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('pid', type=int)
    ap.add_argument('--files', action='store_true', help='group all memory by mapping name')
    ap.add_argument('--top', type=int, default=25)
    args = ap.parse_args()
    if sys.platform != 'linux':
        sys.exit('anonclass: Linux only (macOS: vmmap --summary <pid>)')
    table = groups(args.pid) if args.files else classify(args.pid)
    print(f"{'all' if args.files else 'anonymous'} PSS {sum(table.values()):.0f} MB")
    for name, mb in table.most_common(args.top):
        print(f'{mb:7.1f} MB  {name}')


if __name__ == '__main__':
    main()
