#!/usr/bin/env python3
"""Time spent on checks, from tasks/checklog.csv (written by tasks/check.sh)."""
import csv
from collections import defaultdict
from pathlib import Path

path = Path(__file__).with_name("checklog.csv")
rows = list(csv.DictReader(open(path))) if path.exists() else []
per_check = defaultdict(list)
for r in rows:
    words = r["check"].split()
    name = " ".join(w for w in words[:3] if not w.startswith("-"))
    per_check[name].append(int(r["seconds"]))
total = sum(sum(v) for v in per_check.values())
print(f"{len(rows)} check runs, {total // 3600} h {total % 3600 // 60} min in total\n")
for name, secs in sorted(per_check.items(), key=lambda kv: -sum(kv[1])):
    print(f"{sum(secs) // 60:5} min  {len(secs):3} runs  avg {sum(secs) // len(secs):4} s  {name}")
