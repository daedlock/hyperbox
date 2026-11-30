// The job runner: the cron calls it every five minutes, and requests call it for their own
// host right after a change so emails go out at once.

import type { EventRef } from "./calendars/types.ts";
import { bookingById, eventTypeById, hostById } from "./db.ts";
import type { HostRow, StoredBooking } from "./db.ts";
import type { Ctx, Env } from "./env.ts";
import { MailLater, send } from "./email/guard.ts";
import { render, renderHostNotice } from "./email/templates.ts";
import { removeEvent } from "./events.ts";
import type { CalendarPayload, JobKind, NotifyPayload, WebhookPayload } from "./jobs.ts";
import { hostLock } from "./lock.ts";
import { DAY, MINUTE } from "./time.ts";
import { deliverWebhook } from "./webhooks.ts";

interface JobRow {
  id: number;
  host_id: string;
  booking_id: string | null;
  kind: JobKind;
  run_at: number;
  payload: string;
  attempts: number;
}

const BACKOFF = [1, 5, 30, 120, 720].map((m) => m * MINUTE);

/** A notice that no longer fits its booking (moved, canceled, already sent the other way). */
function stale(p: NotifyPayload, b: StoredBooking, now: number): boolean {
  switch (p.template) {
    case "reminder":
      return b.status !== "confirmed" || b.start !== p.start || b.start <= now;
    case "followup":
      return b.status !== "confirmed" || b.start !== p.start || b.noShow;
    case "confirmation":
      return b.status !== "confirmed";
    case "requested":
    case "approval_request":
    case "held":
      return b.status !== "pending";
    default:
      return false;
  }
}

// The host can turn off booking emails, except the ones that need the host to act.
const ALWAYS_TO_HOST = new Set(["held", "approval_request", "calendar_error"]);

/**
 * The action a notice belongs to: the same booking, notice and time is one mail, even when two
 * jobs ask for it. A host may ask to reschedule and lose a calendar once a day.
 */
function dedupe(c: Ctx, p: NotifyPayload, b: StoredBooking | null): string {
  const day = Math.floor(c.now / DAY);
  const parts = [p.template, p.to, c.host.id, b?.id ?? "", b?.start ?? "", p.extra?.oldStart ?? "", p.extra?.before ?? ""];
  if (p.template === "ask_reschedule") parts.push(day);
  if (p.template === "calendar_error") parts.push(p.extra?.account ?? "", day);
  return parts.join(":");
}

async function notify(c: Ctx, bookingId: string | null, p: NotifyPayload): Promise<void> {
  if (p.to === "host" && c.host.notify_email !== 1 && !ALWAYS_TO_HOST.has(p.template)) return;
  if (p.template === "calendar_error") {
    const mail = renderHostNotice("calendar_error", c.host, { account: p.extra?.account });
    await send(c.env, c.host, mail, { template: p.template, side: "host", bookingId: null, dedupe: dedupe(c, p, null) }, c.now);
    return;
  }
  const b = bookingId ? await bookingById(c.env.DB, c.host.id, bookingId) : null;
  const et = b && (await eventTypeById(c.env.DB, c.host.id, b.eventTypeId));
  if (!b || !et || stale(p, b, c.now)) return;
  const mail = render(p.template, p.to, { env: c.env, host: c.host, et, booking: b, extra: p.extra ?? {} });
  await send(c.env, c.host, mail, { template: p.template, side: p.to, bookingId: b.id, dedupe: dedupe(c, p, b) }, c.now);
}

async function calendarRetry(c: Ctx, p: CalendarPayload): Promise<void> {
  if (p.op === "remove") return removeEvent(c, p.ref);
  // Seats may change meanwhile: the shared event is rewritten inside the host's lock.
  const out = await hostLock(c.env, c.host.id).run(c.host.id, { op: "syncGroup", eventTypeId: p.eventTypeId, start: p.start, ref: p.ref as EventRef | null });
  if (!out.ok) throw new Error(out.error.message);
}

async function runOne(env: Env, j: JobRow, host: HostRow, now: number): Promise<void> {
  const c: Ctx = { env, host, now };
  const payload = JSON.parse(j.payload);
  if (j.kind === "notify") return notify(c, j.booking_id, payload as NotifyPayload);
  if (j.kind === "webhook") return deliverWebhook(env, host.id, payload as WebhookPayload);
  return calendarRetry(c, payload as CalendarPayload);
}

/**
 * Runs due jobs. A job is claimed by setting done_at before it runs, so two runners never
 * send the same email; a failure clears the claim and retries later, at most six times.
 */
export async function runJobs(env: Env, now: number, hostId: string | null = null, limit = 100): Promise<number> {
  const { results } = await env.DB.prepare(
    `SELECT id, host_id, booking_id, kind, run_at, payload, attempts FROM jobs WHERE done_at IS NULL AND run_at <= ?${hostId ? " AND host_id = ?" : ""} ORDER BY run_at, id LIMIT ?`,
  )
    .bind(...(hostId ? [now, hostId, limit] : [now, limit]))
    .all<JobRow>();
  const hosts = new Map<string, HostRow | null>();
  for (const j of results) {
    const claimed = await env.DB.prepare("UPDATE jobs SET done_at = ?, attempts = attempts + 1 WHERE id = ? AND done_at IS NULL").bind(now, j.id).run();
    if (claimed.meta.changes !== 1) continue;
    if (!hosts.has(j.host_id)) hosts.set(j.host_id, await hostById(env.DB, j.host_id));
    const host = hosts.get(j.host_id);
    if (!host) continue;
    try {
      await runOne(env, j, host, now);
    } catch (e) {
      if (e instanceof MailLater) {
        // Not a failure: the host's daily cap is full, so the job waits and keeps its tries.
        await env.DB.prepare("UPDATE jobs SET done_at = NULL, run_at = ?, attempts = attempts - 1 WHERE id = ?").bind(e.at, j.id).run();
        continue;
      }
      const attempts = j.attempts + 1;
      const retry = attempts <= BACKOFF.length;
      await env.DB.prepare("UPDATE jobs SET done_at = ?, run_at = ?, last_error = ? WHERE id = ?")
        .bind(retry ? null : now, retry ? now + BACKOFF[attempts - 1] : j.run_at, String(e instanceof Error ? e.message : e).slice(0, 500), j.id)
        .run();
    }
  }
  return results.length;
}

/** The cron: due jobs, then old rows that nothing reads any more. */
export async function cron(env: Env, now: number): Promise<void> {
  for (let round = 0; round < 10 && (await runJobs(env, now)) === 100; round++);
  await env.DB.batch([
    env.DB.prepare("DELETE FROM rate_limits WHERE expires_at < ?").bind(now),
    env.DB.prepare("DELETE FROM recovery WHERE expires_at < ?").bind(now),
    env.DB.prepare("DELETE FROM jobs WHERE done_at IS NOT NULL AND done_at < ?").bind(now - 30 * DAY),
    env.DB.prepare("DELETE FROM busy_window WHERE at < ?").bind(now - 30 * DAY),
    env.DB.prepare("DELETE FROM changes WHERE at < ?").bind(now - 90 * DAY),
    env.DB.prepare("DELETE FROM mail_log WHERE at < ?").bind(now - 30 * DAY),
  ]);
}
