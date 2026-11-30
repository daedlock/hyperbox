// The service end to end: `wrangler dev --local` against a fake Google, a fake CalDAV server
// and a webhook receiver. The steps share one host and run in order.

import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { createHmac } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { DAV_PASS, DAV_USER, startFakeCaldav } from "./fakes/caldav.ts";
import type { FakeCaldav } from "./fakes/caldav.ts";
import { startFakeGoogle } from "./fakes/google.ts";
import type { FakeGoogle } from "./fakes/google.ts";
import { serve } from "./fakes/http.ts";
import type { Server } from "./fakes/http.ts";
import { addDays, dateKey, icsStamp, weekday, zonedToUtc } from "../src/time.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const TZ = "Europe/Berlin";
/** The day the tests book: five days ahead, so no notice or horizon gets in the way. */
const DAY = addDays(dateKey(Date.now(), TZ), 5);
const at = (hour: number, minute = 0) => zonedToUtc(DAY, hour * 60 + minute, TZ) as number;
const iso = (ms: number) => new Date(ms).toISOString().replace(".000Z", "Z");
const WEBHOOK_SECRET = "whsec-0123456789abcdef";

let dir: string;
let dev: ChildProcess;
let base: string;
let google: FakeGoogle;
let dav: FakeCaldav;
let receiver: Server;
const delivered: { headers: Record<string, string | string[] | undefined>; body: string }[] = [];
let apiKey = "";

interface Answer {
  status: number;
  body: any;
  text: string;
  headers: Headers;
}

async function call(method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<Answer> {
  const res = await fetch(base + path, {
    method,
    headers: { ...(body === undefined ? {} : { "content-type": "application/json" }), ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
    redirect: "manual",
  });
  const text = await res.text();
  let parsed: unknown = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    // not JSON (HTML, CSV, calendar files)
  }
  return { status: res.status, body: parsed, text, headers: res.headers };
}

const desk = (method: string, path: string, body?: unknown) => call(method, path, body, { authorization: `Bearer ${apiKey}` });

async function waitFor<T>(what: string, probe: () => Promise<T | null | undefined | false>, ms = 15_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await probe();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

async function outbox(to: string, subject: string): Promise<any[]> {
  const r = await call("GET", `/__dev/outbox?to=${encodeURIComponent(to)}`);
  return (r.body.emails as any[]).filter((m) => m.subject.startsWith(subject));
}

const mail = (to: string, subject: string) => waitFor(`"${subject}" to ${to}`, async () => (await outbox(to, subject))[0]);

async function freePort(): Promise<number> {
  const s = createServer();
  await new Promise<void>((r) => s.listen(0, "127.0.0.1", r));
  const { port } = s.address() as AddressInfo;
  await new Promise((r) => s.close(r));
  return port;
}

function d1(sql: string): any[] {
  const out = execFileSync("wrangler", ["d1", "execute", "DB", "--local", "--persist-to", dir, "--json", "--command", sql], { cwd: ROOT, env: wranglerEnv(), stdio: ["ignore", "pipe", "pipe"] });
  return JSON.parse(out.toString())[0].results;
}

const wranglerEnv = () => ({ ...process.env, WRANGLER_SEND_METRICS: "false", NO_COLOR: "1" });

before(async () => {
  google = await startFakeGoogle();
  dav = await startFakeCaldav();
  receiver = await serve((req) => {
    delivered.push({ headers: req.headers, body: req.body });
    return { status: 200 };
  });
  dir = mkdtempSync(join(tmpdir(), "hyperbox-booking-test-"));
  const port = await freePort();
  base = `http://127.0.0.1:${port}`;
  const envFile = join(dir, "test.env");
  writeFileSync(
    envFile,
    [
      "ENV=dev",
      `PUBLIC_URL=${base}`,
      "SITE_URL=https://site.example.com",
      `MASTER_KEY=${Buffer.alloc(32, 7).toString("base64")}`,
      `GOOGLE_API_BASE=${google.url}`,
      `GOOGLE_TOKEN_URL=${google.url}/token`,
      "GOOGLE_CLIENT_ID=test-client",
      "GOOGLE_CLIENT_SECRET=test-secret",
    ].join("\n"),
  );
  execFileSync("wrangler", ["d1", "migrations", "apply", "DB", "--local", "--persist-to", dir], { cwd: ROOT, env: wranglerEnv(), stdio: "pipe" });
  dev = spawn("wrangler", ["dev", "--local", "--persist-to", dir, "--port", String(port), "--ip", "127.0.0.1", "--test-scheduled", "--env-file", envFile, "--show-interactive-dev-session=false"], {
    cwd: ROOT,
    env: wranglerEnv(),
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let log = "";
  dev.stdout?.on("data", (b) => (log += b));
  dev.stderr?.on("data", (b) => (log += b));
  await waitFor("wrangler dev", async () => log.includes("Ready on"), 90_000).catch((e) => {
    throw new Error(`${e.message}\n${log}`);
  });
});

after(async () => {
  if (dev?.pid) process.kill(-dev.pid, "SIGTERM");
  await Promise.all([google?.close(), dav?.close(), receiver?.close()]);
  if (dir) rmSync(dir, { recursive: true, force: true });
});

test("sign-up gives a key; the name is then taken", async () => {
  const r = await call("POST", "/api/v1/hosts", { slug: "hossam", name: "Hossam", email: "host@example.com", timezone: TZ });
  assert.equal(r.status, 201, r.text);
  assert.match(r.body.apiKey, /^hb_/);
  assert.equal(r.body.url, `${base}/hossam`);
  apiKey = r.body.apiKey;
  const again = await call("POST", "/api/v1/hosts", { slug: "hossam", name: "Other", email: "other@example.com", timezone: TZ });
  assert.equal(again.status, 409);
  assert.equal(again.body.error, "slug_taken");
  const check = await call("GET", "/api/v1/slug-check?slug=hossam");
  assert.equal(check.body.free, false);
  assert.equal(check.body.suggestions.length, 2);
  assert.equal((await call("GET", "/api/v1/host")).status, 401);
  assert.equal((await desk("GET", "/api/v1/host")).body.slug, "hossam");
});

test("calendar access: Google and CalDAV are checked, stored and listed", async () => {
  google.revoked.add("rt-revoked");
  const refused = await desk("PUT", "/api/v1/connections/acc-google", { kind: "google", account: "host@example.com", refreshToken: "rt-revoked" });
  assert.equal(refused.status, 422, refused.text);
  assert.equal(refused.body.field, "refreshToken");

  const g = await desk("PUT", "/api/v1/connections/acc-google", { kind: "google", account: "host@example.com", refreshToken: "rt-main", readRefreshToken: "rt-read" });
  assert.equal(g.status, 200, g.text);
  assert.deepEqual(g.body.connection, { id: "acc-google", kind: "google", account: "host@example.com", status: "ok", error: null });
  const wrongPass = await desk("PUT", "/api/v1/connections/acc-dav", { kind: "caldav", account: DAV_USER, url: `${dav.url}/dav/`, username: DAV_USER, password: "wrong" });
  assert.equal(wrongPass.status, 422);
  assert.equal(wrongPass.body.field, "password");
  const d = await desk("PUT", "/api/v1/connections/acc-dav", { kind: "caldav", account: DAV_USER, url: `${dav.url}/dav/`, username: DAV_USER, password: DAV_PASS });
  assert.equal(d.status, 200, d.text);

  const gl = await desk("GET", "/api/v1/connections/acc-google/calendars");
  assert.deepEqual(gl.body.calendars.map((c: any) => [c.remoteId, c.primary, c.writable]), [["primary@example.com", true, true], ["team@example.com", false, false]]);
  const dl = await desk("GET", "/api/v1/connections/acc-dav/calendars");
  assert.deepEqual(dl.body.calendars.map((c: any) => c.name), ["Work"], "the VTODO-only calendar is left out");

  const stored = d1("SELECT secret FROM connections");
  assert.equal(stored.length, 2);
  for (const s of stored) {
    assert.match(s.secret, /^v1\./);
    assert.ok(!s.secret.includes("rt-main") && !s.secret.includes(DAV_PASS), "credentials are stored encrypted");
  }

  const pick = await desk("PUT", "/api/v1/calendars", {
    calendars: [
      { connectionId: "acc-google", remoteId: "primary@example.com", name: "Work", checkBusy: true, target: true },
      { connectionId: "acc-dav", remoteId: dl.body.calendars[0].remoteId, name: "Work (CalDAV)", checkBusy: true, target: false },
    ],
  });
  assert.equal(pick.status, 200, pick.text);
  assert.equal(pick.body.calendars.length, 2);
});

test("schedule and event types; the page lists only public ones", async () => {
  const weekly = [0, 1, 2, 3, 4, 5, 6].map(() => [[540, 1020]]);
  assert.equal((await desk("PUT", "/api/v1/schedules/work", { name: "Working hours", timezone: TZ, weekly })).status, 200);
  const intro = await desk("PUT", "/api/v1/event-types/et-intro", {
    slug: "intro",
    title: "Intro call",
    description: "A first talk.",
    config: {
      scheduleId: "work",
      durations: [30],
      minNotice: 0,
      increment: 30,
      locations: [{ kind: "meet" }],
      questions: [{ id: "topic", label: "Topic", kind: "line", required: true }],
      reminders: [{ before: 1440, to: "invitee" }],
    },
  });
  assert.equal(intro.status, 200, intro.text);
  assert.equal(intro.body.url, `${base}/hossam/intro`);
  const secret = await desk("PUT", "/api/v1/event-types/et-secret", { slug: "vip", title: "VIP", secret: true, config: { scheduleId: "work" } });
  assert.equal(secret.status, 200);
  const clash = await desk("PUT", "/api/v1/event-types/et-other", { slug: "intro", title: "Other", config: { scheduleId: "work" } });
  assert.equal(clash.status, 409);
  assert.equal(clash.body.error, "slug_taken");
  const noSchedule = await desk("PUT", "/api/v1/event-types/et-x", { slug: "x", title: "X", config: { scheduleId: "nope" } });
  assert.equal(noSchedule.body.field, "config.scheduleId");
  assert.equal((await desk("DELETE", "/api/v1/schedules/work")).status, 409, "a schedule in use stays");

  const page = await call("GET", "/api/public/hosts/hossam");
  assert.deepEqual(page.body.eventTypes.map((e: any) => e.slug), ["intro"]);
  assert.deepEqual(page.body.eventTypes[0].locations, [{ kind: "meet", label: "Google Meet" }]);
  assert.equal((await call("GET", "/api/public/hosts/hossam/vip")).status, 200, "a secret event type opens by its link");
});

test("public slots leave out busy time from Google (FreeBusy) and a recurring CalDAV event", async () => {
  google.busy.set("primary@example.com", [{ start: iso(at(10)), end: iso(at(11)) }]);
  // Weekly on the booking day's weekday at 13:00 Berlin, from three weeks before.
  const first = addDays(DAY, -21);
  const byday = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"][weekday(DAY)];
  dav.resources.set(
    "/dav/calendars/work/weekly.ics",
    [
      "BEGIN:VCALENDAR", "VERSION:2.0", "BEGIN:VEVENT", "UID:weekly-1", `DTSTAMP:${icsStamp(Date.now())}`,
      `DTSTART;TZID=${TZ}:${first.replace(/-/g, "")}T130000`, `DTEND;TZID=${TZ}:${first.replace(/-/g, "")}T140000`,
      `RRULE:FREQ=WEEKLY;BYDAY=${byday}`, "SUMMARY:Team sync", "END:VEVENT", "END:VCALENDAR",
    ].join("\r\n"),
  );
  const r = await call("GET", `/api/public/hosts/hossam/intro/slots?from=${DAY}&to=${DAY}&tz=${encodeURIComponent(TZ)}`);
  assert.equal(r.status, 200, r.text);
  assert.equal(r.headers.get("access-control-allow-origin"), "*");
  const starts: string[] = r.body.days[0].slots.map((s: any) => s.start);
  for (const h of [9, 9.5, 11, 12.5, 14, 16.5]) assert.ok(starts.includes(iso(at(Math.floor(h), (h % 1) * 60))), `free at ${h}`);
  for (const h of [10, 10.5, 13, 13.5]) assert.ok(!starts.includes(iso(at(Math.floor(h), (h % 1) * 60))), `busy at ${h}`);
  assert.equal(r.body.next, addDays(DAY, 1));
  assert.ok(google.calls.some((c) => c.path === "/calendar/v3/freeBusy"), "the read token uses FreeBusy");
  assert.ok(dav.calls.some((c) => c.method === "REPORT" && c.body.includes("calendar-query")), "CalDAV falls back to calendar-query");
  const bad = await call("GET", `/api/public/hosts/hossam/intro/slots?from=${DAY}&to=${addDays(DAY, 60)}&tz=${encodeURIComponent(TZ)}`);
  assert.equal(bad.status, 422);
});

test("pages reuse a fresh busy window; only bookings and calendar changes read again", async () => {
  const slotsUrl = `/api/public/hosts/hossam/intro/slots?from=${DAY}&to=${DAY}&tz=${encodeURIComponent(TZ)}`;
  const reads = () => google.calls.filter((c) => c.path === "/calendar/v3/freeBusy").length;
  const before = reads();
  google.busy.set("primary@example.com", [{ start: iso(at(10)), end: iso(at(11)) }, { start: iso(at(15)), end: iso(at(16)) }]);
  const page = await call("GET", slotsUrl);
  assert.equal(page.status, 200, page.text);
  assert.equal(reads(), before, "a fresh window answers the page without a calendar read");
  assert.ok(page.body.days[0].slots.some((s: any) => s.start === iso(at(15))), "new busy time shows only after the window refreshes");

  const cals = (await desk("GET", "/api/v1/calendars")).body.calendars;
  assert.equal((await desk("PUT", "/api/v1/calendars", { calendars: cals })).status, 200);
  const after = await call("GET", slotsUrl);
  assert.ok(reads() > before, "a calendar change makes the next page read");
  assert.ok(!after.body.days[0].slots.some((s: any) => s.start === iso(at(15))), "the read sees the new busy time");
  google.busy.set("primary@example.com", [{ start: iso(at(10)), end: iso(at(11)) }]);
  assert.equal((await desk("PUT", "/api/v1/calendars", { calendars: cals })).status, 200);
});

test("a month view far ahead still leaves out Google busy time (long reads go in pieces)", async () => {
  const far = addDays(DAY, 35);
  const atFar = (h: number) => zonedToUtc(far, h * 60, TZ) as number;
  google.busy.set("primary@example.com", [{ start: iso(at(10)), end: iso(at(11)) }, { start: iso(atFar(10)), end: iso(atFar(11)) }]);
  const cals = (await desk("GET", "/api/v1/calendars")).body.calendars;
  assert.equal((await desk("PUT", "/api/v1/calendars", { calendars: cals })).status, 200);
  const r = await call("GET", `/api/public/hosts/hossam/intro/slots?from=${addDays(DAY, 7)}&to=${addDays(DAY, 41)}&tz=${encodeURIComponent(TZ)}`);
  assert.equal(r.status, 200, r.text);
  const day = r.body.days.find((d: any) => d.date === far);
  assert.ok(day.slots.length > 0, "the far day has times");
  assert.ok(!day.slots.some((s: any) => s.start === iso(atFar(10))), "Google busy time far ahead is left out");
  google.busy.set("primary@example.com", [{ start: iso(at(10)), end: iso(at(11)) }]);
  assert.equal((await desk("PUT", "/api/v1/calendars", { calendars: cals })).status, 200);
});

let token = "";
let bookingId = "";

test("webhook set up before booking", async () => {
  const w = await desk("PUT", "/api/v1/webhooks/hook1", { url: receiver.url, events: ["created", "canceled"], secret: WEBHOOK_SECRET });
  assert.equal(w.status, 200, w.text);
  assert.equal((await desk("GET", "/api/v1/webhooks")).body.webhooks[0].secret, WEBHOOK_SECRET);
});

test("booking writes the Google event with Meet and the marker, then emails the confirmation", async () => {
  const request = {
    host: "hossam",
    eventType: "intro",
    start: iso(at(9)),
    timezone: "America/New_York",
    name: "Lina Haddad",
    email: "lina@example.com",
    guests: ["guest@example.com"],
    answers: { topic: "Hello" },
  };
  assert.equal((await call("POST", "/api/public/bookings", { ...request, answers: {} })).body.field, "answers.topic");
  assert.equal((await call("POST", "/api/public/bookings", { ...request, website: "spam" })).status, 422, "the honeypot refuses bots");
  const r = await call("POST", "/api/public/bookings", request);
  assert.equal(r.status, 201, r.text);
  const b = r.body.booking;
  assert.equal(b.status, "confirmed");
  assert.equal(b.place, "https://meet.google.com/abc-defg-hij");
  assert.equal(b.start, iso(at(9)));
  assert.equal(b.location.label, "Google Meet");
  assert.ok(b.canCancel && b.canReschedule);
  token = b.token;

  const list = await desk("GET", "/api/v1/bookings?view=upcoming");
  bookingId = list.body.bookings[0].id;
  assert.equal(list.body.bookings[0].answers.topic, "Hello");

  const insert = google.calls.find((c) => c.method === "POST" && c.path.endsWith("/events"));
  assert.ok(insert, "an event was inserted");
  assert.equal(insert.path, "/calendar/v3/calendars/primary%40example.com/events");
  assert.equal(insert.query.get("conferenceDataVersion"), "1");
  assert.equal(insert.query.get("sendUpdates"), "all");
  assert.equal(insert.body.conferenceData.createRequest.conferenceSolutionKey.type, "hangoutsMeet");
  assert.equal(insert.body.extendedProperties.private.hyperboxBookingId, bookingId);
  assert.deepEqual(insert.body.attendees.map((a: any) => a.email), ["lina@example.com", "guest@example.com"]);

  const taken = await call("POST", "/api/public/bookings", { ...request, email: "late@example.com" });
  assert.equal(taken.status, 409);
  assert.equal(taken.body.error, "taken");

  const confirmation = await mail("lina@example.com", "Confirmed:");
  assert.equal(confirmation.fromName, "Hossam via Hyperbox");
  assert.equal(confirmation.replyTo, "host@example.com");
  assert.match(confirmation.text, /America\/New_York/);
  assert.match(confirmation.text, /Europe\/Berlin/, "both time zones");
  assert.match(confirmation.text, new RegExp(`/booking/${token}`));
  assert.equal(confirmation.attachments[0].filename, "invite.ics");
  assert.match(confirmation.attachments[0].content, /METHOD:PUBLISH/);
  assert.match(confirmation.html, /<a href=/);
  const hostMail = await mail("host@example.com", "New booking:");
  assert.equal(hostMail.replyTo, "lina@example.com");
  assert.match(hostMail.text, /Topic: Hello/);

  const hook = await waitFor("webhook", async () => delivered[0]);
  const expected = createHmac("sha256", WEBHOOK_SECRET).update(hook.body).digest("hex");
  assert.equal(hook.headers["x-hyperbox-signature"], expected);
  assert.equal(hook.headers["x-hyperbox-event"], "created");
  assert.equal(JSON.parse(hook.body).type, "created");

  const changes = await desk("GET", "/api/v1/changes?since=0");
  assert.deepEqual(changes.body.changes.map((c: any) => [c.type, c.bookingId]), [["created", bookingId]]);
  const slots = await call("GET", `/api/public/hosts/hossam/intro/slots?from=${DAY}&to=${DAY}&tz=${encodeURIComponent(TZ)}`);
  assert.ok(!slots.body.days[0].slots.some((s: any) => s.start === iso(at(9))), "the booked time is gone");
  const ics = await call("GET", `/api/public/bookings/${token}/ics`);
  assert.match(ics.headers.get("content-type") ?? "", /text\/calendar/);
  assert.match(ics.text, /BEGIN:VEVENT/);
});

test("the manage link reschedules (same token) and cancels", async () => {
  const moved = await call("POST", `/api/public/bookings/${token}/reschedule`, { start: iso(at(11)), timezone: "America/New_York" });
  assert.equal(moved.status, 200, moved.text);
  assert.equal(moved.body.booking.start, iso(at(11)));
  assert.equal(moved.body.booking.token, token);
  const patch = google.calls.find((c) => c.method === "PATCH");
  assert.ok(patch, "the event was moved");
  assert.equal(patch.body.start.dateTime, new Date(at(11)).toISOString());
  await mail("lina@example.com", "Rescheduled:");
  const hostNote = await mail("host@example.com", "Rescheduled:");
  assert.match(hostNote.text, /Was:/);

  const busyNow = await call("POST", `/api/public/bookings/${token}/reschedule`, { start: iso(at(10)), timezone: TZ });
  assert.equal(busyNow.status, 409, "busy time in Google blocks a reschedule");

  const canceled = await call("POST", `/api/public/bookings/${token}/cancel`, { reason: "Something came up" });
  assert.equal(canceled.status, 200, canceled.text);
  assert.equal(canceled.body.booking.status, "canceled");
  assert.equal(canceled.body.booking.cancelReason, "Something came up");
  assert.ok(google.calls.some((c) => c.method === "DELETE"), "the event was removed");
  const note = await mail("host@example.com", "Canceled:");
  assert.match(note.text, /Something came up/);
  assert.equal((await call("POST", `/api/public/bookings/${token}/cancel`, {})).status, 410);
});

test("reminders run from the cron, once", async () => {
  const r = await call("POST", "/api/public/bookings", { host: "hossam", eventType: "intro", start: iso(at(14)), timezone: TZ, name: "Remy", email: "remy@example.com", answers: { topic: "Plan" } });
  assert.equal(r.status, 201, r.text);
  const due = at(14) - 1440 * 60_000 + 60_000;
  assert.equal((await outbox("remy@example.com", "Reminder:")).length, 0);
  for (let i = 0; i < 2; i++) {
    // wrangler dev --test-scheduled: this route passes `time` on as the scheduled time.
    const cron = await fetch(`${base}/cdn-cgi/handler/scheduled?cron=${encodeURIComponent("*/5 * * * *")}&time=${due}`);
    assert.equal(cron.status, 200);
  }
  const reminder = await mail("remy@example.com", "Reminder:");
  assert.match(reminder.subject, /in 1 day/);
  await new Promise((r) => setTimeout(r, 500));
  assert.equal((await outbox("remy@example.com", "Reminder:")).length, 1, "a second cron run does not send it again");
});

test("50 parallel bookings for one time: exactly one wins", async () => {
  const start = iso(at(15, 30));
  const readsBefore = google.calls.filter((c) => c.path === "/calendar/v3/freeBusy").length;
  const results = await Promise.all(
    Array.from({ length: 50 }, (_, i) =>
      call("POST", "/api/public/bookings", { host: "hossam", eventType: "intro", start, timezone: TZ, name: `Racer ${i}`, email: `racer${i}@example.com`, answers: { topic: "Race" } }, { "cf-connecting-ip": `198.51.100.${i + 1}` }),
    ),
  );
  const codes = results.map((r) => r.status);
  assert.equal(codes.filter((c) => c === 201).length, 1, codes.join(","));
  assert.equal(codes.filter((c) => c === 409).length, 49, codes.join(","));
  assert.ok(results.filter((r) => r.status === 409).every((r) => r.body.error === "taken"));
  const atThatTime = [...google.events.values()].filter((e) => e.start.dateTime === new Date(at(15, 30)).toISOString());
  assert.equal(atThatTime.length, 1, "one calendar event");
  assert.ok(google.calls.filter((c) => c.path === "/calendar/v3/freeBusy").length > readsBefore, "a booking reads the calendar live, never the page cache");
});

test("group event types share one event; seats left count down", async () => {
  await desk("PUT", "/api/v1/event-types/et-class", { slug: "class", title: "Class", config: { scheduleId: "work", minNotice: 0, seats: 3, locations: [{ kind: "address", value: "Room 4" }] } });
  const book = (n: number) => call("POST", "/api/public/bookings", { host: "hossam", eventType: "class", start: iso(at(16)), timezone: TZ, name: `Student ${n}`, email: `student${n}@example.com` });
  assert.equal((await book(1)).status, 201);
  assert.equal((await book(2)).status, 201);
  const ev = [...google.events.values()].filter((e) => e.start.dateTime === new Date(at(16)).toISOString());
  assert.equal(ev.length, 1);
  assert.deepEqual(ev[0].attendees?.map((a) => a.email), ["student1@example.com", "student2@example.com"]);
  const slots = await call("GET", `/api/public/hosts/hossam/class/slots?from=${DAY}&to=${DAY}&tz=${encodeURIComponent(TZ)}`);
  assert.deepEqual(slots.body.days[0].slots.find((s: any) => s.start === iso(at(16))), { start: iso(at(16)), seatsLeft: 1 });
  assert.equal((await book(3)).status, 201);
  assert.equal((await book(4)).status, 409, "full");
});

test("a calendar that refuses access holds the booking and tells the host", async () => {
  google.revoked.add("rt-main");
  google.revoked.add("rt-read");
  const page = await call("GET", `/api/public/hosts/hossam/intro/slots?from=${DAY}&to=${DAY}&tz=${encodeURIComponent(TZ)}`);
  assert.equal(page.status, 200, "the page keeps showing times from the last good check");
  assert.ok(!page.body.days[0].slots.some((s: any) => s.start === iso(at(10))), "cached busy time still blocks");
  const r = await call("POST", "/api/public/bookings", { host: "hossam", eventType: "intro", start: iso(at(12)), timezone: TZ, name: "Held", email: "held@example.com", answers: { topic: "x" } });
  assert.equal(r.status, 201, r.text);
  assert.equal(r.body.booking.status, "pending");
  assert.equal(r.body.booking.place, "");
  await mail("held@example.com", "Requested:");
  await mail("host@example.com", "Confirm a booking:");
  await mail("host@example.com", "Booking cannot reach your calendar");
  const conns = await desk("GET", "/api/v1/connections");
  assert.equal(conns.body.connections.find((c: any) => c.id === "acc-google").status, "error");
  const changes = await desk("GET", "/api/v1/changes?since=0");
  assert.ok(changes.body.changes.some((c: any) => c.type === "connection_error"));

  google.revoked.delete("rt-main");
  google.revoked.delete("rt-read");
  const id = (await desk("GET", "/api/v1/bookings?view=pending")).body.bookings[0].id;
  const approved = await desk("POST", `/api/v1/bookings/${id}/approve`, {});
  assert.equal(approved.status, 200, approved.text);
  assert.equal(approved.body.booking.status, "confirmed");
  assert.equal(approved.body.booking.place, "https://meet.google.com/abc-defg-hij");
  await mail("held@example.com", "Confirmed:");
});

test("host actions, the list, CSV and insights", async () => {
  const upcoming = await desk("GET", "/api/v1/bookings?view=upcoming&q=remy");
  assert.equal(upcoming.body.bookings.length, 1);
  const id = upcoming.body.bookings[0].id;
  const patched = await desk("PATCH", `/api/v1/bookings/${id}`, { hostNote: "=HYPERLINK(\"x\")", noShow: true });
  assert.equal(patched.body.hostNote, '=HYPERLINK("x")');
  const csv = await desk("GET", "/api/v1/bookings.csv?view=upcoming");
  assert.match(csv.headers.get("content-type") ?? "", /text\/csv/);
  assert.ok(csv.text.includes(`"'=HYPERLINK(""x"")"`), "formula cells are defused");
  const ask = await desk("POST", `/api/v1/bookings/${id}/ask-reschedule`, { message: "Can we move?" });
  assert.equal(ask.status, 200);
  const asked = await mail("remy@example.com", "Hossam asks to find a new time");
  assert.match(asked.text, /Can we move\?/);
  const again = await desk("POST", `/api/v1/bookings/${id}/ask-reschedule`, { message: "And again?" });
  assert.equal(again.status, 429, "one ask a day for each booking");
  const moved = await desk("POST", `/api/v1/bookings/${id}/reschedule`, { start: iso(at(18)) });
  assert.equal(moved.status, 200, "the host may move outside the hours");
  assert.equal(moved.body.booking.start, iso(at(18)));
  const canceled = await desk("POST", `/api/v1/bookings/${id}/cancel`, { message: "Sorry" });
  assert.equal(canceled.body.booking.canceledBy, "host");
  const note = await mail("remy@example.com", "Canceled:");
  assert.match(note.text, /Sorry/);
  const stats = await desk("GET", `/api/v1/insights?from=${DAY}&to=${DAY}`);
  assert.equal(stats.body.byHour.length, 24);
  assert.ok(stats.body.byEventType.some((t: any) => t.eventTypeId === "et-intro" && t.canceled >= 2));
});

test("single-use links work once; one-off meetings close after one booking", async () => {
  const s = await desk("POST", "/api/v1/event-types/et-secret/single-use", {});
  const singleToken = s.body.url.split("/s/")[1];
  assert.equal((await call("GET", `/api/public/single/${singleToken}`)).status, 200);
  const req = { host: "hossam", eventType: "vip", start: iso(at(9, 30) + 86_400_000), timezone: TZ, name: "Una", email: "una@example.com", single: singleToken };
  assert.equal((await call("POST", "/api/public/bookings", req)).status, 201);
  assert.equal((await call("GET", `/api/public/single/${singleToken}`)).status, 410);
  assert.equal((await call("POST", "/api/public/bookings", { ...req, start: iso(at(10, 30) + 86_400_000), email: "two@example.com" })).status, 410);

  const one = await desk("POST", "/api/v1/one-off", { title: "Quick chat", duration: 20, location: { kind: "phone_host", value: "+49 30 1234567" }, slots: [iso(at(9) + 2 * 86_400_000)], timezone: TZ });
  assert.equal(one.status, 201, one.text);
  const slug = one.body.eventType.slug;
  const shown = await call("GET", `/api/public/hosts/hossam/${slug}`);
  assert.equal(shown.body.eventType.locations[0].label, "Phone call · you call Hossam");
  assert.ok(!shown.text.includes("1234567"), "the host's number is not shown before booking");
  assert.equal(shown.body.eventType.horizonDays, 60);
  const booked = await call("POST", "/api/public/bookings", { host: "hossam", eventType: slug, start: iso(at(9) + 2 * 86_400_000), timezone: TZ, name: "Ola", email: "ola@example.com" });
  assert.equal(booked.status, 201, booked.text);
  assert.equal(booked.body.booking.place, "+49 30 1234567");
  assert.equal((await call("GET", `/api/public/hosts/hossam/${slug}`)).status, 410);
});

test("pages carry the first answer inline and safe headers", async () => {
  await desk("PATCH", "/api/v1/host", { welcome: "Hi </script><script>alert(1)</script>" });
  const r = await call("GET", "/hossam");
  assert.equal(r.status, 200);
  assert.match(r.text, /<title>Hossam · Book a time<\/title>/);
  assert.ok(!r.text.includes("</script><script>alert(1)"), "JSON in the page cannot close the script");
  const boot = /window\.__BOOT__=(.*?)<\/script>/.exec(r.text)?.[1] ?? "";
  assert.deepEqual(Object.keys(JSON.parse(boot)), ["route", "status", "data"]);
  assert.equal(JSON.parse(boot).route, "profile");
  assert.equal(JSON.parse(boot).data.host.welcome, "Hi </script><script>alert(1)</script>");
  assert.match(r.headers.get("content-security-policy") ?? "", /script-src 'self' 'nonce-/);
  const missing = await call("GET", "/hossam/nope");
  assert.equal(missing.status, 404);
  assert.match(missing.text, /window\.__BOOT__=\{"route":"event","status":404,"data":\{"error":"not_found"/);
  const unknownApi = await call("GET", "/api/v1");
  assert.equal(unknownApi.status, 404);
  assert.equal(unknownApi.body.error, "not_found", "unknown API paths answer JSON, not a page");
  // The product's site comes from SITE_URL: the root goes there, and the pages link to it.
  const root = await call("GET", "/");
  assert.equal(root.status, 302);
  assert.equal(root.headers.get("location"), "https://site.example.com/");
  assert.match(r.text, /window\.__SITE__="https:\/\/site\.example\.com"/);
});

test("turn off deletes the host's data and credentials", async () => {
  assert.equal((await desk("DELETE", "/api/v1/host")).status, 204);
  assert.equal((await desk("GET", "/api/v1/host")).status, 401);
  assert.equal((await call("GET", "/api/public/hosts/hossam")).status, 404);
  for (const table of ["hosts", "connections", "calendars", "schedules", "event_types", "bookings", "webhooks", "single_use"]) {
    assert.equal(d1(`SELECT count(*) AS n FROM ${table}`)[0].n, 0, table);
  }
  assert.equal(d1("SELECT count(*) AS n FROM jobs WHERE done_at IS NULL")[0].n, 0, "no reminder is left to send");
});
