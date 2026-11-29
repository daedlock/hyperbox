#!/usr/bin/env python3
"""The QML objects the window makes at start, for Settings, for a new message and for Settings ›
Booking (HB-137's method: qmlprofiler's "creating" events on a debug build). Runs the capture driver
crates/app/tests/capture/ObjectCount.qml on a private D-Bus and prints each phase's count:

    python3 tools/qml_objects.py
"""
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import hb  # noqa: E402


PHASES = ["start", "settings", "compose", "booking"]


def count(trace):
    """The objects made before each phase marker (the driver's `mark`, in phase order)."""
    root = ET.parse(trace).getroot()
    creating, marks = set(), set()
    for event in root.iter("event"):
        if event.findtext("type") != "Creating":
            continue
        creating.add(event.get("index"))
        if (event.findtext("filename") or "").endswith("ObjectCount.qml") and (event.findtext("details") or "").endswith("/QtObject"):
            marks.add(event.get("index"))
    ranges = sorted((int(r.get("startTime")), r.get("eventIndex")) for r in root.iter("range"))
    made, phases = 0, []
    for _, index in ranges:
        if index in marks:
            phases.append((PHASES[len(phases)], made))
        elif index in creating:
            made += 1
    return phases


def main():
    meta = hb.metadata()
    capture = hb.binary("capture", meta)
    driver = ROOT / "crates/app/tests/capture/ObjectCount.qml"
    with tempfile.TemporaryDirectory(prefix="hyperbox-objects-") as tmp:
        trace = Path(tmp) / "trace.qtd"
        cmd = ["qmlprofiler", "--include", "creating,debugmessages", "-o", str(trace),
               str(capture), f"file://{driver}", str(Path(tmp) / "out.png"), "1440", "900", "dark"]
        code = hb.run_private(cmd, hb.qml_env(), stderr=subprocess.DEVNULL, timeout=120)
        if code is None or not trace.exists():
            sys.exit("qml_objects: no trace (the run did not finish)")
        phases = count(trace)
    if not phases:
        sys.exit("qml_objects: no phase lines in the trace")
    last = 0
    for name, made in phases:
        print(f"{name:10} {made:7d}  (+{made - last})")
        last = made


if __name__ == "__main__":
    main()
