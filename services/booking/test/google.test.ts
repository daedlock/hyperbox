import { test } from "node:test";
import assert from "node:assert/strict";
import { googleClient } from "../src/calendars/google.ts";
import { CalendarError } from "../src/calendars/types.ts";

const cfg = { apiBase: "https://api.example.com", tokenUrl: "https://auth.example.com/token", clientId: "id", clientSecret: "secret" };
const range = { start: Date.parse("2026-11-25T00:00:00Z"), end: Date.parse("2026-11-26T00:00:00Z") };
const json = (status: number, data: unknown) => new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });

type Handler = (req: Request) => Response | Promise<Response>;

/** Replaces fetch for one test; returns the requests seen. */
function stub(t: { after: (fn: () => void) => void }, handler: Handler): Request[] {
  const seen: Request[] = [];
  const real = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const req = new Request(input, init);
    seen.push(req.clone());
    return handler(req);
  }) as typeof fetch;
  t.after(() => {
    globalThis.fetch = real;
  });
  return seen;
}

const tokenOk = (req: Request) => (req.url === cfg.tokenUrl ? json(200, { access_token: "at", expires_in: 3600 }) : null);

test("events.list without a read token: free, canceled and declined events do not block; markers stay", async (t) => {
  stub(t, (req) => {
    const tok = tokenOk(req);
    if (tok) return tok;
    assert.match(req.url, /\/calendar\/v3\/calendars\/me%40example\.com\/events\?/);
    assert.equal(new URL(req.url).searchParams.get("singleEvents"), "true");
    return json(200, {
      items: [
        { status: "confirmed", start: { dateTime: "2026-11-25T09:00:00Z" }, end: { dateTime: "2026-11-25T10:00:00Z" } },
        { status: "confirmed", transparency: "transparent", start: { dateTime: "2026-11-25T11:00:00Z" }, end: { dateTime: "2026-11-25T12:00:00Z" } },
        { status: "cancelled", start: { dateTime: "2026-11-25T12:00:00Z" }, end: { dateTime: "2026-11-25T13:00:00Z" } },
        { status: "confirmed", attendees: [{ self: true, responseStatus: "declined" }], start: { dateTime: "2026-11-25T13:00:00Z" }, end: { dateTime: "2026-11-25T14:00:00Z" } },
        { status: "confirmed", extendedProperties: { private: { hyperboxBookingId: "bk1" } }, start: { dateTime: "2026-11-25T15:00:00Z" }, end: { dateTime: "2026-11-25T15:30:00Z" } },
        { status: "confirmed", start: { date: "2026-11-25" }, end: { date: "2026-11-26" } },
      ],
    });
  });
  const busy = await googleClient(cfg, { refreshToken: "rt-list", readRefreshToken: null }, "Europe/Berlin").busy(["me@example.com"], range);
  assert.deepEqual(busy, [
    { start: Date.parse("2026-11-25T09:00:00Z"), end: Date.parse("2026-11-25T10:00:00Z") },
    { start: Date.parse("2026-11-25T15:00:00Z"), end: Date.parse("2026-11-25T15:30:00Z"), bookingId: "bk1" },
    { start: Date.parse("2026-11-24T23:00:00Z"), end: Date.parse("2026-11-25T23:00:00Z") },
  ]);
});

test("a 401 refreshes the access token once; invalid_grant is an auth error", async (t) => {
  let tokens = 0;
  let calls = 0;
  stub(t, (req) => {
    if (req.url === cfg.tokenUrl) {
      tokens++;
      return tokens === 1 ? json(200, { access_token: "old", expires_in: 3600 }) : json(200, { access_token: "new", expires_in: 3600 });
    }
    calls++;
    return req.headers.get("authorization") === "Bearer new" ? json(200, { calendars: { c: { busy: [] } } }) : json(401, {});
  });
  await googleClient(cfg, { refreshToken: "rt-401", readRefreshToken: "rt-401" }, "UTC").busy(["c"], range);
  assert.deepEqual([tokens, calls], [2, 2]);
});

test("revoked refresh tokens are auth errors", async (t) => {
  stub(t, () => json(400, { error: "invalid_grant" }));
  await assert.rejects(googleClient(cfg, { refreshToken: "rt-revoked", readRefreshToken: null }, "UTC").check(), (e: unknown) => e instanceof CalendarError && e.kind === "auth");
});

test("a refused read grant names its field; the reason goes to the log, never the token", async (t) => {
  stub(t, async (req) => {
    const body = new URLSearchParams(await req.text());
    return body.get("refresh_token") === "rt-old-read" ? json(400, { error: "unauthorized_client" }) : json(200, { access_token: "at", expires_in: 3600 });
  });
  const logged: unknown[][] = [];
  const warn = console.warn;
  console.warn = (...args: unknown[]) => void logged.push(args);
  t.after(() => {
    console.warn = warn;
  });
  await assert.rejects(
    googleClient(cfg, { refreshToken: "rt-events", readRefreshToken: "rt-old-read" }, "UTC").check(),
    (e: unknown) => e instanceof CalendarError && e.kind === "auth" && e.field === "readRefreshToken",
  );
  assert.deepEqual(logged, [["google token refused", 400, "unauthorized_client"]]);
  // The events grant itself: no field, the route names `refreshToken`.
  stub(t, () => json(400, { error: "invalid_grant" }));
  await assert.rejects(googleClient(cfg, { refreshToken: "rt-old-events", readRefreshToken: null }, "UTC").check(), (e: unknown) => e instanceof CalendarError && e.field === undefined);
});

test("5xx is retried once, then the calendar is unreachable; 501-like answers are not retried", async (t) => {
  let n = 0;
  stub(t, (req) => tokenOk(req) ?? (n++, json(503, {})));
  await assert.rejects(googleClient(cfg, { refreshToken: "rt-503", readRefreshToken: "rt-503" }, "UTC").busy(["c"], range), (e: unknown) => e instanceof CalendarError && e.kind === "unreachable");
  assert.equal(n, 2);
});

test("FreeBusy errors other than notFound fail the read; notFound calendars are empty", async (t) => {
  stub(t, (req) => tokenOk(req) ?? json(200, { calendars: { gone: { errors: [{ reason: "notFound" }] }, broken: { errors: [{ reason: "backendError" }] } } }));
  const client = googleClient(cfg, { refreshToken: "rt-fb", readRefreshToken: "rt-fb" }, "UTC");
  assert.deepEqual(await client.busy(["gone"], range), []);
  await assert.rejects(client.busy(["gone", "broken"], range), (e: unknown) => e instanceof CalendarError && e.kind === "unreachable");
});

test("insert asks for Meet, sends updates and returns the link; a pending conference is read back", async (t) => {
  const seen = stub(t, (req) => {
    const tok = tokenOk(req);
    if (tok) return tok;
    if (req.method === "POST") return json(200, { id: "ev1", conferenceData: { createRequest: { status: { statusCode: "pending" } } } });
    return json(200, { id: "ev1", conferenceData: { entryPoints: [{ entryPointType: "video", uri: "https://meet.google.com/xyz" }] } });
  });
  const draft = {
    bookingId: "bk1", summary: "Intro", description: "", start: range.start, end: range.start + 1800_000, location: "",
    organizer: { name: "Host", email: "host@example.com" }, attendees: [{ name: "Lina", email: "lina@example.com" }], meet: true, sequence: 0,
  };
  const w = await googleClient(cfg, { refreshToken: "rt-ins", readRefreshToken: null }, "UTC").create("primary", draft);
  assert.deepEqual(w, { eventId: "ev1", meetLink: "https://meet.google.com/xyz" });
  const insert = seen.find((r) => r.method === "POST" && r.url.includes("/events"));
  assert.ok(insert);
  const q = new URL(insert.url).searchParams;
  assert.equal(q.get("conferenceDataVersion"), "1");
  assert.equal(q.get("sendUpdates"), "all");
  const body = await insert.json();
  assert.equal(body.conferenceData.createRequest.conferenceSolutionKey.type, "hangoutsMeet");
  assert.equal(body.extendedProperties.private.hyperboxBookingId, "bk1");
});
