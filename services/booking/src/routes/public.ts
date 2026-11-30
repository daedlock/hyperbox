// The public API: booking pages, embeds and the manage page. No auth; CORS is open.

import { bookingById, bookingByToken, eventTypeById, eventTypeByHostSlug, eventTypeBySlug, hostById, hostBySlug, toEventType } from "../db.ts";
import type { EventTypeRow, HostRow, StoredBooking, StoredEventType } from "../db.ts";
import type { Env } from "../env.ts";
import { gone, json, notFound, readJson } from "../http.ts";
import { clientIp, pageLimit, rateLimit } from "../ratelimit.ts";
import type { Route, Router } from "../router.ts";
import { slotsAnswer, slotsParams } from "../slots.ts";
import { checkTurnstile } from "../turnstile.ts";
import { bookingRequest, instant, message, object, zone } from "../validate.ts";
import { bookingIcs, bookingView, eventTypePublic, hostPublic } from "../views.ts";
import { ctx, locked, pathParam, SLUG, TOKEN } from "./common.ts";

async function host(env: Env, slug: string | undefined): Promise<HostRow> {
  const h = await hostBySlug(env.DB, pathParam(slug, SLUG));
  if (!h) throw notFound();
  return h;
}

async function eventType(env: Env, h: HostRow, slug: string | undefined): Promise<StoredEventType> {
  const et = await eventTypeBySlug(env.DB, h.id, pathParam(slug, SLUG));
  if (!et) throw notFound();
  return et;
}

/** The host and one of its event types in one round trip. */
async function hostAndEventType(env: Env, slug: string | undefined, eventSlug: string | undefined): Promise<[HostRow, StoredEventType]> {
  const hostSlug = pathParam(slug, SLUG);
  const [h, et] = await Promise.all([hostBySlug(env.DB, hostSlug), eventTypeByHostSlug(env.DB, hostSlug, pathParam(eventSlug, SLUG))]);
  if (!h || !et) throw notFound();
  return [h, et];
}

// The first answers of the pages; web.ts serves them inline too.

export async function hostAnswer(env: Env, slug: string | undefined) {
  const h = await host(env, slug);
  const { results } = await env.DB.prepare(
    "SELECT * FROM event_types WHERE host_id = ? AND deleted = 0 AND active = 1 AND secret = 0 AND kind = 'standard' ORDER BY position, title",
  )
    .bind(h.id)
    .all<EventTypeRow>();
  return { host: hostPublic(h), eventTypes: results.map((r) => eventTypePublic(toEventType(r), h.name)) };
}

export async function eventAnswer(env: Env, slug: string | undefined, eventSlug: string | undefined) {
  const [h, et] = await hostAndEventType(env, slug, eventSlug);
  if (!et.active) throw gone();
  return { host: hostPublic(h), eventType: eventTypePublic(et, h.name), secret: et.secret };
}

export async function singleAnswer(env: Env, token: string | undefined) {
  const row = await env.DB.prepare("SELECT host_id, event_type_id, used_at FROM single_use WHERE token = ?")
    .bind(pathParam(token, TOKEN))
    .first<{ host_id: string; event_type_id: string; used_at: number | null }>();
  const h = row && (await hostById(env.DB, row.host_id));
  const et = h && row && (await eventTypeById(env.DB, h.id, row.event_type_id));
  if (!row || !h || !et || et.deleted) throw notFound();
  if (row.used_at !== null) throw gone(`This link was used. Ask ${h.name} for a new one.`);
  return { host: hostPublic(h), eventType: eventTypePublic(et, h.name), single: token as string };
}

async function managed(env: Env, token: string | undefined): Promise<{ h: HostRow; et: StoredEventType; b: StoredBooking }> {
  const b = await bookingByToken(env.DB, pathParam(token, TOKEN));
  const h = b && (await hostById(env.DB, b.hostId));
  const et = h && b && (await eventTypeById(env.DB, h.id, b.eventTypeId));
  if (!b || !h || !et) throw notFound("This booking does not exist.");
  return { h, et, b };
}

export async function bookingAnswer(env: Env, token: string | undefined, now: number) {
  const { h, et, b } = await managed(env, token);
  return { booking: bookingView(env, h, et, b, now) };
}

/** The answer after a change: the booking as it is now. */
async function changed(r: Route, h: HostRow, id: string, status = 200): Promise<Response> {
  const b = await bookingById(r.env.DB, h.id, id);
  const et = b && (await eventTypeById(r.env.DB, h.id, b.eventTypeId));
  if (!b || !et) throw notFound("This booking does not exist.");
  return json({ booking: bookingView(r.env, h, et, b, Date.now()) }, status);
}

export function publicRoutes(router: Router): void {
  router
    .on("GET", "/api/public/hosts/:slug", async (r) => json(await hostAnswer(r.env, r.params.slug)))
    .on("GET", "/api/public/hosts/:slug/:eventSlug", async (r) => {
      const { secret: _, ...answer } = await eventAnswer(r.env, r.params.slug, r.params.eventSlug);
      return json(answer);
    })
    .on("GET", "/api/public/single/:token", async (r) => json(await singleAnswer(r.env, r.params.token)))

    .on("GET", "/api/public/hosts/:slug/:eventSlug/slots", async (r) => {
      await pageLimit(r.env, "slots", clientIp(r.req), r.now);
      const p = slotsParams(r.url);
      const [h, et] = await hostAndEventType(r.env, r.params.slug, r.params.eventSlug);
      const reschedule = r.url.searchParams.get("reschedule");
      const single = r.url.searchParams.get("single");
      let moving: StoredBooking | null = null;
      if (reschedule) {
        moving = await bookingByToken(r.env.DB, pathParam(reschedule, TOKEN));
        if (!moving || moving.hostId !== h.id || moving.eventTypeId !== et.id) throw notFound("This booking does not exist.");
        if (moving.status === "canceled" || moving.status === "declined") throw gone("This booking was canceled.");
      } else if (single) {
        const row = await r.env.DB.prepare("SELECT event_type_id, used_at FROM single_use WHERE token = ? AND host_id = ?")
          .bind(pathParam(single, TOKEN), h.id)
          .first<{ event_type_id: string; used_at: number | null }>();
        if (!row || row.event_type_id !== et.id) throw notFound();
        if (row.used_at !== null) throw gone(`This link was used. Ask ${h.name} for a new one.`);
      } else if (!et.active) {
        throw gone();
      }
      return json(await slotsAnswer(ctx(r, h), et, p, moving));
    })

    .on("POST", "/api/public/bookings", async (r) => {
      await rateLimit(r.env, "book", clientIp(r.req), 20, 600, r.now);
      const body = await readJson(r.req);
      await checkTurnstile(r.env, body.turnstileToken, clientIp(r.req));
      const input = bookingRequest(body);
      const h = await hostBySlug(r.env.DB, input.host);
      if (!h) throw notFound();
      const id = (await locked(r, h.id, { op: "book", input })) as string;
      return changed(r, h, id, 201);
    })

    .on("GET", "/api/public/bookings/:token", async (r) => json(await bookingAnswer(r.env, r.params.token, r.now)))

    .on("POST", "/api/public/bookings/:token/cancel", async (r) => {
      await rateLimit(r.env, "change", clientIp(r.req), 30, 600, r.now);
      const { h, b } = await managed(r.env, r.params.token);
      const reason = message(await readJson(r.req), "reason");
      await locked(r, h.id, { op: "cancel", bookingId: b.id, reason, by: "invitee" });
      return changed(r, h, b.id);
    })

    .on("POST", "/api/public/bookings/:token/reschedule", async (r) => {
      await rateLimit(r.env, "change", clientIp(r.req), 30, 600, r.now);
      const { h, b } = await managed(r.env, r.params.token);
      const body = object(await readJson(r.req), "body");
      const start = instant(body.start, "start");
      const tz = zone(body.timezone, "timezone");
      await locked(r, h.id, { op: "reschedule", bookingId: b.id, start, timezone: tz, by: "invitee" });
      return changed(r, h, b.id);
    })

    .on("GET", "/api/public/bookings/:token/ics", async (r) => {
      const { h, et, b } = await managed(r.env, r.params.token);
      return new Response(bookingIcs(r.env, h, et, b, r.now), {
        headers: { "content-type": "text/calendar; charset=utf-8", "content-disposition": 'attachment; filename="booking.ics"', "cache-control": "no-store" },
      });
    });
}
