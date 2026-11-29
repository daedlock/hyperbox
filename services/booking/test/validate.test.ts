import { test } from "node:test";
import assert from "node:assert/strict";
import { HttpError } from "../src/http.ts";
import * as v from "../src/validate.ts";

function fails(fn: () => unknown, field: string) {
  assert.throws(fn, (e: unknown) => e instanceof HttpError && e.status === 422 && e.field === field);
}

test("text: trimmed, capped, no control characters, line breaks only when allowed", () => {
  assert.equal(v.text("  Lina  ", "name", 10), "Lina");
  fails(() => v.text("x".repeat(11), "name", 10), "name");
  fails(() => v.text("a\u0000b", "name", 10), "name");
  fails(() => v.text("a\nb", "name", 10), "name");
  assert.equal(v.text("a\r\nb", "t", 10, { multiline: true }), "a\nb");
  fails(() => v.text(5, "name", 10), "name");
});

test("emails, zones, links and slugs", () => {
  assert.equal(v.email(" lina@example.com ", "email"), "lina@example.com");
  for (const bad of ["lina", "a@b", "a b@example.com", "<a>@example.com", `${"x".repeat(65)}@example.com`, "a@example.com\r\nBcc: x@example.com"]) fails(() => v.email(bad, "email"), "email");
  fails(() => v.zone("Mars/Base", "tz"), "tz");
  assert.equal(v.zone("America/New_York", "tz"), "America/New_York");
  fails(() => v.url("http://example.com", "u"), "u");
  fails(() => v.url("https://user:pw@example.com", "u"), "u");
  fails(() => v.url("javascript:alert(1)", "u"), "u");
  assert.equal(v.url("http://localhost:1/x", "u", true), "http://localhost:1/x");
  fails(() => v.hostSlug("api"), "slug");
  fails(() => v.hostSlug("-ab"), "slug");
  fails(() => v.hostSlug("AB c"), "slug");
  assert.equal(v.hostSlug("hossam-s"), "hossam-s");
});

test("schedules: seven days, ranges sorted and merged, overrides by real dates", () => {
  const s = v.schedule({ name: "Hours", timezone: "UTC", weekly: [[], [[600, 720], [540, 600]], [], [], [], [], []], overrides: { "2026-12-24": [] } }, "s1");
  assert.deepEqual(s.weekly[1], [[540, 720]]);
  fails(() => v.schedule({ name: "x", timezone: "UTC", weekly: [[]] }, "s"), "weekly");
  fails(() => v.schedule({ name: "x", timezone: "UTC", weekly: [[[600, 540]], [], [], [], [], [], []] }, "s"), "weekly.0.0");
  fails(() => v.schedule({ name: "x", timezone: "UTC", weekly: [[], [], [], [], [], [], []], overrides: { "2026-02-30": [] } }, "s"), "overrides");
});

test("event type configs: defaults, limits, and fields that depend on each other", () => {
  const c = v.eventConfig({ scheduleId: "s1" });
  assert.equal(c.defaultDuration, 30);
  assert.equal(c.minNotice, 240);
  fails(() => v.eventConfig({}), "config.scheduleId");
  fails(() => v.eventConfig({ scheduleId: "s1", durations: [15, 30], defaultDuration: 45 }), "config.defaultDuration");
  fails(() => v.eventConfig({ scheduleId: "s1", increment: 7 }), "config.increment");
  fails(() => v.eventConfig({ scheduleId: "s1", locations: [{ kind: "address" }] }), "config.locations.0.value");
  fails(() => v.eventConfig({ scheduleId: "s1", questions: [{ id: "a", label: "A", kind: "choice", options: [] }] }), "config.questions.0.options");
  fails(() => v.eventConfig({ scheduleId: "s1", horizon: { kind: "range", start: "2026-12-02", end: "2026-12-01" } }), "config.horizon.end");
  const fixed = v.eventConfig({ fixedSlots: ["2026-12-01T10:00:00Z"] });
  assert.deepEqual(fixed.fixedSlots, [Date.parse("2026-12-01T10:00:00Z")]);
});

test("booking requests: the honeypot, answers, places and guests", () => {
  const base = { host: "hossam", eventType: "intro", start: "2026-12-01T10:00:00Z", timezone: "UTC", name: "Lina", email: "lina@example.com" };
  assert.equal(v.bookingRequest(base).start, Date.parse("2026-12-01T10:00:00Z"));
  fails(() => v.bookingRequest({ ...base, website: "x" }), "website");
  fails(() => v.bookingRequest({ ...base, start: "tomorrow" }), "start");
  const questions = [
    { id: "q1", label: "Topic", kind: "line" as const, required: true },
    { id: "q2", label: "Pick", kind: "choices" as const, required: false, options: ["a", "b"] },
  ];
  assert.deepEqual(v.answers(questions, { q1: "Hi", q2: ["a", "a"], extra: "dropped" }), { q1: "Hi", q2: ["a"] });
  fails(() => v.answers(questions, {}), "answers.q1");
  fails(() => v.answers(questions, { q1: "Hi", q2: ["c"] }), "answers.q2");
  const places = [{ kind: "meet" as const }, { kind: "phone_invitee" as const }];
  fails(() => v.chosenLocation(places, null), "location");
  assert.deepEqual(v.chosenLocation(places, { kind: "phone_invitee", value: "+1 555 0100" }), { kind: "phone_invitee", value: "+1 555 0100" });
  fails(() => v.chosenLocation(places, { kind: "phone_invitee", value: "call me" }), "location.value");
  assert.deepEqual(v.chosenLocation([{ kind: "meet" }], null), { kind: "meet" });
  assert.deepEqual(v.guests(["A@example.com", "a@example.com", "lina@example.com"], true, 10, "Lina@example.com"), ["a@example.com"]);
  fails(() => v.guests(["a@example.com"], false, 10, "lina@example.com"), "guests");
});

test("calendar choices need exactly one target", () => {
  const c = { connectionId: "g", remoteId: "r", name: "Work", checkBusy: true, target: false };
  fails(() => v.calendars({ calendars: [c] }), "calendars");
  fails(() => v.calendars({ calendars: [{ ...c, target: true }, { ...c, target: true }] }), "calendars");
  assert.equal(v.calendars({ calendars: [{ ...c, target: true }] }).length, 1);
});
