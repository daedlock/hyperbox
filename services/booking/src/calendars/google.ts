// Google Calendar over its REST API with the refresh tokens the desktop app copied.

import type { Busy, Interval } from "../availability.ts";
import { wallInstant } from "../availability.ts";
import { isDate, isValidZone } from "../time.ts";
import { CalendarError, transient } from "./types.ts";
import type { CalendarClient, CalendarInfo, EventDraft, Written } from "./types.ts";

export interface GoogleConfig {
  apiBase: string;
  tokenUrl: string;
  clientId: string;
  clientSecret: string;
}

export interface GoogleSecret {
  refreshToken: string;
  /** A token with the read (FreeBusy) scope, when the app has one. */
  readRefreshToken: string | null;
}

const TIMEOUT = 10_000;
const MAX_CACHED = 1000;

// Access tokens live about an hour; an isolate reuses them across requests.
const tokens = new Map<string, { token: string; expires: number }>();

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** One request, retried once on a network error, 429 or 5xx. */
async function send(make: () => Request): Promise<Response> {
  for (let attempt = 0; ; attempt++) {
    let res: Response;
    try {
      res = await fetch(make(), { signal: AbortSignal.timeout(TIMEOUT) });
    } catch {
      if (attempt === 0) {
        await sleep(300);
        continue;
      }
      throw new CalendarError("unreachable", "Google Calendar cannot be reached.");
    }
    if (transient(res.status) && attempt === 0) {
      await res.body?.cancel();
      await sleep(300);
      continue;
    }
    return res;
  }
}

async function errorReason(res: Response): Promise<string> {
  try {
    const body = (await res.json()) as { error?: string | { errors?: { reason?: string }[]; status?: string } };
    if (typeof body.error === "string") return body.error;
    return body.error?.errors?.[0]?.reason ?? body.error?.status ?? "";
  } catch {
    return "";
  }
}

async function accessToken(cfg: GoogleConfig, refreshToken: string, fresh: boolean): Promise<string> {
  const cached = tokens.get(refreshToken);
  if (!fresh && cached && cached.expires > Date.now() + 60_000) return cached.token;
  const res = await send(
    () =>
      new Request(cfg.tokenUrl, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: refreshToken, client_id: cfg.clientId, client_secret: cfg.clientSecret }),
      }),
  );
  if (res.status === 400 || res.status === 401) {
    const reason = await errorReason(res);
    // The reason code only: a refused grant must show in the logs, never a token or an id.
    console.warn("google token refused", res.status, reason);
    if (res.status === 401 || ["invalid_grant", "invalid_client", "unauthorized_client"].includes(reason)) {
      tokens.delete(refreshToken);
      throw new CalendarError("auth", "Google refused the calendar access.");
    }
    throw new CalendarError("rejected", "Google refused the token request.");
  }
  if (!res.ok) throw new CalendarError("unreachable", "Google sign-in cannot be reached.");
  const data = (await res.json()) as { access_token?: unknown; expires_in?: unknown };
  if (typeof data.access_token !== "string") throw new CalendarError("unreachable", "Google sent no access token.");
  const ttl = typeof data.expires_in === "number" ? data.expires_in : 3600;
  if (tokens.size >= MAX_CACHED) tokens.delete(tokens.keys().next().value as string);
  tokens.set(refreshToken, { token: data.access_token, expires: Date.now() + ttl * 1000 });
  return data.access_token;
}

interface GoogleTime {
  dateTime?: string;
  date?: string;
  timeZone?: string;
}

interface GoogleEvent {
  id?: string;
  status?: string;
  transparency?: string;
  start?: GoogleTime;
  end?: GoogleTime;
  attendees?: { self?: boolean; responseStatus?: string }[];
  extendedProperties?: { private?: Record<string, string> };
  hangoutLink?: string;
  conferenceData?: { entryPoints?: { entryPointType?: string; uri?: string }[]; createRequest?: { status?: { statusCode?: string } } };
}

function instantOf(t: GoogleTime | undefined, zone: string): number | null {
  if (t?.dateTime) {
    const ms = Date.parse(t.dateTime);
    return Number.isFinite(ms) ? ms : null;
  }
  if (t?.date && isDate(t.date)) return wallInstant(t.date, 0, t.timeZone && isValidZone(t.timeZone) ? t.timeZone : zone);
  return null;
}

function meetLinkOf(e: GoogleEvent): string | null {
  if (e.hangoutLink?.startsWith("https://")) return e.hangoutLink;
  const video = e.conferenceData?.entryPoints?.find((p) => p.entryPointType === "video")?.uri;
  return video?.startsWith("https://") ? video : null;
}

function eventBody(d: EventDraft, withConference: boolean): Record<string, unknown> {
  const body: Record<string, unknown> = {
    summary: d.summary,
    description: d.description,
    location: d.location,
    start: { dateTime: new Date(d.start).toISOString() },
    end: { dateTime: new Date(d.end).toISOString() },
    attendees: d.attendees.map((a) => ({ email: a.email, displayName: a.name })),
    extendedProperties: { private: { hyperboxBookingId: d.bookingId } },
    guestsCanModify: false,
    reminders: { useDefault: true },
  };
  if (withConference && d.meet) {
    body.conferenceData = { createRequest: { requestId: crypto.randomUUID(), conferenceSolutionKey: { type: "hangoutsMeet" } } };
  }
  return body;
}

/** Google's FreeBusy answers "timeRangeTooLong" above about 90 days; stay well below it. */
const FREEBUSY_MAX = 60 * 24 * 60 * 60_000;

export function googleClient(cfg: GoogleConfig, secret: GoogleSecret, zone: string): CalendarClient {
  const base = cfg.apiBase.replace(/\/$/, "");
  const cal = (id: string) => `${base}/calendar/v3/calendars/${encodeURIComponent(id)}`;

  async function api(refreshToken: string, method: string, url: string, body?: unknown): Promise<Response> {
    const make = (token: string) => () =>
      new Request(url, {
        method,
        headers: { authorization: `Bearer ${token}`, ...(body === undefined ? {} : { "content-type": "application/json" }) },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    let res = await send(make(await accessToken(cfg, refreshToken, false)));
    if (res.status === 401) {
      await res.body?.cancel();
      res = await send(make(await accessToken(cfg, refreshToken, true)));
    }
    if (res.status === 401) throw new CalendarError("auth", "Google refused the calendar access.");
    if (transient(res.status)) throw new CalendarError("unreachable", "Google Calendar is not answering.");
    if (res.status === 403) {
      const reason = await errorReason(res);
      if (/rateLimitExceeded|quotaExceeded/i.test(reason)) throw new CalendarError("unreachable", "Google Calendar limits requests now.");
      console.warn("google 403", method, new URL(url).pathname.replace(/calendars\/[^/]+/, "calendars/…"), reason);
      throw new CalendarError("rejected", "Google Calendar refused the request.");
    }
    return res;
  }

  async function ok(res: Response): Promise<Response> {
    if (res.ok) return res;
    await res.body?.cancel();
    throw new CalendarError("rejected", `Google Calendar answered ${res.status}.`);
  }

  /** Google refuses a FreeBusy range that is too long, so a long range is read in pieces. */
  async function freeBusy(ids: string[], range: Interval): Promise<Busy[]> {
    const pieces: Interval[] = [];
    for (let start = range.start; start < range.end; start += FREEBUSY_MAX) pieces.push({ start, end: Math.min(range.end, start + FREEBUSY_MAX) });
    return (await Promise.all(pieces.map((p) => freeBusyPiece(ids, p)))).flat();
  }

  async function freeBusyPiece(ids: string[], range: Interval): Promise<Busy[]> {
    const res = await ok(
      await api(secret.readRefreshToken as string, "POST", `${base}/calendar/v3/freeBusy`, {
        timeMin: new Date(range.start).toISOString(),
        timeMax: new Date(range.end).toISOString(),
        items: ids.map((id) => ({ id })),
      }),
    );
    const data = (await res.json()) as { calendars?: Record<string, { busy?: { start?: string; end?: string }[]; errors?: { reason?: string }[] }> };
    const out: Busy[] = [];
    for (const id of ids) {
      const c = data.calendars?.[id];
      if (c?.errors?.some((e) => e.reason !== "notFound")) throw new CalendarError("unreachable", "Google could not read a calendar.");
      for (const b of c?.busy ?? []) {
        const start = Date.parse(b.start ?? "");
        const end = Date.parse(b.end ?? "");
        if (Number.isFinite(start) && Number.isFinite(end) && end > start) out.push({ start, end });
      }
    }
    return out;
  }

  async function listEvents(id: string, range: Interval): Promise<Busy[]> {
    const out: Busy[] = [];
    let pageToken = "";
    for (let page = 0; page < 10; page++) {
      const q = new URLSearchParams({
        timeMin: new Date(range.start).toISOString(),
        timeMax: new Date(range.end).toISOString(),
        singleEvents: "true",
        maxResults: "2500",
      });
      if (pageToken) q.set("pageToken", pageToken);
      const res = await api(secret.refreshToken, "GET", `${cal(id)}/events?${q}`);
      if (res.status === 404) {
        await res.body?.cancel();
        return out;
      }
      const data = (await (await ok(res)).json()) as { items?: GoogleEvent[]; nextPageToken?: string };
      for (const e of data.items ?? []) {
        if (e.status === "cancelled" || e.transparency === "transparent") continue;
        if (e.attendees?.some((a) => a.self && a.responseStatus === "declined")) continue;
        const start = instantOf(e.start, zone);
        const end = instantOf(e.end, zone);
        if (start === null || end === null || end <= start) continue;
        const block: Busy = { start, end };
        const marker = e.extendedProperties?.private?.hyperboxBookingId;
        if (marker) block.bookingId = marker;
        out.push(block);
      }
      if (!data.nextPageToken) return out;
      pageToken = data.nextPageToken;
    }
    return out;
  }

  async function written(res: Response, calendarId: string, meet: boolean): Promise<Written> {
    const e = (await (await ok(res)).json()) as GoogleEvent;
    if (!e.id) throw new CalendarError("unreachable", "Google sent no event id.");
    let link = meetLinkOf(e);
    // Meet links are usually made at once; a pending request is read back once.
    if (meet && !link && e.conferenceData?.createRequest?.status?.statusCode === "pending") {
      await sleep(1000);
      const again = await api(secret.refreshToken, "GET", `${cal(calendarId)}/events/${encodeURIComponent(e.id)}`);
      if (again.ok) link = meetLinkOf((await again.json()) as GoogleEvent);
      else await again.body?.cancel();
    }
    return { eventId: e.id, meetLink: link };
  }

  return {
    async check() {
      await accessToken(cfg, secret.refreshToken, true);
      if (!secret.readRefreshToken) return;
      try {
        await accessToken(cfg, secret.readRefreshToken, true);
      } catch (e) {
        // The app asks again only for the grant that Google refused.
        if (e instanceof CalendarError) e.field = "readRefreshToken";
        throw e;
      }
    },

    async listCalendars() {
      // The calendar list needs the read grant; the events grant alone sees only the primary
      // calendar, which it can always write.
      if (!secret.readRefreshToken) return [{ remoteId: "primary", name: "Primary calendar", primary: true, writable: true }];
      const out: CalendarInfo[] = [];
      let pageToken = "";
      for (let page = 0; page < 5; page++) {
        const q = new URLSearchParams({ minAccessRole: "reader" });
        if (pageToken) q.set("pageToken", pageToken);
        const res = await ok(await api(secret.readRefreshToken, "GET", `${base}/calendar/v3/users/me/calendarList?${q}`));
        const data = (await res.json()) as { items?: { id?: string; summary?: string; summaryOverride?: string; primary?: boolean; accessRole?: string }[]; nextPageToken?: string };
        for (const c of data.items ?? []) {
          if (!c.id) continue;
          out.push({ remoteId: c.id, name: c.summaryOverride ?? c.summary ?? c.id, primary: c.primary === true, writable: c.accessRole === "owner" || c.accessRole === "writer" });
        }
        if (!data.nextPageToken) break;
        pageToken = data.nextPageToken;
      }
      return out;
    },

    async busy(ids, range) {
      if (ids.length === 0) return [];
      if (secret.readRefreshToken) return freeBusy(ids, range);
      return (await Promise.all(ids.map((id) => listEvents(id, range)))).flat();
    },

    async create(calendarId, draft) {
      const q = new URLSearchParams({ conferenceDataVersion: "1", sendUpdates: "all" });
      return written(await api(secret.refreshToken, "POST", `${cal(calendarId)}/events?${q}`, eventBody(draft, true)), calendarId, draft.meet);
    },

    async update(calendarId, eventId, draft) {
      const q = new URLSearchParams({ conferenceDataVersion: "1", sendUpdates: "all" });
      return written(await api(secret.refreshToken, "PATCH", `${cal(calendarId)}/events/${encodeURIComponent(eventId)}?${q}`, eventBody(draft, false)), calendarId, false);
    },

    async remove(calendarId, eventId) {
      const res = await api(secret.refreshToken, "DELETE", `${cal(calendarId)}/events/${encodeURIComponent(eventId)}?sendUpdates=all`);
      if (res.status === 404 || res.status === 410) {
        await res.body?.cancel();
        return;
      }
      await (await ok(res)).body?.cancel();
    },
  };
}
