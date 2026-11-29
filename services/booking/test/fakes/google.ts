// A fake Google: the OAuth token endpoint and the Calendar API calls the service makes.

import { jsonReply, serve } from "./http.ts";
import type { Request } from "./http.ts";

export interface GoogleEvent {
  id: string;
  calendarId: string;
  status?: string;
  start: { dateTime: string };
  end: { dateTime: string };
  attendees?: { email: string }[];
  conferenceData?: unknown;
  extendedProperties?: { private?: Record<string, string> };
  hangoutLink?: string;
  [k: string]: unknown;
}

export interface Call {
  method: string;
  path: string;
  query: URLSearchParams;
  body: any;
}

export interface FakeGoogle {
  url: string;
  calls: Call[];
  /** Busy blocks that are not the service's own events, by calendar id. */
  busy: Map<string, { start: string; end: string }[]>;
  events: Map<string, GoogleEvent>;
  revoked: Set<string>;
  down: boolean;
  close(): Promise<void>;
}

const overlaps = (s: string, e: string, from: string, to: string) => Date.parse(s) < Date.parse(to) && Date.parse(e) > Date.parse(from);

export async function startFakeGoogle(): Promise<FakeGoogle> {
  const fake = { calls: [] as Call[], busy: new Map(), events: new Map(), revoked: new Set<string>(), down: false } as Omit<FakeGoogle, "url" | "close">;
  let next = 1;

  function handle(req: Request) {
    const body = req.body && req.headers["content-type"]?.includes("json") ? JSON.parse(req.body) : req.body;
    fake.calls.push({ method: req.method, path: req.path, query: req.query, body });
    if (req.path === "/token") {
      const form = new URLSearchParams(req.body);
      const rt = form.get("refresh_token") ?? "";
      if (form.get("client_id") !== "test-client" || form.get("client_secret") !== "test-secret") return jsonReply(401, { error: "invalid_client" });
      if (fake.revoked.has(rt)) return jsonReply(400, { error: "invalid_grant" });
      return jsonReply(200, { access_token: `at-${rt}`, expires_in: 3600, token_type: "Bearer" });
    }
    if (fake.down) return jsonReply(503, { error: { status: "UNAVAILABLE" } });
    const token = /^Bearer at-(.+)$/.exec(String(req.headers.authorization ?? ""))?.[1];
    if (!token || fake.revoked.has(token)) return jsonReply(401, { error: { status: "UNAUTHENTICATED" } });

    if (req.method === "GET" && req.path === "/calendar/v3/users/me/calendarList") {
      return jsonReply(200, {
        items: [
          { id: "primary@example.com", summary: "Work", primary: true, accessRole: "owner" },
          { id: "team@example.com", summary: "Team", accessRole: "reader" },
        ],
      });
    }
    const own = (cal: string) => [...fake.events.values()].filter((e) => e.calendarId === cal && e.status !== "cancelled");
    if (req.method === "POST" && req.path === "/calendar/v3/freeBusy") {
      // The real API refuses long ranges; the exact limit is not documented, about 90 days.
      if (Date.parse(body.timeMax) - Date.parse(body.timeMin) > 90 * 86_400_000) {
        return jsonReply(400, { error: { code: 400, errors: [{ domain: "calendar", reason: "timeRangeTooLong" }], message: "The requested time range is too long." } });
      }
      const calendars: Record<string, { busy: { start: string; end: string }[] }> = {};
      for (const { id } of body.items as { id: string }[]) {
        const blocks = [...(fake.busy.get(id) ?? []), ...own(id).map((e) => ({ start: e.start.dateTime, end: e.end.dateTime }))];
        calendars[id] = { busy: blocks.filter((b) => overlaps(b.start, b.end, body.timeMin, body.timeMax)) };
      }
      return jsonReply(200, { calendars });
    }
    const m = /^\/calendar\/v3\/calendars\/([^/]+)\/events(?:\/([^/]+))?$/.exec(req.path);
    if (!m) return jsonReply(404, { error: { status: "NOT_FOUND" } });
    const cal = decodeURIComponent(m[1]);
    const id = m[2] && decodeURIComponent(m[2]);
    if (req.method === "GET" && !id) {
      const from = req.query.get("timeMin") ?? "";
      const to = req.query.get("timeMax") ?? "";
      const items = [
        ...(fake.busy.get(cal) ?? []).map((b, i) => ({ id: `busy${i}`, status: "confirmed", start: { dateTime: b.start }, end: { dateTime: b.end } })),
        ...own(cal),
      ].filter((e) => overlaps(e.start.dateTime, e.end.dateTime, from, to));
      return jsonReply(200, { items });
    }
    if (req.method === "POST" && !id) {
      const e: GoogleEvent = { ...body, id: `ev${next++}`, calendarId: cal, status: "confirmed" };
      if (body.conferenceData?.createRequest) e.hangoutLink = "https://meet.google.com/abc-defg-hij";
      fake.events.set(e.id, e);
      return jsonReply(200, e);
    }
    const e = id ? fake.events.get(id) : undefined;
    if (!e) return jsonReply(404, { error: { status: "NOT_FOUND" } });
    if (req.method === "PATCH") {
      Object.assign(e, body);
      return jsonReply(200, e);
    }
    if (req.method === "DELETE") {
      fake.events.delete(e.id);
      return { status: 204 };
    }
    return jsonReply(405, {});
  }

  const server = await serve(handle);
  return Object.assign(fake, server) as FakeGoogle;
}
