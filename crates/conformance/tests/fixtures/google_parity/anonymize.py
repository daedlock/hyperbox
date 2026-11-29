#!/usr/bin/env python3
"""Makes a parity fixture (HB-192) from two reads of one real Google calendar: the series read
(singleEvents=false&showDeleted=true) and Google's own expansion (singleEvents=true), both
with the same timeMin and timeMax. Only times, rules, statuses, ids and etags stay; ids are
renamed, titles and every person, link and text are replaced. See README.md.

    python3 anonymize.py --zone Europe/Berlin --time-min 2025-11-01T00:00:00Z \
        --time-max 2028-12-01T00:00:00Z masters-*.json --instances instances-*.json \
        --out owner.json
"""
import argparse
import json
import re
from pathlib import Path

RID = re.compile(r"^(.*)_(\d{8}(T\d{6}Z)?)$")
KEPT = ("kind", "etag", "status", "start", "end", "originalStartTime", "recurrence",
        "visibility", "transparency")


def items(paths):
    out = []
    for path in paths:
        page = json.loads(Path(path).read_text())
        if page.get("kind") != "calendar#events":
            raise SystemExit(f"{path}: not an events page")
        out.extend(page.get("items", []))
    return out


class Names:
    """Each provider id becomes e1, e2…; an instance id keeps its RECURRENCE-ID suffix."""

    def __init__(self):
        self.names = {}

    def base(self, value):
        if value not in self.names:
            self.names[value] = f"e{len(self.names) + 1}"
        return self.names[value]

    def event(self, value):
        match = RID.match(value)
        if match and match.group(1) in self.names:
            return f"{self.names[match.group(1)]}_{match.group(2)}"
        if match:
            return f"{self.base(match.group(1))}_{match.group(2)}"
        return self.base(value)


def clean(event, names, titles):
    out = {key: event[key] for key in KEPT if key in event}
    out["id"] = names.event(event["id"])
    if event.get("recurringEventId"):
        out["recurringEventId"] = names.base(event["recurringEventId"])
    if event.get("status") != "cancelled":
        series = out.get("recurringEventId") or out["id"]
        out["summary"] = titles.setdefault(series, f"Event {len(titles) + 1}")
        own = (event.get("organizer") or {}).get("self", False)
        out["organizer"] = ({"email": "owner@example.com", "self": True} if own
                            else {"email": "someone@example.com"})
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("masters", nargs="+")
    parser.add_argument("--instances", nargs="+", required=True)
    parser.add_argument("--zone", required=True, help="the calendar's timeZone")
    parser.add_argument("--time-min", required=True)
    parser.add_argument("--time-max", required=True)
    parser.add_argument("--out", default="owner.json")
    args = parser.parse_args()
    names, titles = Names(), {}
    # Series first, so that instance ids keep their master's new name.
    masters = items(args.masters)
    for event in masters:
        if not event.get("recurringEventId"):
            names.base(event["id"])
    fixture = {
        "about": "The owner's calendar, anonymized: Google's own singleEvents=true list.",
        "calendar": {"timeZone": args.zone},
        "window": {"timeMin": args.time_min, "timeMax": args.time_max},
        "masters": [clean(e, names, titles) for e in masters],
        "instances": [clean(e, names, titles) for e in items(args.instances)
                      if e.get("status") != "cancelled"],
    }
    text = json.dumps(fixture, indent=1) + "\n"
    if "@" in text.replace("owner@example.com", "").replace("someone@example.com", ""):
        raise SystemExit("an address is left in the output: not written")
    Path(args.out).write_text(text)
    print(f"{args.out}: {len(fixture['masters'])} series-read events, "
          f"{len(fixture['instances'])} instances")


if __name__ == "__main__":
    main()
