#!/usr/bin/env python3
"""Where development time goes: totals per task and per phase, and the waits named most.

Reads tasks/timelog.csv (one row per phase of a task; agents add a row when a phase ends).
"""
import csv
import re
from collections import Counter, defaultdict
from pathlib import Path

rows = list(csv.DictReader(open(Path(__file__).with_name("timelog.csv"))))
per_task = defaultdict(int)
per_phase = defaultdict(int)
rounds = Counter()
waits = Counter()
for r in rows:
    m = int(r["minutes"])
    per_task[r["task"]] += m
    per_phase[r["phase"]] += m
    if r["phase"] == "fix":
        rounds[r["task"]] += 1
    for w in filter(None, (w.strip() for w in re.split(r"[;]", r["waits"]))):
        waits[w.split(" (")[0]] += m

total = sum(per_task.values())
print(f"Total: {total // 60} h {total % 60} min over {len(per_task)} tasks\n")
print("Per phase:")
for phase, m in sorted(per_phase.items(), key=lambda kv: -kv[1]):
    print(f"  {phase:8} {m:5} min  {100 * m // total:3}%")
print("\nPer task:")
for task, m in sorted(per_task.items(), key=lambda kv: -kv[1]):
    print(f"  {task}  {m:5} min  fix rounds: {rounds[task]}")
print("\nWaits named in phases (minutes of the phases that named them):")
for w, m in waits.most_common(10):
    print(f"  {m:5} min  {w}")
