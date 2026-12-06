#!/usr/bin/env python3
"""The mail renderer's fidelity harness (docs/adr/0022).

It renders public mail templates (corpus.txt) as the reader shows them and scores each render
against a reference: the same page rendered by another build (a checkout of the Qt WebEngine
reader before 2026-12-06, or an earlier build of this one), so a change to the renderer shows
its effect per page. Everything lives in a work folder (default `~/.cache/hyperbox-fidelity`),
never in the repo.

    tools/fidelity/run.py fetch                 # the corpus into <work>/corpus
    tools/fidelity/run.py pages                 # <work>/html: the reader's page of each (mail_document)
    tools/fidelity/run.py render <name> [page]  # <work>/<name>/*.png with this checkout's capture tool
    tools/fidelity/run.py compare <ref> <name>  # <work>/pair/*.png and a report, worst first

`render` needs `python3 tools/hb.py build capture` and the `mail_document` example
(`cargo build -p hyperbox --example mail_document`) first. A render logs each page's height,
scale and widest draw; `render <name> <page>` renders that page only, as `<page>-dump.png`, and adds
the render tree and every draw to its log (for a page that differs).
"""

import os
import re
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORK = Path(os.environ.get("HYPERBOX_FIDELITY", Path.home() / ".cache" / "hyperbox-fidelity"))
LOOK = (
    "--hb-scheme:light;--hb-surface:#ffffff;--hb-fg:#16161a;--hb-muted:#3c3c43;--hb-subtle:#6b6b76;"
    "--hb-link:#3d2fd6;--hb-quote:#9a9aa3;--hb-hover:#f0f0f3;--hb-pressed:#e4e4e9;"
    '--hb-font:"Geist", sans-serif;--hb-size:14px;--hb-line:22px;--hb-show:"… Show quoted text"'
)
WIDTH, HEIGHT = 800, 6000


def corpus():
    for line in (ROOT / "tools/fidelity/corpus.txt").read_text().splitlines():
        if line.strip() and not line.startswith("#"):
            name, url = line.split()
            yield name, url


def fetch():
    out = WORK / "corpus"
    out.mkdir(parents=True, exist_ok=True)
    for name, url in corpus():
        path = out / f"{name}.html"
        if path.exists():
            continue
        with urllib.request.urlopen(url, timeout=30) as response:
            path.write_bytes(response.read())
        print(f"fetched {name}")


def pages():
    out = WORK / "html"
    out.mkdir(parents=True, exist_ok=True)
    files = sorted(str(p) for p in (WORK / "corpus").glob("*.html"))
    example = ROOT / "target/debug/examples/mail_document"
    subprocess.run([example, LOOK, str(out), *files], check=True)
    print(f"{len(files)} pages in {out}")


def render(name, only=None):
    out = WORK / name
    out.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, QML_XHR_ALLOW_FILE_READ="1", QT_LOGGING_RULES="hyperbox.page.debug=true")
    pages = [WORK / "html" / f"{only}.html"] if only else sorted((WORK / "html").glob("*.html"))
    for page in pages:
        stem = f"{page.stem}-dump" if only else page.stem
        png = out / f"{stem}.png"
        with open(out / f"{stem}.log", "w") as log:
            subprocess.run(
                ["timeout", "90", "python3", "tools/hb.py", "capture", str(ROOT / "tools/fidelity/Fidelity.qml"),
                 str(png), str(WIDTH), str(HEIGHT), "light"],
                cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT,
            )
        print(page.stem, "rendered" if png.exists() else "FAILED", flush=True)


def page_height(folder, stem):
    text = (folder / f"{stem}.log").read_text() if (folder / f"{stem}.log").exists() else ""
    found = re.search(r"PAGEHEIGHT (\d+)", text)
    return int(found.group(1)) if found else None


def score(a, b):
    from PIL import ImageChops, ImageFilter

    h = min(a.height, b.height)
    a = a.crop((0, 0, WIDTH, h)).convert("L").filter(ImageFilter.GaussianBlur(2))
    b = b.crop((0, 0, WIDTH, h)).convert("L").filter(ImageFilter.GaussianBlur(2))
    hist = ImageChops.difference(a, b).histogram()
    return round(sum(i * c for i, c in enumerate(hist)) / sum(hist) / 255 * 100, 2)


def compare(reference, name):
    from PIL import Image

    ref, mine, pair = Path(reference), WORK / name, WORK / "pair"
    pair.mkdir(parents=True, exist_ok=True)
    rows = []
    for png in sorted(mine.glob("*.png")):
        stem = png.stem
        other = ref / f"{stem}.png"
        if not other.exists():
            continue
        a, b = Image.open(png), Image.open(other)
        ha, hb = page_height(mine, stem) or a.height, page_height(ref, stem) or b.height
        a, b = a.crop((0, 0, WIDTH, min(ha, HEIGHT))), b.crop((0, 0, WIDTH, min(hb, HEIGHT)))
        side = Image.new("RGB", (2 * WIDTH + 10, max(a.height, b.height)), (128, 128, 128))
        side.paste(b, (0, 0))
        side.paste(a, (WIDTH + 10, 0))
        side.save(pair / f"{stem}.png")
        rows.append((score(a, b), stem, ha, hb))
    rows.sort(reverse=True)
    report = ["| page | mean difference % | height | reference height |", "|---|---|---|---|"]
    report += [f"| {stem} | {s} | {ha} | {hb} |" for s, stem, ha, hb in rows]
    (WORK / "report.md").write_text("\n".join(report) + "\n")
    print("\n".join(report))


def main():
    command = sys.argv[1] if len(sys.argv) > 1 else "help"
    if command == "fetch":
        fetch()
    elif command == "pages":
        pages()
    elif command == "render":
        render(sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else None)
    elif command == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        print(__doc__)
        sys.exit(64)


if __name__ == "__main__":
    main()
