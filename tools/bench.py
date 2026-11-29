#!/usr/bin/env python3
"""Run hyperbox-bench on the real display and report the frame intervals per scenario.

Usage: bench.py [--label NAME] [--rows N] [--only scroll,flick] [--env KEY=VALUE ...]
Writes target/bench/<label>.json and target/bench/<label>.md, and prints the table.
The display refresh comes from hyprctl when it exists, else from the idle frames.
"""
import argparse, json, os, pathlib, re, shutil, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / 'target' / 'bench'
BIN = ROOT / 'target' / 'release' / 'hyperbox-bench'
# Qt's frame timing log (QSG_RENDER_TIMING), whole ms. Basic loop: one line per frame on the GUI
# thread. Threaded loop: the GUI thread prepares (polish, animations), the render thread draws.
BASIC = re.compile(r'frame rendered in \d+ms, polish=(\d+), sync=(\d+), render=(\d+), swap=\d+')
GUI = re.compile(r'Frame prepared, polish=(\d+) ms, lock=\d+ ms, blockedForSync=\d+ ms, animations=(\d+) ms')
RENDER = re.compile(r'\[render thread [^]]+\] syncAndRender: frame rendered in \d+ms, sync=(\d+), render=(\d+), swap=\d+')


def refresh_hz():
    if shutil.which('hyprctl'):
        mons = json.loads(subprocess.run(['hyprctl', 'monitors', '-j'], capture_output=True, text=True).stdout)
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


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--label', default='default')
    ap.add_argument('--rows', type=int, default=10000)
    ap.add_argument('--env', action='append', default=[])
    ap.add_argument('--only', help='comma-separated scenarios; idle always runs')
    ap.add_argument('--data', help='a folder with mail.sqlite and queue.sqlite (a copy of real mail); the bench runs '
                    'offline on a fresh copy of it, so its actions never change the folder')
    args = ap.parse_args()

    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'hyperbox', '--bin', 'hyperbox-bench'], cwd=ROOT, check=True)
    env = dict(os.environ, QSG_INFO='1', QSG_RENDER_TIMING='1')
    env.update(kv.split('=', 1) for kv in args.env)
    work = None
    if args.data:
        work = pathlib.Path(tempfile.mkdtemp(prefix='hyperbox-bench-data-'))
        for f in pathlib.Path(args.data).glob('*.sqlite*'):
            shutil.copy2(f, work / f.name)
        env['HYPERBOX_DATA_DIR'] = str(work)
    try:
        run = subprocess.run([str(BIN), str(args.rows)] + ([args.only] if args.only else []), env=env, capture_output=True, text=True, timeout=180)
    finally:
        if work:
            shutil.rmtree(work)
    log = run.stdout + run.stderr
    marker = log.find('BENCH ')
    if run.returncode != 0 or marker < 0:
        sys.exit(f'hyperbox-bench failed ({run.returncode}):\n{log[-3000:]}')
    data = json.loads(log[marker + 6:].split('\n', 1)[0])

    hz = refresh_hz()
    idle = sorted(next(r for r in data['results'] if r['name'] == 'idle')['ticks'])
    budget = 1000 / hz if hz else idle[len(idle) // 2]
    loop = re.search(r'qt\.scenegraph\.general: (\w+) render loop', log)
    backend = re.search(r'Creating QRhi with backend (\w+)', log)
    gpu = re.search(r'RENDERER: (.+?)(?: VERSION|$)', log, re.M) or re.search(r'Physical device \d+: \'(.+?)\'', log)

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

    report = {'label': args.label, 'env': args.env, 'refresh_hz': hz, 'budget_ms': round(budget, 2),
              'render_loop': loop.group(1) if loop else '?', 'backend': backend.group(1) if backend else '?',
              'gpu': gpu.group(1).strip() if gpu else '?', 'rows': data['rows'],
              'window': f"{data['width']}x{data['height']}",
              'scenarios': [{'name': r['name'], 'ticks': stats(r['ticks'], budget), 'swaps': stats(r['swaps'], budget),
                             'latency_ms': stats(r.get('latency', []), budget),
                             **{f'{k}_cost_ms': cost_stats(v) for k, v in costs(r['name']).items()}}
                            for r in data['results']]}

    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / f'{args.label}.json').write_text(json.dumps(report, indent=1))
    lines = [f"# Frame intervals: {args.label}", '',
             f"{report['gpu']}, {report['backend']}, {report['render_loop']} render loop, "
             f"{hz or '?'} Hz (budget {report['budget_ms']} ms), window {report['window']}, {report['rows']} rows."
             + (f" Env: {' '.join(args.env)}." if args.env else ''), '',
             'Intervals between presented frames (frameSwapped) in ms. Missed: intervals over 1.5 refresh intervals. '
             'Cost: CPU ms per frame without the wait for the display (Qt timing log, whole ms), median / p99 / max. '
             'GUI stall: the longest gap between GUI-thread ticks. Latency: ms from the action to the first frame '
             'that shows its result (real-mail scenarios), median / max (count).', '',
             '| Scenario | Frames | FPS | Median | p95 | p99 | Max | Missed | GUI cost | Render cost | GUI stall | Latency |',
             '| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | --- |']
    fmt = lambda c: f"{c['median']} / {c['p99']} / {c['max']}" if c else '–'
    lat = lambda c: f"{c['median']} / {c['max']} ({c['frames']})" if c else '–'
    for s in report['scenarios']:
        v = s['swaps']
        if v:
            lines.append(f"| {s['name']} | {v['frames']} | {v['fps']} | {v['median']} | {v['p95']} | {v['p99']} | {v['max']} "
                         f"| {v['missed']} | {fmt(s['gui_cost_ms'])} | {fmt(s['render_cost_ms'])} "
                         f"| {s['ticks']['max'] if s['ticks'] else '–'} | {lat(s['latency_ms'])} |")
    text = '\n'.join(lines) + '\n'
    (OUT / f'{args.label}.md').write_text(text)
    print(text)


if __name__ == '__main__':
    main()
