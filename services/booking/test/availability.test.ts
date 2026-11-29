import { test } from "node:test";
import assert from "node:assert/strict";
import { days, isFree, merge, slotAt, slots, wallInstant, wallInstantShifted } from "../src/availability.ts";
import type { Busy, Held, Interval, SlotQuery } from "../src/availability.ts";
import { DEFAULT_CONFIG, WORKING_HOURS } from "../src/model.ts";
import type { EventTypeConfig, Range, Schedule } from "../src/model.ts";
import { MINUTE, zonedToUtc } from "../src/time.ts";

const iso = (ms: number) => new Date(ms).toISOString().replace(".000", "");
const at = (s: string) => Date.parse(s);

function schedule(tz: string, weekly: Range[][] = WORKING_HOURS, overrides: Record<string, Range[]> = {}): Schedule {
  return { id: "s1", name: "Hours", timezone: tz, weekly, overrides };
}

const everyDay = (r: Range[]): Range[][] => [r, r, r, r, r, r, r];

function query(over: Partial<SlotQuery> & { config?: Partial<EventTypeConfig> } = {}): SlotQuery {
  const config: EventTypeConfig = { ...DEFAULT_CONFIG, scheduleId: "s1", minNotice: 0, horizon: { kind: "none" }, ...over.config };
  const sched = over.schedule === undefined ? schedule("Europe/Berlin") : over.schedule;
  return {
    eventTypeId: "et1",
    schedule: sched,
    zone: sched?.timezone ?? "UTC",
    duration: config.defaultDuration,
    now: at("2026-01-01T00:00:00Z"),
    busy: [],
    bookings: [],
    exclude: null,
    ...over,
    config,
  };
}

function startsOn(q: SlotQuery, date: string, tz = q.zone): string[] {
  return days(q, date, date, tz)[0].slots.map((s) => iso(s.start));
}

test("weekly hours give slots on the wall clock of the schedule's zone", () => {
  const q = query();
  // Monday 2026-11-23, Berlin winter (UTC+1): 09:00–17:00 local = 08:00–16:00Z, 30 min.
  const list = startsOn(q, "2026-11-23");
  assert.equal(list.length, 16);
  assert.equal(list[0], "2026-11-23T08:00:00Z");
  assert.equal(list.at(-1), "2026-11-23T15:30:00Z");
  assert.deepEqual(startsOn(q, "2026-11-22"), [], "Sunday is off");
});

test("several ranges a day and a duration that must fit inside its range", () => {
  const q = query({ schedule: schedule("UTC", everyDay([[540, 660], [780, 840]])), config: { durations: [45], defaultDuration: 45, increment: 15 } });
  assert.deepEqual(startsOn(q, "2026-11-23"), [
    "2026-11-23T09:00:00Z", "2026-11-23T09:15:00Z", "2026-11-23T09:30:00Z", "2026-11-23T09:45:00Z", "2026-11-23T10:00:00Z", "2026-11-23T10:15:00Z",
    "2026-11-23T13:00:00Z", "2026-11-23T13:15:00Z",
  ]);
});

test("start times align to the increment on the wall clock", () => {
  const q = query({ schedule: schedule("UTC", everyDay([[550, 660]])), config: { increment: 30 } });
  assert.deepEqual(startsOn(q, "2026-11-23"), ["2026-11-23T09:30:00Z", "2026-11-23T10:00:00Z", "2026-11-23T10:30:00Z"]);
});

test("Europe/Berlin spring forward: the skipped hour has no slots and ranges end on real instants", () => {
  // 2026-03-29: 02:00 CET jumps to 03:00 CEST.
  const q = query({ schedule: schedule("Europe/Berlin", everyDay([[0, 360]])), config: { durations: [60], defaultDuration: 60, increment: 60 } });
  assert.deepEqual(startsOn(q, "2026-03-29"), [
    "2026-03-28T23:00:00Z", // 00:00 CET
    "2026-03-29T00:00:00Z", // 01:00 CET
    "2026-03-29T01:00:00Z", // 03:00 CEST
    "2026-03-29T02:00:00Z",
    "2026-03-29T03:00:00Z", // 05:00 CEST, ends 06:00 CEST
  ]);
  const long = query({ schedule: schedule("Europe/Berlin", everyDay([[60, 240]])), config: { durations: [90], defaultDuration: 90, increment: 30 } });
  // 01:00–04:00 local is only two real hours; 90 min fits at 01:00 and 01:30 only.
  assert.deepEqual(startsOn(long, "2026-03-29"), ["2026-03-29T00:00:00Z", "2026-03-29T00:30:00Z"]);
});

test("Europe/Berlin fall back: the repeated hour is offered once, at its first instant", () => {
  // 2026-10-25: 03:00 CEST goes back to 02:00 CET.
  const q = query({ schedule: schedule("Europe/Berlin", everyDay([[60, 240]])), config: { durations: [60], defaultDuration: 60, increment: 60 } });
  assert.deepEqual(startsOn(q, "2026-10-25"), [
    "2026-10-24T23:00:00Z", // 01:00 CEST
    "2026-10-25T00:00:00Z", // 02:00 CEST (first)
    "2026-10-25T02:00:00Z", // 03:00 CET, ends 04:00 CET
  ]);
});

test("America/New_York: 09:00 stays 09:00 local across both DST changes", () => {
  const q = query({ schedule: schedule("America/New_York", everyDay([[540, 600]])), config: { durations: [60], defaultDuration: 60, increment: 60 } });
  assert.deepEqual(startsOn(q, "2026-03-07"), ["2026-03-07T14:00:00Z"]); // EST
  assert.deepEqual(startsOn(q, "2026-03-08"), ["2026-03-08T13:00:00Z"]); // EDT from 02:00
  assert.deepEqual(startsOn(q, "2026-10-31"), ["2026-10-31T13:00:00Z"]);
  assert.deepEqual(startsOn(q, "2026-11-01"), ["2026-11-01T14:00:00Z"]); // EST again
  const night = query({ schedule: schedule("America/New_York", everyDay([[90, 210]])), config: { durations: [30], defaultDuration: 30, increment: 30 } });
  // 2026-03-08 01:30–03:30 local: 02:00 and 02:30 do not exist.
  assert.deepEqual(startsOn(night, "2026-03-08"), ["2026-03-08T06:30:00Z", "2026-03-08T07:00:00Z"]);
});

test("date overrides replace the weekly hours; an empty override is a day off", () => {
  const q = query({ schedule: schedule("UTC", WORKING_HOURS, { "2026-11-23": [], "2026-11-24": [[600, 660]], "2026-11-22": [[480, 540]] }) });
  assert.deepEqual(startsOn(q, "2026-11-23"), []);
  assert.deepEqual(startsOn(q, "2026-11-24"), ["2026-11-24T10:00:00Z", "2026-11-24T10:30:00Z"]);
  assert.deepEqual(startsOn(q, "2026-11-22"), ["2026-11-22T08:00:00Z", "2026-11-22T08:30:00Z"], "an override opens a Sunday");
});

test("busy blocks block with buffers before and after", () => {
  const busy: Interval[] = [{ start: at("2026-11-23T10:00:00Z"), end: at("2026-11-23T11:00:00Z") }];
  const q = query({ schedule: schedule("UTC", everyDay([[540, 720]])), busy, config: { increment: 15, bufferBefore: 15, bufferAfter: 15 } });
  assert.deepEqual(startsOn(q, "2026-11-23"), ["2026-11-23T09:00:00Z", "2026-11-23T09:15:00Z", "2026-11-23T11:15:00Z", "2026-11-23T11:30:00Z"]);
  const plain = query({ schedule: schedule("UTC", everyDay([[540, 720]])), busy, config: { increment: 30 } });
  assert.deepEqual(startsOn(plain, "2026-11-23"), ["2026-11-23T09:00:00Z", "2026-11-23T09:30:00Z", "2026-11-23T11:00:00Z", "2026-11-23T11:30:00Z"]);
});

test("the host's own bookings block like busy time, across event types", () => {
  const bookings: Held[] = [{ id: "b1", eventTypeId: "other", start: at("2026-11-23T09:00:00Z"), end: at("2026-11-23T09:30:00Z") }];
  const q = query({ schedule: schedule("UTC", everyDay([[540, 600]])), bookings });
  assert.deepEqual(startsOn(q, "2026-11-23"), ["2026-11-23T09:30:00Z"]);
});

test("minimum notice", () => {
  const q = query({ schedule: schedule("UTC", everyDay([[540, 720]])), now: at("2026-11-23T09:40:00Z"), config: { minNotice: 60 } });
  assert.equal(startsOn(q, "2026-11-23")[0], "2026-11-23T11:00:00Z");
  const past = query({ schedule: schedule("UTC", everyDay([[540, 720]])), now: at("2026-11-23T09:40:00Z") });
  assert.equal(startsOn(past, "2026-11-23")[0], "2026-11-23T10:00:00Z", "no slot in the past even without notice");
});

test("horizon: rolling days, a date range, and none", () => {
  const now = at("2026-11-23T06:00:00Z");
  const rolling = query({ schedule: schedule("UTC", everyDay([[540, 600]])), now, config: { horizon: { kind: "rolling", days: 2 } } });
  const list = days(rolling, "2026-11-23", "2026-11-26", "UTC").map((d) => d.slots.length);
  assert.deepEqual(list, [2, 2, 0, 0]);
  const range = query({ schedule: schedule("UTC", everyDay([[540, 600]])), now, config: { horizon: { kind: "range", start: "2026-11-24", end: "2026-11-25" } } });
  assert.deepEqual(days(range, "2026-11-23", "2026-11-26", "UTC").map((d) => d.slots.length), [0, 2, 2, 0]);
  const none = query({ schedule: schedule("UTC", everyDay([[540, 600]])), now });
  assert.equal(slots(none, at("2027-11-01T00:00:00Z"), at("2027-11-02T00:00:00Z")).length, 2);
});

test("max per day and per week count bookings of this event type in the schedule's zone", () => {
  // 23:30Z on Nov 23 is already Nov 24 in Berlin.
  const b = (id: string, s: string, eventTypeId = "et1"): Held => ({ id, eventTypeId, start: at(s), end: at(s) + 30 * MINUTE });
  const bookings = [b("b1", "2026-11-23T23:30:00Z"), b("b2", "2026-11-24T14:00:00Z"), b("x", "2026-11-25T14:00:00Z", "other")];
  const q = query({ schedule: schedule("Europe/Berlin", everyDay([[540, 600]])), bookings, config: { maxPerDay: 2 } });
  assert.deepEqual(days(q, "2026-11-24", "2026-11-25", "Europe/Berlin").map((d) => d.slots.length), [0, 2]);
  const week = query({ schedule: schedule("Europe/Berlin", everyDay([[540, 600]])), bookings, config: { maxPerWeek: 2 } });
  // Week of Mon 2026-11-23 holds two; the next week (from Mon 11-30) is open.
  assert.deepEqual(days(week, "2026-11-28", "2026-11-30", "Europe/Berlin").map((d) => d.slots.length), [0, 0, 2]);
});

test("group event types: seats left, full times, and the group's own calendar event", () => {
  const s10 = at("2026-11-23T10:00:00Z");
  const seat = (id: string): Held => ({ id, eventTypeId: "et1", start: s10, end: s10 + 30 * MINUTE });
  const own: Interval = { start: s10, end: s10 + 30 * MINUTE };
  const base = { schedule: schedule("UTC", everyDay([[600, 660]])), busy: [own], config: { seats: 3 } };
  const two = query({ ...base, bookings: [seat("a"), seat("b")] });
  assert.deepEqual(slots(two, s10, s10 + 1), [{ start: s10, seatsLeft: 1 }]);
  const full = query({ ...base, bookings: [seat("a"), seat("b"), seat("c")] });
  assert.equal(slotAt(full, s10), null);
  const clash = query({ ...base, busy: [own, { start: s10 + 15 * MINUTE, end: s10 + 45 * MINUTE }], bookings: [seat("a")] });
  assert.equal(slotAt(clash, s10), null, "a real event inside the group time still blocks");
  // An existing group time stays open under a day limit; new times do not.
  const limited = query({ ...base, bookings: [seat("a")], config: { seats: 3, maxPerDay: 1 } });
  assert.deepEqual(startsOn(limited, "2026-11-23", "UTC"), ["2026-11-23T10:00:00Z"]);
});

test("one-off meetings offer only their fixed times, still checked against busy time", () => {
  const t1 = at("2026-11-24T10:00:00Z");
  const t2 = at("2026-11-25T15:00:00Z");
  const q = query({ schedule: null, zone: "UTC", busy: [{ start: t2, end: t2 + 30 * MINUTE }], config: { fixedSlots: [t2, t1], horizon: { kind: "rolling", days: 1 } } });
  assert.deepEqual(slots(q, at("2026-11-20T00:00:00Z"), at("2026-11-30T00:00:00Z")), [{ start: t1, seatsLeft: 1 }]);
});

test("calendar events of the service's own bookings: by marker, by exact time, never by a merged block", () => {
  const s10 = at("2026-11-23T10:00:00Z");
  const mine: Held = { id: "me", eventTypeId: "et1", start: s10, end: s10 + 30 * MINUTE };
  const base = { schedule: schedule("UTC", everyDay([[600, 720]])), bookings: [mine], exclude: "me" };
  const marked: Busy = { start: s10 - 30 * MINUTE, end: s10 + 60 * MINUTE, bookingId: "me" };
  assert.ok(slotAt(query({ ...base, busy: [marked] }), s10), "a marked block of the moving booking is ignored");
  const merged: Busy = { start: s10, end: s10 + 60 * MINUTE };
  assert.equal(slotAt(query({ ...base, busy: [merged] }), s10), null, "a FreeBusy block that merged it with another event still blocks");
  const foreign: Busy = { start: s10, end: s10 + 30 * MINUTE, bookingId: "someone-else" };
  assert.equal(slotAt(query({ ...base, busy: [foreign] }), s10), null, "a marker of an unknown booking blocks");
});

test("a rescheduled booking does not block its own move and does not count", () => {
  const s10 = at("2026-11-23T10:00:00Z");
  const mine: Held = { id: "me", eventTypeId: "et1", start: s10, end: s10 + 30 * MINUTE };
  const q = query({ schedule: schedule("UTC", everyDay([[600, 660]])), bookings: [mine], busy: [mine], exclude: "me", config: { maxPerDay: 1 } });
  assert.deepEqual(startsOn(q, "2026-11-23", "UTC"), ["2026-11-23T10:00:00Z", "2026-11-23T10:30:00Z"]);
  assert.equal(slotAt({ ...q, exclude: null }, s10 + 30 * MINUTE), null);
});

test("days group by the invitee's zone and list empty days", () => {
  const q = query({ schedule: schedule("Europe/Berlin", everyDay([[1320, 1440]])), config: { increment: 60 } });
  // 22:00 and 23:00 Berlin are 06:00 and 07:00 the next day in Tokyo.
  const list = days(q, "2026-11-24", "2026-11-25", "Asia/Tokyo");
  assert.deepEqual(list.map((d) => [d.date, d.slots.map((s) => iso(s.start))]), [
    ["2026-11-24", ["2026-11-23T21:00:00Z", "2026-11-23T22:00:00Z"]],
    ["2026-11-25", ["2026-11-24T21:00:00Z", "2026-11-24T22:00:00Z"]],
  ]);
});

test("slotAt only accepts a real candidate start", () => {
  const q = query({ schedule: schedule("UTC", everyDay([[540, 600]])) });
  assert.ok(slotAt(q, at("2026-11-23T09:30:00Z")));
  assert.equal(slotAt(q, at("2026-11-23T09:10:00Z")), null);
  assert.equal(slotAt(q, at("2026-11-23T10:00:00Z")), null);
});

test("isFree checks busy time only (host reschedules)", () => {
  const busy = [{ start: at("2026-11-23T10:00:00Z"), end: at("2026-11-23T11:00:00Z") }];
  const q = query({ busy, config: { minNotice: 100000 } });
  assert.equal(isFree(q, at("2026-11-23T21:00:00Z"), at("2026-11-23T21:30:00Z")), true);
  assert.equal(isFree(q, at("2026-11-23T10:30:00Z"), at("2026-11-23T11:30:00Z")), false);
});

test("interval helpers", () => {
  assert.deepEqual(merge([{ start: 5, end: 7 }, { start: 1, end: 3 }, { start: 2, end: 4 }, { start: 4, end: 4 }]), [{ start: 1, end: 4 }, { start: 5, end: 7 }]);
});

test("wall instants inside a DST gap", () => {
  assert.equal(iso(wallInstant("2026-03-29", 150, "Europe/Berlin")), "2026-03-29T01:00:00Z");
  assert.equal(iso(wallInstantShifted("2026-03-29", 150, "Europe/Berlin")), "2026-03-29T01:30:00Z");
  assert.equal(zonedToUtc("2026-03-29", 150, "Europe/Berlin"), null);
});

test("a zone that skipped a whole day still has instants around it", () => {
  // Samoa moved across the date line: 2011-12-30 does not exist in Pacific/Apia.
  assert.equal(iso(wallInstant("2011-12-30", 0, "Pacific/Apia")), "2011-12-30T10:00:00Z");
  const q = query({ schedule: schedule("UTC", everyDay([[540, 600]])) });
  assert.equal(days(q, "2011-12-29", "2011-12-31", "Pacific/Apia").length, 3);
});
