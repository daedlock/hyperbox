// The desktop API: the app manages the host, calendars, event types and bookings here.

import { wallInstant } from "../availability.ts";
import { connectionAad, markConnectionError, openConnection } from "../busy.ts";
import { calendarClient } from "../calendars/index.ts";
import { CalendarError } from "../calendars/types.ts";
import { hostKey, seal } from "../crypto.ts";
import { csv } from "../csv.ts";
import { bookingById, eventTypeById, hostBySlug, scheduleById, toBooking, toEventType, toSchedule } from "../db.ts";
import type { BookingRow, CalendarRow, ConnectionRow, EventTypeRow, HostRow, ScheduleRow, StoredBooking, StoredEventType } from "../db.ts";
import { send } from "../email/guard.ts";
import { renderHostNotice } from "../email/templates.ts";
import { isDev } from "../env.ts";
import type { Env } from "../env.ts";
import { HttpError, invalid, json, notFound, readJson, unauthorized, unreachable } from "../http.ts";
import { base64url, fromBase64url, newApiKey, randomCode, randomId, randomSlug, sha256Hex } from "../ids.ts";
import { notifyJob } from "../jobs.ts";
import type { EventType } from "../model.ts";
import { clientIp, rateLimit } from "../ratelimit.ts";
import type { Route, Router } from "../router.ts";
import { slotsAnswer, slotsParams } from "../slots.ts";
import { addDays, DAY, daysBetween, wall } from "../time.ts";
import * as v from "../validate.ts";
import { webhookAad, webhookSecret } from "../webhooks.ts";
import { bookingHostView, eventTypeView, hostUrl, hostView, isoTime, singleUrl } from "../views.ts";
import { ctx, flushJobs, ID, locked, pathParam } from "./common.ts";

type Authed = (r: Route, host: HostRow) => Promise<Response>;

const API_KEY = /^hb_[A-Za-z0-9_-]{43}$/;

function auth(handler: Authed) {
  return async (r: Route) => {
    const m = /^Bearer (\S+)$/.exec(r.req.headers.get("authorization") ?? "");
    if (!m || !API_KEY.test(m[1])) throw unauthorized();
    const host = await r.env.DB.prepare("SELECT * FROM hosts WHERE api_key_hash = ?").bind(await sha256Hex(m[1])).first<HostRow>();
    if (!host) throw unauthorized();
    return handler(r, host);
  };
}

const isUnique = (e: unknown) => String(e).includes("UNIQUE constraint failed");

function slugTaken(env: Env, slug: string): HttpError {
  return new HttpError(409, "slug_taken", `${new URL(env.PUBLIC_URL).host}/${slug} is taken.`, "slug");
}

const noContent = () => new Response(null, { status: 204 });

// ---- Host ----

async function signUp(r: Route): Promise<Response> {
  await rateLimit(r.env, "signup", clientIp(r.req), 5, 3600, r.now);
  const input = v.hostCreate(await readJson(r.req));
  if (await hostBySlug(r.env.DB, input.slug)) throw slugTaken(r.env, input.slug);
  const id = randomId();
  const apiKey = newApiKey();
  try {
    await r.env.DB.prepare(
      "INSERT INTO hosts (id, slug, name, email, timezone, locale, api_key_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
      .bind(id, input.slug, input.name, input.email, input.timezone, input.locale, await sha256Hex(apiKey), r.now)
      .run();
  } catch (e) {
    if (isUnique(e)) throw slugTaken(r.env, input.slug);
    throw e;
  }
  return json({ hostId: id, apiKey, url: hostUrl(r.env, input.slug) }, 201);
}

async function slugCheck(r: Route): Promise<Response> {
  await rateLimit(r.env, "slug", clientIp(r.req), 60, 60, r.now);
  const raw = (r.url.searchParams.get("slug") ?? "").trim().toLowerCase().slice(0, 60);
  const valid = (s: string) => {
    try {
      v.hostSlug(s);
      return true;
    } catch {
      return false;
    }
  };
  const stem = raw.replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 32) || "my";
  const candidates = [...new Set([stem, `${stem}-meet`, `${stem}-call`, ...[2, 3, 4, 5, 6, 7, 8, 9].map((n) => `${stem}${n}`), `${stem}-${randomSlug(3)}`])].filter(
    (s) => s !== raw && valid(s),
  );
  const asked = valid(raw) ? [raw] : [];
  const all = [...asked, ...candidates];
  const { results } = await r.env.DB.prepare(`SELECT slug FROM hosts WHERE slug IN (${all.map(() => "?").join(", ")})`)
    .bind(...all)
    .all<{ slug: string }>();
  const used = new Set(results.map((x) => x.slug));
  return json({ free: asked.length === 1 && !used.has(raw), suggestions: candidates.filter((s) => !used.has(s)).slice(0, 2) });
}

const recoveryHash = (email: string, code: string) => sha256Hex(`recovery:${email.toLowerCase()}:${code}`);

async function recover(r: Route): Promise<Response> {
  await rateLimit(r.env, "recover", clientIp(r.req), 5, 3600, r.now);
  const email = v.email((await readJson(r.req)).email, "email").toLowerCase();
  await rateLimit(r.env, "recover-email", email, 3, 3600, r.now);
  const host = await r.env.DB.prepare("SELECT * FROM hosts WHERE lower(email) = ? ORDER BY created_at DESC LIMIT 1").bind(email).first<HostRow>();
  if (host) {
    const code = randomCode();
    await r.env.DB.prepare(
      "INSERT INTO recovery (email, host_id, code_hash, expires_at, attempts) VALUES (?, ?, ?, ?, 0) ON CONFLICT (email) DO UPDATE SET host_id = excluded.host_id, code_hash = excluded.code_hash, expires_at = excluded.expires_at, attempts = 0",
    )
      .bind(email, host.id, await recoveryHash(email, code), r.now + 15 * 60_000)
      .run();
    // Sent after the answer: the time to answer says nothing about whether the address exists.
    r.exec.waitUntil(send(r.env, host, renderHostNotice("recovery", host, { code }), { template: "recovery", side: "host", bookingId: null, dedupe: null }, r.now));
  }
  return json({}, 202);
}

async function recoverConfirm(r: Route): Promise<Response> {
  await rateLimit(r.env, "recover-confirm", clientIp(r.req), 10, 3600, r.now);
  const body = await readJson(r.req);
  const email = v.email(body.email, "email").toLowerCase();
  const code = typeof body.code === "string" ? body.code.trim() : "";
  const refused = invalid("code", "This code is not valid. Ask for a new one.");
  if (!/^\d{6}$/.test(code)) throw refused;
  const row = await r.env.DB.prepare("SELECT * FROM recovery WHERE email = ?").bind(email).first<{ host_id: string; code_hash: string; expires_at: number; attempts: number }>();
  if (!row || row.expires_at < r.now || row.attempts >= 5) throw refused;
  if ((await recoveryHash(email, code)) !== row.code_hash) {
    await r.env.DB.prepare("UPDATE recovery SET attempts = attempts + 1 WHERE email = ?").bind(email).run();
    throw refused;
  }
  const apiKey = newApiKey();
  await r.env.DB.batch([
    r.env.DB.prepare("UPDATE hosts SET api_key_hash = ? WHERE id = ?").bind(await sha256Hex(apiKey), row.host_id),
    r.env.DB.prepare("DELETE FROM recovery WHERE email = ?").bind(email),
  ]);
  return json({ apiKey });
}

async function patchHost(r: Route, host: HostRow): Promise<Response> {
  const p = v.hostPatch(await readJson(r.req));
  if (p.slug && p.slug !== host.slug && (await hostBySlug(r.env.DB, p.slug))) throw slugTaken(r.env, p.slug);
  const columns: [string, unknown][] = [];
  if (p.slug !== undefined) columns.push(["slug", p.slug]);
  if (p.name !== undefined) columns.push(["name", p.name]);
  if (p.welcome !== undefined) columns.push(["welcome", p.welcome]);
  if (p.avatarUrl !== undefined) columns.push(["avatar_url", p.avatarUrl]);
  if (p.timezone !== undefined) columns.push(["timezone", p.timezone]);
  if (p.email !== undefined) columns.push(["email", p.email]);
  if (p.brandColor !== undefined) columns.push(["brand_color", p.brandColor]);
  if (p.notifyEmail !== undefined) columns.push(["notify_email", p.notifyEmail ? 1 : 0]);
  if (columns.length) {
    try {
      await r.env.DB.prepare(`UPDATE hosts SET ${columns.map(([k]) => `${k} = ?`).join(", ")} WHERE id = ?`)
        .bind(...columns.map(([, x]) => x), host.id)
        .run();
    } catch (e) {
      if (isUnique(e) && p.slug) throw slugTaken(r.env, p.slug);
      throw e;
    }
  }
  const updated = await r.env.DB.prepare("SELECT * FROM hosts WHERE id = ?").bind(host.id).first<HostRow>();
  return json(hostView(r.env, updated as HostRow));
}

/**
 * Turn off: every row of the host goes, credentials first. Calendar events stay in the calendars.
 * The mail log stays until the cron removes it (30 days, hashed addresses only): a new host must
 * not reset the caps of the address it mailed.
 */
async function turnOff(r: Route, host: HostRow): Promise<Response> {
  const tables = ["connections", "calendars", "busy_window", "schedules", "event_types", "single_use", "bookings", "jobs", "changes", "webhooks", "recovery"];
  await r.env.DB.batch([
    ...tables.map((t) => r.env.DB.prepare(`DELETE FROM ${t} WHERE host_id = ?`).bind(host.id)),
    r.env.DB.prepare("DELETE FROM hosts WHERE id = ?").bind(host.id),
  ]);
  return noContent();
}

// ---- Connections and calendars ----

const connectionView = (c: ConnectionRow) => ({ id: c.id, kind: c.kind, account: c.account, status: c.status, error: c.error });

async function putConnection(r: Route, host: HostRow): Promise<Response> {
  const id = v.appId(r.params.id, "id");
  const input = v.connection(await readJson(r.req), isDev(r.env));
  try {
    await calendarClient(r.env, input.secret, input.account, host.timezone).check();
  } catch (e) {
    if (!(e instanceof CalendarError)) throw e;
    if (e.kind === "unreachable") throw unreachable("The calendar cannot be reached now. Try again in a few minutes.");
    const field = e.field ?? (input.secret.kind === "google" ? "refreshToken" : e.kind === "auth" ? "password" : "url");
    throw invalid(field, e.kind === "auth" ? "The calendar refused this sign-in." : "The calendar did not accept this address.");
  }
  const sealed = await seal(await hostKey(r.env.MASTER_KEY, host.id), JSON.stringify(input.secret), connectionAad(host.id, id));
  await r.env.DB.batch([
    r.env.DB.prepare(
      "INSERT INTO connections (host_id, id, kind, account, secret, status, error, updated_at) VALUES (?, ?, ?, ?, ?, 'ok', NULL, ?) ON CONFLICT (host_id, id) DO UPDATE SET kind = excluded.kind, account = excluded.account, secret = excluded.secret, status = 'ok', error = NULL, updated_at = excluded.updated_at",
    ).bind(host.id, id, input.secret.kind, input.account, sealed, r.now),
    // New access may see other calendars: the next page reads them.
    r.env.DB.prepare("DELETE FROM busy_window WHERE host_id = ? AND connection_id = ?").bind(host.id, id),
  ]);
  return json({ connection: { id, kind: input.secret.kind, account: input.account, status: "ok", error: null } });
}

async function deleteConnection(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  await r.env.DB.batch(
    ["connections WHERE host_id = ? AND id = ?", "calendars WHERE host_id = ? AND connection_id = ?", "busy_window WHERE host_id = ? AND connection_id = ?"].map((q) =>
      r.env.DB.prepare(`DELETE FROM ${q}`).bind(host.id, id),
    ),
  );
  return noContent();
}

async function listConnections(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM connections WHERE host_id = ? ORDER BY id").bind(host.id).all<ConnectionRow>();
  return json({ connections: results.map(connectionView) });
}

async function liveCalendars(r: Route, host: HostRow): Promise<Response> {
  const row = await r.env.DB.prepare("SELECT * FROM connections WHERE host_id = ? AND id = ?").bind(host.id, pathParam(r.params.id, ID)).first<ConnectionRow>();
  if (!row) throw notFound("This connection does not exist.");
  const c = ctx(r, host);
  try {
    return json({ calendars: await (await openConnection(c, row)).listCalendars() });
  } catch (e) {
    if (!(e instanceof CalendarError)) throw e;
    console.warn("calendar list failed", row.kind, e.kind, e.message);
    await markConnectionError(c, row, e);
    throw unreachable(e.kind === "auth" ? "Booking cannot reach this calendar. Sign in again." : "The calendar cannot be reached now. Try again in a few minutes.");
  }
}

const calendarView = (c: CalendarRow) => ({ connectionId: c.connection_id, remoteId: c.remote_id, name: c.name, checkBusy: c.check_busy === 1, target: c.target === 1 });

async function listCalendars(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM calendars WHERE host_id = ? ORDER BY connection_id, name").bind(host.id).all<CalendarRow>();
  return json({ calendars: results.map(calendarView) });
}

async function putCalendars(r: Route, host: HostRow): Promise<Response> {
  const choices = v.calendars(await readJson(r.req));
  const { results } = await r.env.DB.prepare("SELECT id FROM connections WHERE host_id = ?").bind(host.id).all<{ id: string }>();
  const known = new Set(results.map((x) => x.id));
  choices.forEach((c, i) => {
    if (!known.has(c.connectionId)) throw invalid(`calendars.${i}.connectionId`, "Upload this account's calendar access first.");
  });
  const insert = r.env.DB.prepare("INSERT INTO calendars (host_id, connection_id, remote_id, name, check_busy, target) VALUES (?, ?, ?, ?, ?, ?)");
  await r.env.DB.batch([
    r.env.DB.prepare("DELETE FROM calendars WHERE host_id = ?").bind(host.id),
    // Other calendars block other times: the next page reads them.
    r.env.DB.prepare("DELETE FROM busy_window WHERE host_id = ?").bind(host.id),
    ...choices.map((c) => insert.bind(host.id, c.connectionId, c.remoteId, c.name, c.checkBusy ? 1 : 0, c.target ? 1 : 0)),
  ]);
  return listCalendars(r, host);
}

// ---- Schedules ----

async function listSchedules(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM schedules WHERE host_id = ? ORDER BY name").bind(host.id).all<ScheduleRow>();
  return json({ schedules: results.map(toSchedule) });
}

async function putSchedule(r: Route, host: HostRow): Promise<Response> {
  const s = v.schedule(await readJson(r.req), v.appId(r.params.id, "id"));
  await r.env.DB.prepare(
    "INSERT INTO schedules (host_id, id, name, timezone, weekly, overrides) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (host_id, id) DO UPDATE SET name = excluded.name, timezone = excluded.timezone, weekly = excluded.weekly, overrides = excluded.overrides",
  )
    .bind(host.id, s.id, s.name, s.timezone, JSON.stringify(s.weekly), JSON.stringify(s.overrides))
    .run();
  return json(s);
}

async function deleteSchedule(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  const used = await r.env.DB.prepare("SELECT 1 FROM event_types WHERE host_id = ? AND deleted = 0 AND json_extract(config, '$.scheduleId') = ? LIMIT 1")
    .bind(host.id, id)
    .first();
  if (used) throw new HttpError(409, "in_use", "An event type uses this schedule.");
  await r.env.DB.prepare("DELETE FROM schedules WHERE host_id = ? AND id = ?").bind(host.id, id).run();
  return noContent();
}

// ---- Event types ----

async function liveEventType(r: Route, host: HostRow): Promise<StoredEventType> {
  const et = await eventTypeById(r.env.DB, host.id, pathParam(r.params.id, ID));
  if (!et || et.deleted) throw notFound("This event type does not exist.");
  return et;
}

async function listEventTypes(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM event_types WHERE host_id = ? AND deleted = 0 ORDER BY position, title").bind(host.id).all<EventTypeRow>();
  return json({ eventTypes: results.map((row) => eventTypeView(r.env, host, toEventType(row))) });
}

async function saveEventType(r: Route, host: HostRow, et: EventType): Promise<void> {
  if (!et.config.fixedSlots && !(await scheduleById(r.env.DB, host.id, et.config.scheduleId))) throw invalid("config.scheduleId", "This schedule does not exist.");
  const clash = await r.env.DB.prepare("SELECT 1 FROM event_types WHERE host_id = ? AND slug = ? AND deleted = 0 AND id != ?").bind(host.id, et.slug, et.id).first();
  const taken = new HttpError(409, "slug_taken", `The link ${et.slug} is taken.`, "slug");
  if (clash) throw taken;
  try {
    await r.env.DB.prepare(
      `INSERT INTO event_types (host_id, id, slug, title, description, secret, active, kind, config, position, deleted) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
       ON CONFLICT (host_id, id) DO UPDATE SET slug = excluded.slug, title = excluded.title, description = excluded.description, secret = excluded.secret,
       active = excluded.active, kind = excluded.kind, config = excluded.config, position = excluded.position, deleted = 0`,
    )
      .bind(host.id, et.id, et.slug, et.title, et.description, et.secret ? 1 : 0, et.active ? 1 : 0, et.kind, JSON.stringify(et.config), et.position)
      .run();
  } catch (e) {
    if (isUnique(e)) throw taken;
    throw e;
  }
}

async function putEventType(r: Route, host: HostRow): Promise<Response> {
  const et = v.eventType(await readJson(r.req, 256 * 1024), v.appId(r.params.id, "id"), isDev(r.env));
  await saveEventType(r, host, et);
  return json(eventTypeView(r.env, host, { ...et, deleted: false }));
}

async function deleteEventType(r: Route, host: HostRow): Promise<Response> {
  await r.env.DB.prepare("UPDATE event_types SET deleted = 1, active = 0 WHERE host_id = ? AND id = ?").bind(host.id, pathParam(r.params.id, ID)).run();
  return noContent();
}

async function singleUse(r: Route, host: HostRow): Promise<Response> {
  const et = await liveEventType(r, host);
  const token = randomId(18);
  await r.env.DB.prepare("INSERT INTO single_use (token, host_id, event_type_id, created_at) VALUES (?, ?, ?, ?)").bind(token, host.id, et.id, r.now).run();
  return json({ url: singleUrl(r.env, token) }, 201);
}

async function oneOff(r: Route, host: HostRow): Promise<Response> {
  const input = v.oneOff(await readJson(r.req), isDev(r.env));
  const config = v.eventConfig(
    { durations: [input.duration], locations: [input.location], fixedSlots: input.slots, minNotice: 0, allowInviteeReschedule: false },
    isDev(r.env),
  );
  const et: EventType = {
    id: `one-off-${randomId(12)}`,
    slug: `meet-${randomSlug(10)}`,
    title: input.title,
    description: input.description,
    secret: true,
    active: true,
    kind: "one_off",
    config,
    position: 0,
  };
  await saveEventType(r, host, et);
  const view = eventTypeView(r.env, host, { ...et, deleted: false });
  return json({ eventType: view, url: view.url }, 201);
}

// ---- Bookings ----

const VIEWS = {
  upcoming: { where: "status = 'confirmed' AND end >= ?", now: true, asc: true },
  past: { where: "status = 'confirmed' AND end < ?", now: true, asc: false },
  canceled: { where: "status IN ('canceled', 'declined')", now: false, asc: false },
  pending: { where: "status = 'pending'", now: false, asc: true },
} as const;

async function eventTypesOf(env: Env, host: HostRow): Promise<Map<string, StoredEventType>> {
  const { results } = await env.DB.prepare("SELECT * FROM event_types WHERE host_id = ?").bind(host.id).all<EventTypeRow>();
  return new Map(results.map((row) => [row.id, toEventType(row)]));
}

/** The filtered bookings, oldest or newest first; `after` continues a page. */
async function findBookings(r: Route, host: HostRow, limit: number, after: [number, string] | null): Promise<StoredBooking[]> {
  const name = r.url.searchParams.get("view") ?? "upcoming";
  if (!(name in VIEWS)) throw invalid("view", "Use upcoming, past, canceled or pending.");
  const view = VIEWS[name as keyof typeof VIEWS];
  const where = ["host_id = ?", view.where];
  const args: unknown[] = [host.id];
  if (view.now) args.push(r.now);
  const et = r.url.searchParams.get("eventType");
  if (et) {
    where.push("event_type_id = ?");
    args.push(et.slice(0, 128));
  }
  const q = (r.url.searchParams.get("q") ?? "").trim().slice(0, 100);
  if (q) {
    const like = `%${q.toLowerCase().replace(/[\\%_]/g, (ch) => `\\${ch}`)}%`;
    where.push("(lower(name) LIKE ? ESCAPE '\\' OR lower(email) LIKE ? ESCAPE '\\')");
    args.push(like, like);
  }
  if (after) {
    where.push(view.asc ? "(start > ? OR (start = ? AND id > ?))" : "(start < ? OR (start = ? AND id < ?))");
    args.push(after[0], after[0], after[1]);
  }
  const dir = view.asc ? "ASC" : "DESC";
  const { results } = await r.env.DB.prepare(`SELECT * FROM bookings WHERE ${where.join(" AND ")} ORDER BY start ${dir}, id ${dir} LIMIT ?`)
    .bind(...args, limit)
    .all<BookingRow>();
  return results.map(toBooking);
}

function cursorOf(s: string | null): [number, string] | null {
  if (!s) return null;
  try {
    const value = JSON.parse(new TextDecoder().decode(fromBase64url(s)));
    if (Array.isArray(value) && Number.isInteger(value[0]) && typeof value[1] === "string") return [value[0], value[1]];
  } catch {
    // falls through to the error below
  }
  throw invalid("cursor", "This page link is not valid.");
}

async function listBookings(r: Route, host: HostRow): Promise<Response> {
  const page = await findBookings(r, host, 51, cursorOf(r.url.searchParams.get("cursor")));
  const types = await eventTypesOf(r.env, host);
  const shown = page.slice(0, 50);
  const last = shown[shown.length - 1];
  return json({
    bookings: shown.flatMap((b) => {
      const et = types.get(b.eventTypeId);
      return et ? [bookingHostView(r.env, host, et, b, r.now)] : [];
    }),
    cursor: page.length > 50 && last ? base64url(new TextEncoder().encode(JSON.stringify([last.start, last.id]))) : null,
  });
}

async function bookingsCsv(r: Route, host: HostRow): Promise<Response> {
  const types = await eventTypesOf(r.env, host);
  const rows = (await findBookings(r, host, 10_000, null)).map((b) => {
    const et = types.get(b.eventTypeId);
    const answers = (et?.config.questions ?? [])
      .filter((q) => b.answers[q.id] !== undefined)
      .map((q) => `${q.label}: ${([] as string[]).concat(b.answers[q.id]).join(", ")}`)
      .join("; ");
    return [b.id, b.status, et?.title ?? "", isoTime(b.start), isoTime(b.end), b.timezone, b.name, b.email, b.guests.join(" "), b.place, answers, b.noShow ? "yes" : "", b.hostNote, b.cancelReason, b.canceledBy ?? "", isoTime(b.createdAt)];
  });
  const head = ["Booking ID", "Status", "Event type", "Start (UTC)", "End (UTC)", "Invitee time zone", "Name", "Email", "Guests", "Place", "Answers", "No-show", "Host note", "Cancel reason", "Canceled by", "Created (UTC)"];
  return new Response(csv([head, ...rows]), {
    headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="bookings.csv"', "cache-control": "no-store" },
  });
}

async function hostBooking(r: Route, host: HostRow, id: string): Promise<Response> {
  const b = await bookingById(r.env.DB, host.id, id);
  const et = b && (await eventTypeById(r.env.DB, host.id, b.eventTypeId));
  if (!b || !et) throw notFound("This booking does not exist.");
  return json({ booking: bookingHostView(r.env, host, et, b, Date.now()) });
}

async function getBooking(r: Route, host: HostRow): Promise<Response> {
  const b = await bookingById(r.env.DB, host.id, pathParam(r.params.id, ID));
  const et = b && (await eventTypeById(r.env.DB, host.id, b.eventTypeId));
  if (!b || !et) throw notFound("This booking does not exist.");
  return json(bookingHostView(r.env, host, et, b, r.now));
}

async function cancelBooking(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  await locked(r, host.id, { op: "cancel", bookingId: id, reason: v.message(await readJson(r.req)), by: "host" });
  return hostBooking(r, host, id);
}

async function rescheduleBooking(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  const start = v.instant((await readJson(r.req)).start, "start");
  await locked(r, host.id, { op: "reschedule", bookingId: id, start, timezone: null, by: "host" });
  return hostBooking(r, host, id);
}

async function askReschedule(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  const msg = v.message(await readJson(r.req));
  const b = await bookingById(r.env.DB, host.id, id);
  if (!b) throw notFound("This booking does not exist.");
  if ((b.status !== "confirmed" && b.status !== "pending") || b.start <= r.now) throw invalid("status", "Only a booking that has not started can move.");
  const asked = await r.env.DB.prepare(
    "SELECT 1 FROM jobs WHERE booking_id = ? AND kind = 'notify' AND json_extract(payload, '$.template') = 'ask_reschedule' AND run_at > ?",
  )
    .bind(b.id, r.now - DAY)
    .first();
  if (asked) throw new HttpError(429, "rate_limited", `You asked ${b.name} for a new time less than a day ago. Ask again tomorrow.`);
  await notifyJob(r.env.DB, host.id, b.id, { template: "ask_reschedule", to: "invitee", extra: { message: msg } }, r.now).run();
  flushJobs(r, host.id);
  return hostBooking(r, host, id);
}

async function approveBooking(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  await readJson(r.req);
  await locked(r, host.id, { op: "approve", bookingId: id });
  return hostBooking(r, host, id);
}

async function declineBooking(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  await locked(r, host.id, { op: "decline", bookingId: id, message: v.message(await readJson(r.req)) });
  return hostBooking(r, host, id);
}

async function patchBooking(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  const body = await readJson(r.req);
  const sets: [string, unknown][] = [];
  if (body.noShow !== undefined) sets.push(["no_show", v.bool(body.noShow, "noShow") ? 1 : 0]);
  if (body.hostNote !== undefined) sets.push(["host_note", v.optionalText(body.hostNote, "hostNote", 5000, true)]);
  if (sets.length) {
    await r.env.DB.prepare(`UPDATE bookings SET ${sets.map(([k]) => `${k} = ?`).join(", ")} WHERE host_id = ? AND id = ?`)
      .bind(...sets.map(([, x]) => x), host.id, id)
      .run();
  }
  return getBooking(r, host);
}

// ---- Changes, webhooks, insights ----

async function changes(r: Route, host: HostRow): Promise<Response> {
  const raw = r.url.searchParams.get("since");
  const since = raw === null || raw === "" ? 0 : v.int(Number(raw), "since", 0, Number.MAX_SAFE_INTEGER);
  const { results } = await r.env.DB.prepare("SELECT seq, type, booking_id, at FROM changes WHERE host_id = ? AND seq > ? ORDER BY seq LIMIT 500")
    .bind(host.id, since)
    .all<{ seq: number; type: string; booking_id: string | null; at: number }>();
  return json({
    changes: results.map((c) => ({ seq: c.seq, type: c.type, bookingId: c.booking_id, at: isoTime(c.at) })),
    seq: results.length ? results[results.length - 1].seq : since,
  });
}

interface WebhookRow {
  id: string;
  url: string;
  events: string;
  secret: string;
}

async function webhookView(env: Env, host: HostRow, w: WebhookRow) {
  return { id: w.id, url: w.url, events: JSON.parse(w.events) as string[], secret: await webhookSecret(env, host.id, w.id, w.secret) };
}

async function listWebhooks(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT id, url, events, secret FROM webhooks WHERE host_id = ? ORDER BY id").bind(host.id).all<WebhookRow>();
  return json({ webhooks: await Promise.all(results.map((w) => webhookView(r.env, host, w))) });
}

async function findWebhook(r: Route, host: HostRow, id: string): Promise<WebhookRow | null> {
  return r.env.DB.prepare("SELECT id, url, events, secret FROM webhooks WHERE host_id = ? AND id = ?").bind(host.id, id).first<WebhookRow>();
}

async function getWebhook(r: Route, host: HostRow): Promise<Response> {
  const w = await findWebhook(r, host, pathParam(r.params.id, ID));
  if (!w) throw notFound("This webhook does not exist.");
  return json(await webhookView(r.env, host, w));
}

async function putWebhook(r: Route, host: HostRow): Promise<Response> {
  const id = v.appId(r.params.id, "id");
  const input = v.webhook(await readJson(r.req), isDev(r.env));
  const old = await findWebhook(r, host, id);
  if (!old) {
    const count = await r.env.DB.prepare("SELECT count(*) AS n FROM webhooks WHERE host_id = ?").bind(host.id).first<{ n: number }>();
    if ((count?.n ?? 0) >= 10) throw invalid("id", "At most 10 webhooks.");
  }
  const secret = input.secret ?? (old ? await webhookSecret(r.env, host.id, id, old.secret) : randomId(24));
  const sealed = await seal(await hostKey(r.env.MASTER_KEY, host.id), secret, webhookAad(host.id, id));
  await r.env.DB.prepare(
    "INSERT INTO webhooks (host_id, id, url, events, secret) VALUES (?, ?, ?, ?, ?) ON CONFLICT (host_id, id) DO UPDATE SET url = excluded.url, events = excluded.events, secret = excluded.secret",
  )
    .bind(host.id, id, input.url, JSON.stringify(input.events), sealed)
    .run();
  return json({ id, url: input.url, events: input.events, secret });
}

async function deleteWebhook(r: Route, host: HostRow): Promise<Response> {
  await r.env.DB.prepare("DELETE FROM webhooks WHERE host_id = ? AND id = ?").bind(host.id, pathParam(r.params.id, ID)).run();
  return noContent();
}

async function insights(r: Route, host: HostRow): Promise<Response> {
  const from = v.date(r.url.searchParams.get("from"), "from");
  const to = v.date(r.url.searchParams.get("to"), "to");
  if (to < from || daysBetween(from, to) > 366) throw invalid("to", "Ask for at most a year, ending after the start.");
  const { results } = await r.env.DB.prepare("SELECT event_type_id, start, status FROM bookings WHERE host_id = ? AND start >= ? AND start < ? LIMIT 50000")
    .bind(host.id, wallInstant(from, 0, host.timezone), wallInstant(addDays(to, 1), 0, host.timezone))
    .all<{ event_type_id: string; start: number; status: string }>();
  const byType = new Map<string, { booked: number; canceled: number }>();
  const byWeekday = new Array<number>(7).fill(0);
  const byHour = new Array<number>(24).fill(0);
  for (const b of results) {
    if (b.status === "declined") continue;
    const t = byType.get(b.event_type_id) ?? { booked: 0, canceled: 0 };
    t.booked++;
    if (b.status === "canceled") t.canceled++;
    byType.set(b.event_type_id, t);
    if (b.status === "canceled") continue;
    const w = wall(b.start, host.timezone);
    byWeekday[new Date(Date.UTC(w.y, w.m - 1, w.d)).getUTCDay()]++;
    byHour[Math.floor(w.minute / 60)]++;
  }
  return json({ byEventType: [...byType].map(([eventTypeId, t]) => ({ eventTypeId, ...t })), byWeekday, byHour });
}

export function desktopRoutes(router: Router): void {
  router
    .on("POST", "/api/v1/hosts", signUp)
    .on("GET", "/api/v1/slug-check", slugCheck)
    .on("POST", "/api/v1/recover", recover)
    .on("POST", "/api/v1/recover/confirm", recoverConfirm)
    .on("GET", "/api/v1/host", auth(async (r, host) => json(hostView(r.env, host))))
    .on("PATCH", "/api/v1/host", auth(patchHost))
    .on("DELETE", "/api/v1/host", auth(turnOff))

    .on("GET", "/api/v1/connections", auth(listConnections))
    .on("PUT", "/api/v1/connections/:id", auth(putConnection))
    .on("DELETE", "/api/v1/connections/:id", auth(deleteConnection))
    .on("GET", "/api/v1/connections/:id/calendars", auth(liveCalendars))
    .on("GET", "/api/v1/calendars", auth(listCalendars))
    .on("PUT", "/api/v1/calendars", auth(putCalendars))

    .on("GET", "/api/v1/schedules", auth(listSchedules))
    .on("PUT", "/api/v1/schedules/:id", auth(putSchedule))
    .on("DELETE", "/api/v1/schedules/:id", auth(deleteSchedule))

    .on("GET", "/api/v1/event-types", auth(listEventTypes))
    .on("PUT", "/api/v1/event-types/:id", auth(putEventType))
    .on("DELETE", "/api/v1/event-types/:id", auth(deleteEventType))
    .on("POST", "/api/v1/event-types/:id/single-use", auth(singleUse))
    .on("GET", "/api/v1/event-types/:id/slots", auth(async (r, host) => json(await slotsAnswer(ctx(r, host), await liveEventType(r, host), slotsParams(r.url), null))))
    .on("POST", "/api/v1/one-off", auth(oneOff))

    .on("GET", "/api/v1/bookings", auth(listBookings))
    .on("GET", "/api/v1/bookings.csv", auth(bookingsCsv))
    .on("GET", "/api/v1/bookings/:id", auth(getBooking))
    .on("PATCH", "/api/v1/bookings/:id", auth(patchBooking))
    .on("POST", "/api/v1/bookings/:id/cancel", auth(cancelBooking))
    .on("POST", "/api/v1/bookings/:id/reschedule", auth(rescheduleBooking))
    .on("POST", "/api/v1/bookings/:id/ask-reschedule", auth(askReschedule))
    .on("POST", "/api/v1/bookings/:id/approve", auth(approveBooking))
    .on("POST", "/api/v1/bookings/:id/decline", auth(declineBooking))

    .on("GET", "/api/v1/changes", auth(changes))
    .on("GET", "/api/v1/webhooks", auth(listWebhooks))
    .on("GET", "/api/v1/webhooks/:id", auth(getWebhook))
    .on("PUT", "/api/v1/webhooks/:id", auth(putWebhook))
    .on("DELETE", "/api/v1/webhooks/:id", auth(deleteWebhook))
    .on("GET", "/api/v1/insights", auth(insights));
}
