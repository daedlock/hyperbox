#!/usr/bin/env python3
"""Writes synthetic.json: a Google Calendar fixture for the parity test (HB-192), with the
series cases that break local expansion most often. Its `instances` list is what Google's
singleEvents=true read gives, made here with python-dateutil and zoneinfo: an expander that
shares no code with hyperbox-ical. The real check is the owner's fixture (see README.md).

    python3 synthetic.py   # needs python-dateutil
"""
import json
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo

from dateutil.rrule import rrulestr

UTC = timezone.utc
CALENDAR_ZONE = "Europe/Berlin"
TIME_MIN = datetime(2026, 9, 1, tzinfo=UTC)
TIME_MAX = datetime(2027, 5, 1, tzinfo=UTC)
ORGANIZER = {"email": "owner@example.com", "self": True}

masters, instances = [], []


def rfc3339(moment):
    return moment.astimezone(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


def basic(moment):
    return moment.astimezone(UTC).strftime("%Y%m%dT%H%M%SZ")


def local(zone, y, mo, d, h, mi):
    return datetime(y, mo, d, h, mi, tzinfo=ZoneInfo(zone))


def overlaps(start, end):
    """The event overlaps the read's bounds (all-day dates at the calendar's midnight)."""
    if isinstance(start, datetime):
        return end > TIME_MIN and start < TIME_MAX
    zone = ZoneInfo(CALENDAR_ZONE)
    begin = datetime(start.year, start.month, start.day, tzinfo=zone)
    finish = datetime(end.year, end.month, end.day, tzinfo=zone)
    return finish > TIME_MIN and begin < TIME_MAX


def boundary(value, zone=None):
    if isinstance(value, datetime):
        out = {"dateTime": value.isoformat()}
        if zone:
            out["timeZone"] = zone
        return out
    return {"date": value.isoformat()}


def series(uid, title, zone, start, length, rules, exdates=(), rdates=(), exceptions=None,
           cancelled=()):
    """A master and its expansion. `exceptions`: original start -> (new start, new title)."""
    exceptions = exceptions or {}
    etag = f'"{uid}-m"'
    timed = isinstance(start, datetime)
    lines = [f"RRULE:{rule}" for rule in rules]
    if timed:
        lines += [f"EXDATE;TZID={zone}:{d.strftime('%Y%m%dT%H%M%S')}" for d in exdates]
        lines += [f"RDATE;TZID={zone}:{d.strftime('%Y%m%dT%H%M%S')}" for d in rdates]
    else:
        lines += [f"EXDATE;VALUE=DATE:{d.strftime('%Y%m%d')}" for d in exdates]
        lines += [f"RDATE;VALUE=DATE:{d.strftime('%Y%m%d')}" for d in rdates]
    masters.append({
        "kind": "calendar#event", "id": uid, "etag": etag, "status": "confirmed",
        "summary": title, "start": boundary(start, zone if timed else None),
        "end": boundary(start + length, zone if timed else None),
        "recurrence": lines, "organizer": ORGANIZER,
    })
    starts = set()
    for rule in rules:
        if timed:
            # dateutil expands in the wall time of an aware DTSTART, as RFC 5545 says.
            naive = start.replace(tzinfo=None)
            text = rule
            if "UNTIL=" in rule:
                until = rule.split("UNTIL=")[1].split(";")[0]
                moment = datetime.strptime(until, "%Y%m%dT%H%M%SZ").replace(tzinfo=UTC)
                wall = moment.astimezone(ZoneInfo(zone)).replace(tzinfo=None)
                text = rule.replace(until, wall.strftime("%Y%m%dT%H%M%S"))
            for wall in rrulestr(f"RRULE:{text}", dtstart=naive):
                if wall.year > 2028:
                    break
                starts.add(wall.replace(tzinfo=ZoneInfo(zone)))
        else:
            naive = datetime(start.year, start.month, start.day)
            for wall in rrulestr(f"RRULE:{rule}", dtstart=naive):
                if wall.year > 2028:
                    break
                starts.add(wall.date())
    starts |= set(rdates)
    starts -= set(exdates)
    key = (lambda s: s.astimezone(UTC)) if timed else (lambda s: s)
    for original in sorted(starts, key=key):
        rid = basic(original) if timed else original.strftime("%Y%m%d")
        instance_id = f"{uid}_{rid}"
        original_key = original.astimezone(UTC) if timed else original
        moved = next((v for k, v in exceptions.items() if key(k) == original_key), None)
        is_cancelled = any(key(c) == original_key for c in cancelled)
        if is_cancelled:
            masters.append({
                "kind": "calendar#event", "id": instance_id, "status": "cancelled",
                "recurringEventId": uid,
                "originalStartTime": boundary(original, zone if timed else None),
            })
            continue
        # Whether Google gives an unchanged instance its master's etag is not known: this
        # fixture gives each one its own, so the parity test reports both cases.
        begin, summary, own_etag = original, title, f'"{instance_id}-i"'
        if moved:
            begin, summary = moved
            own_etag = f'"{instance_id}-x"'
        event = {
            "kind": "calendar#event", "id": instance_id, "etag": own_etag,
            "status": "confirmed", "summary": summary, "recurringEventId": uid,
            "originalStartTime": boundary(original, zone if timed else None),
            "start": boundary(begin, zone if timed else None),
            "end": boundary(begin + length, zone if timed else None),
            "organizer": ORGANIZER,
        }
        if moved:
            masters.append(dict(event))
        if overlaps(begin, begin + length):
            instances.append(event)


def single(uid, title, start, end):
    event = {
        "kind": "calendar#event", "id": uid, "etag": f'"{uid}"', "status": "confirmed",
        "summary": title, "start": boundary(start), "end": boundary(end),
        "organizer": ORGANIZER,
    }
    masters.append(event)
    instances.append(event)


hour = timedelta(hours=1)
# Twice a week in the calendar's zone across both daylight saving changes, with an EXDATE,
# a moved occurrence and a deleted one.
series("standup", "Standup", "Europe/Berlin", local("Europe/Berlin", 2026, 1, 5, 9, 0),
       timedelta(minutes=15), ["FREQ=WEEKLY;BYDAY=MO,WE"],
       exdates=[local("Europe/Berlin", 2026, 10, 28, 9, 0)],
       exceptions={local("Europe/Berlin", 2026, 11, 4, 9, 0):
                   (local("Europe/Berlin", 2026, 11, 4, 14, 0), "Standup (moved)")},
       cancelled=[local("Europe/Berlin", 2026, 11, 9, 9, 0)])
# Daily in another zone, with COUNT, across New York's changes.
series("ny", "New York sync", "America/New_York", local("America/New_York", 2026, 8, 20, 8, 30),
       timedelta(minutes=30), ["FREQ=DAILY;COUNT=200"])
# The last Friday of each month in London, with UNTIL in UTC.
series("review", "Monthly review", "Europe/London", local("Europe/London", 2026, 1, 30, 17, 0),
       hour, ["FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20271231T235959Z"])
# A birthday from before 1970, all-day, yearly.
series("birthday", "Birthday", None, date(1990, 3, 14), timedelta(days=1), ["FREQ=YEARLY"])
# Two days every other Saturday, with an all-day EXDATE and RDATE.
series("trip", "Trip", None, date(2026, 9, 5), timedelta(days=2),
       ["FREQ=WEEKLY;INTERVAL=2;BYDAY=SA;COUNT=10"], exdates=[date(2026, 10, 3)],
       rdates=[date(2026, 12, 26)])
# Thursdays with an RDATE, UNTIL at the end of the year.
series("thursday", "Thursday", "Europe/Berlin", local("Europe/Berlin", 2026, 9, 3, 10, 0), hour,
       ["FREQ=WEEKLY;BYDAY=TH;UNTIL=20261231T225959Z"],
       rdates=[local("Europe/Berlin", 2026, 12, 24, 10, 0)])
# The 31st of each month, in UTC: months without one are skipped.
series("payday", "Payday", "UTC", local("UTC", 2026, 1, 31, 12, 0), hour,
       ["FREQ=MONTHLY;BYMONTHDAY=31"])
# Daily at 02:30 in Berlin across the spring-forward night (2027-03-28 has no 02:30).
series("night", "Night job", "Europe/Berlin", local("Europe/Berlin", 2027, 3, 20, 2, 30),
       timedelta(minutes=20), ["FREQ=DAILY;COUNT=14"])
single("dentist", "Dentist", datetime(2026, 10, 12, 7, 0, tzinfo=UTC),
       datetime(2026, 10, 12, 8, 0, tzinfo=UTC))
single("holiday", "Holiday", date(2026, 12, 25), date(2026, 12, 27))
# An invitation to one occurrence of a series whose master the account cannot see.
orphan = {
    "kind": "calendar#event", "id": "hidden_20261201T150000Z", "etag": '"orphan"',
    "status": "confirmed", "summary": "One occurrence", "recurringEventId": "hidden",
    "originalStartTime": {"dateTime": "2026-12-01T15:00:00Z"},
    "start": {"dateTime": "2026-12-01T15:00:00Z"}, "end": {"dateTime": "2026-12-01T16:00:00Z"},
    "organizer": {"email": "someone@example.com"},
}
masters.append(orphan)
instances.append(orphan)

fixture = {
    "about": "Synthetic. Expected instances from python-dateutil, not from Google.",
    "calendar": {"timeZone": CALENDAR_ZONE},
    "window": {"timeMin": rfc3339(TIME_MIN), "timeMax": rfc3339(TIME_MAX)},
    "masters": masters,
    "instances": instances,
}
out = Path(__file__).with_name("synthetic.json")
out.write_text(json.dumps(fixture, indent=1) + "\n")
print(f"{out}: {len(masters)} master-read events, {len(instances)} instances")
