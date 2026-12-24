import { test } from "node:test";
import assert from "node:assert/strict";
import { described } from "../src/dav/ical.ts";
import type { Described } from "../src/dav/ical.ts";
import { ALWAYS } from "../src/store.ts";

const DAY = 86_400;
const calendar = (...events: string[][]) => ["BEGIN:VCALENDAR", "VERSION:2.0", ...events.flatMap((lines) => ["BEGIN:VEVENT", "UID:e1", ...lines, "END:VEVENT"]), "END:VCALENDAR", ""].join("\r\n");
const utc = (text: string) => Date.parse(text) / 1000;
const stamp = (seconds: number) => new Date(seconds * 1000).toISOString().replace(/[-:]|\.000/g, "");

function span(...events: string[][]): [number, number] {
  const found = described(calendar(...events)) as Described;
  assert.equal(found.uid, "e1");
  return [found.first, found.last];
}

test("a time in UTC is exact", () => {
  const start = utc("2026-12-22T12:00:00Z");
  const from = (...lines: string[]) => span(["DTSTART:20261222T120000Z", ...lines]);
  assert.deepEqual(from("DTEND:20261222T130000Z"), [start, start + 3600]);
  assert.deepEqual(from("DURATION:P1DT2H3M4S"), [start, start + DAY + 7384]);
  assert.deepEqual(from("DURATION:P2W"), [start, start + 14 * DAY]);
  assert.deepEqual(from(), [start, start + 1], "one moment");
  assert.deepEqual(from("DTEND:20261222T110000Z"), [start, start + 1], "an end before the start");
  assert.deepEqual(from("DTEND:20261222T130000Z", "RRULE:FREQ=DAILY;UNTIL=20261224T120000Z"), [start, start + 2 * DAY + 3600]);
  assert.deepEqual(from("DURATION:PT1H", "RDATE:20261201T120000Z,20270101T120000Z"), [utc("2026-12-01T12:00:00Z"), utc("2027-01-01T13:00:00Z")]);
  assert.deepEqual(from("DURATION:PT1H", "RDATE;VALUE=PERIOD:20270101T120000Z/PT5H,20270102T120000Z/20270103T120000Z"), [start, utc("2027-01-03T12:00:00Z")]);
  assert.deepEqual(from("BEGIN:VALARM", "TRIGGER:-PT5M", "DURATION:P9D", "END:VALARM", "DURATION:PT1H"), [start, start + 3600], "an alarm is not the event");
  assert.deepEqual(span(["DTSTART;X=\"a:b;c\":20261222T120000Z", "DURATION:P", " T1H"]), [start, start + 3600], "a quoted colon, and a folded line");
});

test("a time in a time zone is in the span, wherever the zone is", () => {
  for (const [zone, offset] of [["Pacific/Kiritimati", 14], ["Etc/GMT+12", -12], ["Europe/Istanbul", 3]] as const) {
    const start = utc("2026-12-22T12:00:00Z") - offset * 3600;
    const [first, last] = span([`DTSTART;TZID=${zone}:20261222T120000`, `DTEND;TZID=${zone}:20261222T130000`]);
    assert.ok(first <= start && last >= start + 3600, zone);
    assert.ok(first >= start - 3 * DAY && last <= start + 3 * DAY, zone);
    const [day, end] = span(["DTSTART;VALUE=DATE:20261222"]);
    const midnight = utc("2026-12-22T00:00:00Z") - offset * 3600;
    assert.ok(day <= midnight && end >= midnight + DAY, zone);
  }
});

test("what has no end that is known here goes on for ever", () => {
  const start = "DTSTART:20261222T120000Z";
  for (const lines of [["RRULE:FREQ=WEEKLY"], ["RRULE:FREQ=YEARLY;COUNT=3;BYMONTH=2;BYMONTHDAY=29"], ["RRULE:FREQ=DAILY;UNTIL=soon"], ["RECURRENCE-ID;RANGE=THISANDFUTURE:20261222T110000Z"]]) {
    assert.deepEqual(span([start, ...lines]), [utc("2026-12-22T12:00:00Z"), ALWAYS], lines[0]);
  }
});

test("a time that cannot be read is each time, so no list leaves the event out", () => {
  for (const lines of [[], ["DTSTART:tomorrow"], ["DTSTART:20260231T120000Z"], ["DTSTART:20261222T250000Z"], ["DTSTART:20261222T120000Z", "DTEND:x"], ["DTSTART:20261222T120000Z", "DURATION:-PT1H"], ["DTSTART:20261222T120000Z", "RDATE:x"], ["DTSTART:20261222T120000Z", "RDATE:20261222T120000Z/x"]]) {
    assert.deepEqual(span(lines), [-ALWAYS, ALWAYS], lines.join());
  }
});

test("each date of a series is in its span, with the ones that moved", () => {
  let seed = 11;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let i = 0; i < 3000; i++) {
    const start = utc("2020-01-01T00:00:00Z") + random(3000) * DAY + random(86_400);
    const length = random(3 * DAY) + 1;
    const every = (random(20) + 1) * DAY;
    const times = random(30) + 1;
    const dates = Array.from({ length: times }, (_, k) => start + k * every);
    const until = dates.at(-1)! + random(every);
    const rule = `RRULE:FREQ=DAILY;INTERVAL=${every / DAY};${random(2) ? `UNTIL=${stamp(until)}` : `COUNT=${times}`}`;
    const events = [[`DTSTART:${stamp(start)}`, `DTEND:${stamp(start + length)}`, rule]];
    const starts = dates.map((date) => [date, date + length]);
    if (random(2)) {
      const moved = dates[random(times)];
      const to = moved + (random(100) - 50) * DAY;
      events.push([`RECURRENCE-ID:${stamp(moved)}`, `DTSTART:${stamp(to)}`, "DURATION:PT2H"]);
      starts.push([to, to + 7200]);
    }
    const [first, last] = span(...events);
    for (const [from, to] of starts) assert.ok(first <= from && last >= to, JSON.stringify(events));
  }
});

test("a text that is no event of a calendar is refused with its condition", () => {
  const good = calendar(["DTSTART:20261222T120000Z"]);
  const faults: Record<string, string[]> = {
    "valid-calendar-data": ["", "hello", "BEGIN:VCALENDAR", good + good, good.replace("END:VEVENT\r\n", ""), good.replace("BEGIN:VEVENT\r\n", ""), good.replace("BEGIN:VCALENDAR", "BEGIN:VCARD"), good.replace("e1", "e\0")],
    "valid-calendar-object-resource": [calendar(), good.replace("UID:e1\r\n", ""), good.replace("UID:e1", "UID:"), good.replace("UID:e1", "UID: "), good.replace("e1", "e".repeat(1025)), good.replace("VERSION:2.0", "METHOD:REQUEST"), calendar(["DTSTART:20261222T120000Z"], ["DTSTART:20261222T120000Z"]).replace("e1", "e2")],
    "supported-calendar-component": [good.replaceAll("VEVENT", "VTODO"), good.replaceAll("VEVENT", "vjournal")],
  };
  for (const [fault, texts] of Object.entries(faults)) for (const text of texts) assert.equal(described(text), fault, text);
});

test("the text of other apps is read: line feeds, small letters, a mark at the start, lines that are no property", () => {
  const good = calendar(["DTSTART:20261222T120000Z", "SUMMARY:ü"]);
  const whole = described(good);
  for (const text of [good.replaceAll("\r\n", "\n"), `\ufeff${good}`, good.toLowerCase(), good.replace("SUMMARY", "strange line\r\nSUMMARY"), good.trimEnd()]) assert.deepEqual(described(text), whole, text);
  // As the client reads it: a space is a part of it, and a backslash goes from each character.
  for (const [written, uid] of [["a\\,b\\\\c", "a,b\\c"], ["a\\:b", "a:b"], ["a\\nb", "a\nb"], [" e1 ", " e1 "]]) assert.equal((described(good.replace("e1", written)) as Described).uid, uid);
});

test("broken text never throws, and a long one takes no long time", () => {
  let seed = 5;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  const good = calendar(["DTSTART;TZID=Europe/Istanbul:20261222T120000", "RRULE:FREQ=DAILY;UNTIL=20270101", "RDATE:20270101T120000Z/PT1H"], ["RECURRENCE-ID:20261223T120000Z", "DTSTART:20261223T130000Z"]);
  const pieces = [":", ";", '"', "\r\n", "\n ", ",", "/", "BEGIN:", "END:", "9", "\ud800", "P", "="];
  for (let i = 0; i < 20_000; i++) {
    let text = good;
    for (let k = random(4); k >= 0; k--) {
      const at = random(text.length);
      text = random(2) ? text.slice(0, at) + pieces[random(pieces.length)] + text.slice(at) : text.slice(0, at) + text.slice(at + random(30));
    }
    const found = described(text);
    if (typeof found !== "string") assert.ok(found.first < found.last && Number.isSafeInteger(found.first) && Number.isSafeInteger(found.last), text);
  }
  const long = 1024 * 1024;
  for (const lines of [["RDATE:" + "20270101T120000Z,".repeat(long / 17)], [";".repeat(long)], ['A="'.repeat(long / 3)], ["X:1\r\n".repeat(long / 5)], ["DURATION:" + " ".repeat(long)], ["X:\r\n ".repeat(long / 5)], ["BEGIN:X\r\n".repeat(long / 9)], ["DTSTART:" + " ".repeat(long)], ["RRULE:" + "UNTIL=;".repeat(long / 7)]]) {
    const start = performance.now();
    described(calendar(["DTSTART:20261222T120000Z", ...lines]));
    assert.ok(performance.now() - start < 1000, lines[0].slice(0, 20));
  }
});
