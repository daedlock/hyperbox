#!/usr/bin/env python3
"""The C heap of a heaptrack recording, grouped by owner (MB).

    heaptrack --record-only -o <file> <command>          record (or soak.py --wrap "heaptrack …")
    heapclass.py <file>.zst                              live at the end, and at the peak
    heapclass.py <file>.zst --cost leaked|peak [--top 40] [--stacks]

`leaked` is what was not freed when the process ended: for a process stopped with SIGTERM or
SIGKILL, the live data at that moment (at rest, if it rested). `peak` is what was live at the
highest total. Both come from `heaptrack_print --flamegraph-cost-type`.

Each stack goes to one owner: the frame nearest the allocation that matches an owner rule (litehtml,
SQLite, images, fonts, QML, Qt Quick, the GPU driver, …; bare addresses under a GL or RHI frame are
the driver, which has no symbols) or a Hyperbox Rust crate (`hyperbox_sync`,
or `hyperbox::<module>` for the app crate). Only when no frame matches does a generic rule (Qt
containers, glib, Rust std) or "other" take it. `--stacks` prints the heaviest stacks of each owner.
"""
import argparse
import collections
import pathlib
import re
import subprocess
import tempfile

# Owner rules, checked on each frame from the allocation up; the first frame that matches decides.
OWNERS = [
    ('litehtml (mail page documents)', r'litehtml::|\bgumbo|HtmlContainer|MailDocument|LayoutWorker|maildocument'),
    ('SQLite (other)', r'\bsqlite3'),
    ('fonts: fontconfig', r'\bFc[A-Z]|\bFcConfig'),
    ('fonts: FreeType and HarfBuzz', r'\bFT_|\bft_|\bhb_|\bhb::'),
    ('Qt text and glyphs', r'QFont|QTextEngine|QTextLayout|QRawFont|QDistanceField|QSGText|QSGDistance|QSGRhiDistanceField|glyph|QTextDocument'),
    ('images: decode and pixmap cache', r'QImage|QPixmap|QQuickPixmap|QImageReader|QIcon|QSvg|png_|jpeg_|WebP|QSGPlainTexture'),
    ('QML JavaScript heap', r'QV4::MemoryManager|QV4::MM|QV4::Heap|QV4::Chunk|QV4::BlockAllocator|QV4::HugeItemAllocator'),
    ('QML compiled code and engine', r'QV4::|QQmlJS|QJSEngine|QQmlScript|QV4\b'),
    ('QML types, bindings and contexts', r'QQmlType|QQmlMetaType|QQmlPropertyCache|QQmlBinding|QQmlComponent|QQmlObjectCreator|QQmlData|QQmlEngine|QQmlContext|QQmlImport|QQmlTypeLoader|QQmlRefPointer|QQmlIncubat|QQmlDelegateModel|QQmlListModel'),
    ('Qt Quick scene graph and RHI', r'QSG|QRhi|QQuickWindow|QQuickRenderControl'),
    ('Qt Quick items', r'QQuick'),
    ('ICU', r'\bicu_|\bicu::|\bucol_|\bubrk_|\budata'),
    ('GPU driver (NVIDIA, EGL, Mesa)', r'libnvidia|libEGL|libGLX|libGL\b|_nv\d|\bnv[A-Z]|gallium|mesa|\begl[A-Z]|\bdri'),
    ('Wayland', r'\bwl_|wayland|QWayland'),
    ('D-Bus', r'\bzbus|dbus|QDBus'),
    ('zlib streams (IMAP COMPRESS, one per connection)', r'zlib_rs|\(deflate\.rs\)|\(inflate\.rs\)'),
]
RUST_CRATE = re.compile(r'\b(hyperbox(?:_[a-z0-9]+)?)::([a-z_][a-z0-9_]*)')
GENERIC = [
    ('Qt containers and objects (no owner frame)', r'\bQ[A-Z]\w+|qt_'),
    ('glib and gio', r'\bg_|\bgio'),
    ('Rust runtime and libraries (no Hyperbox frame)', r'\btokio::|\bstd::|\balloc::|\bcore::|\bhashbrown::|\bserde'),
]


HEX = re.compile(r'^0x[0-9a-f]+$')
# The NVIDIA driver has no symbols: its allocations show as bare addresses under a GL or RHI frame.
UNDER_GPU = re.compile(r'EGL|GLContext|OpenGL|QRhi|swapBuffers|QSGBatchRenderer|QSGRhi|QSGRenderThread|QQuickWindow')


def owner(frames):
    """`frames`: allocation first."""
    named = next((f for f in frames if not HEX.match(f)), '')
    if not named:
        return 'no symbols at all (heaptrack_print --print-leaks names the library)'
    if HEX.match(frames[0]) and 'ensurePipelineState' in named:
        return 'GPU driver: shader pipelines (one per material and render state)'
    if HEX.match(frames[0]) and UNDER_GPU.search(named):
        return 'GPU driver (NVIDIA, EGL, Mesa)'
    if any('pcache1' in f for f in frames[:12]):
        return 'SQLite page cache'
    for frame in frames:
        for name, pattern in OWNERS:
            if re.search(pattern, frame):
                return name
        m = RUST_CRATE.search(frame)
        if m:
            crate, module = m.groups()
            return f'Rust {crate}::{module}' if crate == 'hyperbox' else f'Rust {crate}'
    for name, pattern in GENERIC:
        if any(re.search(pattern, f) for f in frames):
            return name
    return 'other (no symbol)'


def folded(recording, cost):
    """Lines of `<root;…;allocation> <bytes>` from heaptrack_print."""
    with tempfile.NamedTemporaryFile(suffix='.folded') as out:
        subprocess.run(['heaptrack_print', '-f', str(recording), '--print-peaks=0', '--print-allocators=0',
                        '--print-temporary=0', '--print-leaks=0', '--flamegraph-cost-type', cost,
                        '-F', out.name], check=True, stdout=subprocess.DEVNULL)
        return pathlib.Path(out.name).read_text(errors='replace').splitlines()


def classify(lines):
    """({owner: bytes}, {owner: Counter(stack: bytes)})."""
    total, stacks = collections.Counter(), collections.defaultdict(collections.Counter)
    for line in lines:
        stack, _, cost = line.rpartition(' ')
        if not cost.isdigit() or not stack:
            continue
        frames = [f for f in stack.split(';') if f][::-1]
        name = owner(frames)
        total[name] += int(cost)
        stacks[name][';'.join(frames[:8])] += int(cost)
    return total, stacks


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('recording', help='heaptrack .zst (or .gz) file')
    ap.add_argument('--cost', choices=['leaked', 'peak'], action='append',
                    help='leaked (live at the end) and/or peak (live at the highest total); default both')
    ap.add_argument('--top', type=int, default=30)
    ap.add_argument('--stacks', action='store_true', help='the 3 heaviest stacks of each owner')
    args = ap.parse_args()
    for cost in args.cost or ['leaked', 'peak']:
        total, stacks = classify(folded(args.recording, cost))
        print(f"{'live at the end' if cost == 'leaked' else 'live at the peak'}: {sum(total.values()) / 2**20:.1f} MB")
        for name, size in total.most_common(args.top):
            print(f'{size / 2**20:8.1f} MB  {name}')
            if args.stacks:
                for stack, s in stacks[name].most_common(3):
                    print(f'{"":14}{s / 2**20:6.1f} MB  {stack[:300]}')
        print()


if __name__ == '__main__':
    main()
