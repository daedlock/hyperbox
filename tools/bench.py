#!/usr/bin/env python3
"""Run hyperbox-bench and report frame intervals and memory per scenario; compare a run with a baseline.

Usage: bench.py [--label NAME] [--rows N] [--only scroll,flick] [--env KEY=VALUE ...] [--data DIR]
                [--headless] [--compare BASELINE.json] [--report RUN.json]
       bench.py --merge RUN.json RUN.json ... --out BASELINE.json
Writes target/bench/<label>.json and target/bench/<label>.md, and prints the table.

The display: the real desktop by default, or a headless Weston on the GPU (--headless, Linux, 60 Hz),
which leaves the desktop alone and gives the same display on every run. The refresh comes from the
headless output, from hyprctl on the real Hyprland desktop, else from the idle frames (macOS).

Memory: a sample every --mem-every seconds and at each scenario's start and end. Linux: PSS of the
bench's process tree (smaps_rollup; the main process's anonymous PSS apart). macOS: phys_footprint
(what Activity Monitor shows). See tools/mem/README.md.

--compare: after the run (or for the run in --report, with no new run), fails with exit code 1 when a
scenario of the baseline is worse in the run than the limits in LIMITS say, and prints one line per
failure.
"""
import argparse
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / 'mem'))
import memtree  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / 'target' / 'bench'
BIN = ROOT / 'target' / 'release' / 'hyperbox-bench'
MACOS = sys.platform == 'darwin'
PRIVATE_BUS = [] if MACOS else ['dbus-run-session', f"--config-file={ROOT / 'tools/dbus/session.conf'}", '--']
HEADLESS_HZ = 60
# Qt's frame timing log (QSG_RENDER_TIMING), whole ms. Basic loop: one line per frame on the GUI
# thread. Threaded loop: the GUI thread prepares (polish, animations), the render thread draws.
BASIC = re.compile(r'frame rendered in \d+ms, polish=(\d+), sync=(\d+), render=(\d+), swap=\d+')
GUI = re.compile(r'Frame prepared, polish=(\d+) ms, lock=\d+ ms, blockedForSync=\d+ ms, animations=(\d+) ms')
RENDER = re.compile(r'\[render thread [^]]+\] syncAndRender: frame rendered in \d+ms, sync=(\d+), render=(\d+), swap=\d+')
MARKER = re.compile(r'BENCH-(START|END) (\S+)$|BENCH-SYNCED (\d+) ms, (\d+) rows loaded')

# --compare limits. A frame measure fails when it is more than `ratio` times the baseline AND more than
# `floor` above it. The floors are the noise of three runs of main on one machine: a short scenario has
# 90 to 370 frames, so its p99 is its 1st to 4th worst frame, and one late frame moves it by a refresh
# interval (the p99 floor is one refresh interval of the run). The baseline is the worst of several runs
# (--merge), so the limits start from the noise, not from one lucky run.
# Memory fails when it is more than `ratio` times the baseline or `floor` MB above it, whichever is larger.
LIMITS = {
    'p99': {'ratio': 1.10, 'floor': None},      # ms between presented frames, 99th percentile
    'missed': {'ratio': 1.10, 'floor': 5},      # frames over 1.5 refresh intervals
    'latency': {'ratio': 1.10, 'floor': 2.0},   # ms from an action to its first frame, median and p95
    'memory': {'ratio': 1.05, 'floor': 25},     # MB at start, peak and rest
}


def refresh_hz(args, env):
    if args.headless:
        return HEADLESS_HZ
    # hyprctl knows the real desktop only: not a display the caller picked with --env.
    if shutil.which('hyprctl') and env.get('WAYLAND_DISPLAY') == os.environ.get('WAYLAND_DISPLAY'):
        run = subprocess.run(['hyprctl', 'monitors', '-j'], capture_output=True, text=True)
        if run.returncode == 0:
            mons = json.loads(run.stdout)
            focused = [m for m in mons if m.get('focused')] or mons
            if focused:
                return float(focused[0]['refreshRate'])
    return None


def stats(values, budget):
    if not values:
        return None
    a = sorted(values)
    n = len(a)
    q = lambda p: a[min(n - 1, int(p * n))]
    return {'frames': n, 'fps': round(1000 * n / sum(a), 1), 'median': round(q(.5), 2), 'p95': round(q(.95), 2),
            'p99': round(q(.99), 2), 'max': round(a[-1], 2),
            # A frame that took longer than 1.5 refresh intervals missed at least one refresh.
            'missed': sum(v > 1.5 * budget for v in a)}


class Headless:
    """A headless Weston on the GPU for the run (Linux): the bench's window never shows on the desktop."""

    def __enter__(self):
        if not shutil.which('weston'):
            sys.exit('bench: --headless needs weston')
        self.socket = f'hyperbox-bench-{os.getpid()}'
        runtime = pathlib.Path(os.environ.get('XDG_RUNTIME_DIR', '/tmp'))
        self.proc = subprocess.Popen(['weston', '--backend=headless', '--renderer=gl', f'--socket={self.socket}',
                                      '--idle-time=0', '--width=1920', '--height=1200',
                                      f'--refresh-rate={HEADLESS_HZ * 1000}'],
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(100):
            if (runtime / self.socket).exists():
                return self
            time.sleep(0.05)
        self.proc.kill()
        sys.exit('bench: the headless weston did not start')

    def __exit__(self, *exc):
        self.proc.terminate()
        self.proc.wait()


class Recorder:
    """Runs the bench, keeps its output, and samples the memory of its process tree."""

    def __init__(self, cmd, env, every, timeout):
        self.every, self.timeout = every, timeout
        self.out, self.err, self.events, self.samples = [], [], [], []
        self.t0 = time.monotonic()
        self.wake = threading.Event()
        self.proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                     errors='replace', start_new_session=True)
        self.readers = [threading.Thread(target=self.read, args=(s, keep), daemon=True)
                        for s, keep in ((self.proc.stdout, self.out), (self.proc.stderr, self.err))]
        for r in self.readers:
            r.start()

    def now(self):
        return time.monotonic() - self.t0

    def read(self, stream, keep):
        for line in stream:
            keep.append(line)
            m = MARKER.search(line.rstrip('\n'))
            if m:
                self.events.append((self.now(), m.group(1) or 'SYNCED', m.group(2), m.group(4)))
                self.wake.set()  # a sample at once, at the scenario's edge

    def bench_pid(self):
        """The bench process: the run itself on macOS, the child of the private bus on Linux."""
        if not PRIVATE_BUS:
            return self.proc.pid
        for p in memtree.tree(self.proc.pid):
            try:
                if os.path.realpath(f'/proc/{p}/exe') == str(BIN.resolve()):
                    return p
            except OSError:
                pass
        return None

    def wait(self):
        pid = None
        while self.proc.poll() is None:
            if self.now() > self.timeout:
                os.killpg(self.proc.pid, signal.SIGKILL)
                self.proc.wait()
                sys.exit(f'bench: no result after {self.timeout} s\n{"".join(self.err)[-3000:]}')
            pid = pid or self.bench_pid()
            if pid:
                s = memtree.sample(pid)
                if s:
                    self.samples.append((self.now(), s))
            self.wake.wait(self.every)
            self.wake.clear()
        for r in self.readers:
            r.join()
        return self.proc.returncode, ''.join(self.out) + ''.join(self.err)


def memory_report(rec, names):
    """Memory in MB: the run's start (the list loaded), peak and rest (after the `rest` scenario), and
    each scenario's start, peak and end. On Linux, `anon` is the main process's anonymous PSS."""
    linux = not MACOS
    samples = [(t, s['total'], s['main'].get('pss_anon')) for t, s in rec.samples]
    if not samples:
        return None, {}
    at = lambda t: next((s for s in samples if s[0] >= t), samples[-1])  # the first sample from t on
    before = lambda t: next((s for s in reversed(samples) if s[0] <= t), samples[0])
    synced = next((e[0] for e in rec.events if e[1] == 'SYNCED'), samples[0][0])
    ends = [e[0] for e in rec.events if e[1] == 'END']
    last = ends[-1] if ends else samples[-1][0]
    # Rest: at the end of the `rest` scenario (two minutes with no input), else at the end of the run.
    rest = next((e[0] for e in rec.events if e[1] == 'END' and e[2] == 'rest'), last)
    run = [s for s in samples if synced <= s[0] <= last] or samples
    pick = lambda s: {'total': s[1], **({'anon': s[2]} if linux else {})}
    summary = {'kind': 'pss' if linux else 'footprint', 'unit': 'MB', 'every_s': rec.every,
               'start': pick(at(synced)), 'peak': pick(max(run, key=lambda s: s[1])), 'rest': pick(before(rest)),
               'samples': [[round(t - synced, 1), total, anon] if linux else [round(t - synced, 1), total]
                           for t, total, anon in samples]}
    per = {}
    for name in names:
        start = next((e[0] for e in rec.events if e[1] == 'START' and e[2] == name), None)
        end = next((e[0] for e in rec.events if e[1] == 'END' and e[2] == name), None)
        if start is None or end is None:
            continue
        inside = [s for s in samples if start <= s[0] <= end] or [at(start)]
        per[name] = {'start': at(start)[1], 'peak': max(s[1] for s in inside), 'end': before(end)[1]}
    return summary, per


def build():
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'hyperbox', '--bin', 'hyperbox-bench'], cwd=ROOT, check=True)


def run_bench(args):
    build()
    # A fresh temp folder per run: the bench keeps its settings and home (page heights) there, and a
    # warm home from an earlier run would change both speed and memory.
    work = pathlib.Path(tempfile.mkdtemp(prefix='hyperbox-bench-'))
    env = dict(os.environ, QSG_INFO='1', QSG_RENDER_TIMING='1', TMPDIR=str(work))
    env.update(kv.split('=', 1) for kv in args.env)
    if args.data:
        data = work / 'data'
        data.mkdir()
        for f in pathlib.Path(args.data).glob('*.sqlite*'):
            shutil.copy2(f, data / f.name)
        env['HYPERBOX_DATA_DIR'] = str(data)
    headless = Headless() if args.headless else None
    try:
        if headless:
            headless.__enter__()
            env.update(WAYLAND_DISPLAY=headless.socket, QT_QPA_PLATFORM='wayland')
        rec = Recorder([*PRIVATE_BUS, str(BIN), str(args.rows)] + ([args.only] if args.only else []), env,
                       args.mem_every, args.timeout)
        code, log = rec.wait()
    finally:
        if headless:
            headless.__exit__()
        shutil.rmtree(work)
    marker = log.find('BENCH {')
    if code != 0 or marker < 0:
        sys.exit(f'hyperbox-bench failed ({code}):\n{log[-3000:]}')
    data = json.loads(log[marker + 6:].split('\n', 1)[0])

    hz = refresh_hz(args, env)
    idle = sorted(next(r for r in data['results'] if r['name'] == 'idle')['ticks'])
    budget = 1000 / hz if hz else idle[len(idle) // 2]
    loop = re.search(r'qt\.scenegraph\.general: (\w+) render loop', log)
    backend = re.search(r'Creating QRhi with backend (\w+)', log)
    gpu = re.search(r'RENDERER: (.+?)(?: VERSION|$)', log, re.M) or re.search(r'Physical device \d+: \'(.+?)\'', log)
    loaded = next((int(e[3]) for e in rec.events if e[1] == 'SYNCED'), None)

    def costs(name):
        """Per-frame CPU cost in this scenario, without the wait for the display: GUI thread
        (polish + animations) and render thread (sync + render), as {gui, render} lists."""
        part = log[log.find(f'BENCH-START {name}\n'):log.find(f'BENCH-END {name}\n')]
        gui = [int(a) + int(b) for a, b in GUI.findall(part)]
        render = [int(a) + int(b) for a, b in RENDER.findall(part)]
        for polish, sync, rnd in BASIC.findall(part):
            gui.append(int(polish))
            render.append(int(sync) + int(rnd))
        return {'gui': gui, 'render': render}

    def cost_stats(values):
        a = sorted(values)
        return {'median': a[len(a) // 2], 'p99': a[min(len(a) - 1, int(.99 * len(a)))], 'max': a[-1]} if a else None

    memory, per = memory_report(rec, [r['name'] for r in data['results']])
    return {'label': args.label, 'date': time.strftime('%Y-%m-%d'), 'platform': sys.platform,
            'display': 'headless weston' if args.headless else 'desktop', 'env': args.env, 'refresh_hz': hz,
            'budget_ms': round(budget, 2), 'render_loop': loop.group(1) if loop else '?',
            'backend': backend.group(1) if backend else '?', 'gpu': gpu.group(1).strip() if gpu else '?',
            'rows': data['rows'], 'rows_loaded': loaded, 'window': f"{data['width']}x{data['height']}",
            'memory': memory,
            'scenarios': [{'name': r['name'], 'ticks': stats(r['ticks'], budget), 'swaps': stats(r['swaps'], budget),
                           'latency_ms': stats(r.get('latency', []), budget), 'memory_mb': per.get(r['name']),
                           **{f'{k}_cost_ms': cost_stats(v) for k, v in costs(r['name']).items()}}
                          for r in data['results']]}


def markdown(report):
    hz, mem = report['refresh_hz'], report.get('memory')
    lines = [f"# Frame intervals and memory: {report['label']}", '',
             f"{report['gpu']}, {report['backend']}, {report['render_loop']} render loop, {report.get('display', '?')}, "
             f"{hz or '?'} Hz (budget {report['budget_ms']} ms), window {report['window']}, {report['rows']} rows"
             + (f", {report['rows_loaded']} loaded" if report.get('rows_loaded') else '') + '.'
             + (f" Env: {' '.join(report['env'])}." if report['env'] else ''), '']
    if mem:
        anon = lambda p: f" (main anonymous {p['anon']:.0f})" if p.get('anon') is not None else ''
        lines += [f"Memory ({mem['kind']}, MB, the process tree): start {mem['start']['total']:.0f}{anon(mem['start'])}, "
                  f"peak {mem['peak']['total']:.0f}{anon(mem['peak'])}, rest {mem['rest']['total']:.0f}{anon(mem['rest'])}. "
                  'Start: when the list has loaded. Rest: at the end of the rest scenario (else of the run).', '']
    lines += ['Intervals between presented frames (frameSwapped) in ms. Missed: intervals over 1.5 refresh intervals. '
              'Cost: CPU ms per frame without the wait for the display (Qt timing log, whole ms), median / p99 / max. '
              'GUI stall: the longest gap between GUI-thread ticks. Latency: ms from the action to the first frame '
              'that shows its result (real-mail scenarios), median / max (count). Memory: MB at the scenario\'s '
              'start / peak / end.', '',
              '| Scenario | Frames | FPS | Median | p95 | p99 | Max | Missed | GUI cost | Render cost | GUI stall | Latency | Memory |',
              '| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | --- | --- |']
    fmt = lambda c: f"{c['median']} / {c['p99']} / {c['max']}" if c else '–'
    lat = lambda c: f"{c['median']} / {c['max']} ({c['frames']})" if c else '–'
    memf = lambda m: f"{m['start']:.0f} / {m['peak']:.0f} / {m['end']:.0f}" if m else '–'
    for s in report['scenarios']:
        v = s['swaps']
        if v:
            lines.append(f"| {s['name']} | {v['frames']} | {v['fps']} | {v['median']} | {v['p95']} | {v['p99']} | {v['max']} "
                         f"| {v['missed']} | {fmt(s['gui_cost_ms'])} | {fmt(s['render_cost_ms'])} "
                         f"| {s['ticks']['max'] if s['ticks'] else '–'} | {lat(s['latency_ms'])} | {memf(s.get('memory_mb'))} |")
    return '\n'.join(lines) + '\n'


def compare(run, base):
    """(failures, notes): one line per measure over its limit, and the lines that need no failure."""
    fails, notes = [], []
    for key in ('platform', 'display', 'gpu', 'refresh_hz', 'window', 'rows', 'rows_loaded'):
        if run.get(key) != base.get(key):
            notes.append(f"note: {key} differs: run {run.get(key)!r}, baseline {base.get(key)!r}")

    def frame(where, what, got, want, limit):
        if got is None or want is None:
            return
        lim = LIMITS[limit]
        floor = run['budget_ms'] if lim['floor'] is None else lim['floor']
        if got > want * lim['ratio'] and got - want > floor:
            fails.append(f"FAIL {where}: {what} {got} > baseline {want} (limit: +{round((lim['ratio'] - 1) * 100)}% "
                         f"and +{floor})")

    runs = {s['name']: s for s in run['scenarios']}
    for b in base['scenarios']:
        r = runs.get(b['name'])
        if not r:
            notes.append(f"note: {b['name']}: not in this run")
            continue
        if b.get('swaps') and r.get('swaps'):
            frame(b['name'], 'p99 ms', r['swaps']['p99'], b['swaps']['p99'], 'p99')
            frame(b['name'], 'missed frames', r['swaps']['missed'], b['swaps']['missed'], 'missed')
        if b.get('latency_ms') and r.get('latency_ms'):
            for q in ('median', 'p95'):
                frame(b['name'], f'latency {q} ms', r['latency_ms'][q], b['latency_ms'][q], 'latency')

    bm, rm = base.get('memory'), run.get('memory')
    if bm and rm:
        if bm['kind'] != rm['kind']:
            notes.append(f"note: memory not compared: run {rm['kind']}, baseline {bm['kind']}")
        else:
            lim = LIMITS['memory']
            for point in ('start', 'peak', 'rest'):
                got, want = rm[point]['total'], bm[point]['total']
                allowed = max(want * lim['ratio'], want + lim['floor'])
                if got > allowed:
                    fails.append(f"FAIL memory {point}: {got:.0f} MB > {allowed:.0f} MB (baseline {want:.0f} MB, "
                                 f"limit: +{round((lim['ratio'] - 1) * 100)}% or +{lim['floor']} MB)")
    elif bm:
        notes.append('note: memory not compared: this run has no memory samples')
    return fails, notes


def merge(reports):
    """One baseline from several runs: the first run, with the worst value of each compared measure."""
    base = json.loads(json.dumps(reports[0]))
    base['label'] = 'worst of ' + ', '.join(r['label'] for r in reports)
    base['runs'] = len(reports)
    for s in base['scenarios']:
        same = [x for r in reports for x in r['scenarios'] if x['name'] == s['name']]
        for part, keys in (('swaps', ('p99', 'missed')), ('latency_ms', ('median', 'p95'))):
            if s.get(part) and all(x.get(part) for x in same):
                for k in keys:
                    s[part][k] = max(x[part][k] for x in same)
        if s.get('memory_mb') and all(x.get('memory_mb') for x in same):
            for k in ('start', 'peak', 'end'):
                s['memory_mb'][k] = max(x['memory_mb'][k] for x in same)
    if base.get('memory') and all(r.get('memory') for r in reports):
        for point in ('start', 'peak', 'rest'):
            base['memory'][point] = max((r['memory'][point] for r in reports), key=lambda p: p['total'])
    return base


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--label', default='default')
    ap.add_argument('--rows', type=int, default=10000)
    ap.add_argument('--env', action='append', default=[])
    ap.add_argument('--only', help='comma-separated scenarios; idle always runs. Without it, every scenario but soak and background')
    ap.add_argument('--data', help='a folder with mail.sqlite and queue.sqlite (a copy of real mail); the bench runs '
                    'offline on a fresh copy of it, so its actions never change the folder')
    ap.add_argument('--headless', action='store_true', help='run in a headless Weston on the GPU (Linux)')
    ap.add_argument('--mem-every', type=float, default=1.0, help='seconds between memory samples (default 1)')
    ap.add_argument('--timeout', type=int, default=1200, help='seconds before the run is stopped (default 1200)')
    ap.add_argument('--compare', metavar='BASELINE', help='a baseline JSON; exit 1 when the run is worse')
    ap.add_argument('--report', metavar='RUN', help='with --compare: compare this saved run, run no bench')
    ap.add_argument('--merge', nargs='+', metavar='RUN', help='write a baseline (to --out) from saved runs: the '
                    'worst value of each compared measure; run no bench')
    ap.add_argument('--out', help='with --merge: the baseline file to write')
    args = ap.parse_args()
    if args.headless and MACOS:
        sys.exit('bench: --headless is for Linux')
    if args.report and not args.compare:
        sys.exit('bench: --report needs --compare')

    if args.merge:
        if not args.out:
            sys.exit('bench: --merge needs --out')
        base = merge([json.loads(pathlib.Path(r).read_text()) for r in args.merge])
        pathlib.Path(args.out).write_text(json.dumps(base, indent=1))
        (pathlib.Path(args.out).with_suffix('.md')).write_text(markdown(base))
        print(markdown(base))
        return
    if args.report:
        report = json.loads(pathlib.Path(args.report).read_text())
    else:
        report = run_bench(args)
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / f'{args.label}.json').write_text(json.dumps(report, indent=1))
        text = markdown(report)
        (OUT / f'{args.label}.md').write_text(text)
        print(text)

    if args.compare:
        base = json.loads(pathlib.Path(args.compare).read_text())
        fails, notes = compare(report, base)
        for line in notes + fails:
            print(line)
        if fails:
            sys.exit(f"bench: {len(fails)} measure(s) over the limits of {args.compare}")
        print(f"bench: within the limits of {args.compare}")


if __name__ == '__main__':
    main()
