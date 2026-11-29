// Work the service does after a request: emails now or later, webhook deliveries, calendar
// retries. Jobs are rows written in the same batch as the change that causes them, so a
// booking never exists without its emails; cron.ts runs them.

import type { EventRef } from "./calendars/types.ts";
import type { StoredBooking, StoredEventType } from "./db.ts";
import { MINUTE } from "./time.ts";

export type Template =
  | "confirmation"
  | "new_booking"
  | "requested"
  | "approval_request"
  | "held"
  | "declined"
  | "reminder"
  | "canceled"
  | "rescheduled"
  | "ask_reschedule"
  | "followup"
  | "calendar_error";

export interface Extra {
  message?: string;
  /** Rescheduled: the old start. */
  oldStart?: number;
  /** Canceled or rescheduled by whom. */
  by?: "host" | "invitee";
  /** Reminder: minutes before the start. */
  before?: number;
  /** Calendar error: the account. */
  account?: string;
}

export interface NotifyPayload {
  template: Template;
  to: "invitee" | "host";
  /** The booking's start when the job was made; a reminder for a moved booking is stale. */
  start?: number;
  extra?: Extra;
}

export interface WebhookPayload {
  webhookId: string;
  type: string;
  body: string;
}

export type CalendarPayload =
  | { op: "remove"; ref: EventRef }
  | { op: "group"; eventTypeId: string; start: number; ref: EventRef | null };

export type JobKind = "notify" | "webhook" | "calendar";

function job(db: D1Database, hostId: string, bookingId: string | null, kind: JobKind, tag: string, runAt: number, payload: unknown): D1PreparedStatement {
  return db
    .prepare("INSERT INTO jobs (host_id, booking_id, kind, tag, run_at, payload) VALUES (?, ?, ?, ?, ?, ?)")
    .bind(hostId, bookingId, kind, tag, runAt, JSON.stringify(payload));
}

export function notifyJob(db: D1Database, hostId: string, bookingId: string | null, p: NotifyPayload, runAt: number, tag = "notice"): D1PreparedStatement {
  return job(db, hostId, bookingId, "notify", tag, runAt, p);
}

export function calendarJob(db: D1Database, hostId: string, bookingId: string | null, p: CalendarPayload, runAt: number): D1PreparedStatement {
  return job(db, hostId, bookingId, "calendar", "calendar", runAt, p);
}

/** Reminders and the follow-up of a confirmed booking; reminders already due are skipped. */
export function reminderJobs(db: D1Database, hostId: string, et: StoredEventType, b: StoredBooking, now: number): D1PreparedStatement[] {
  const out: D1PreparedStatement[] = [];
  for (const r of et.config.reminders) {
    const runAt = b.start - r.before * MINUTE;
    if (runAt > now) out.push(notifyJob(db, hostId, b.id, { template: "reminder", to: r.to, start: b.start, extra: { before: r.before } }, runAt, "reminder"));
  }
  if (et.config.followup) {
    out.push(notifyJob(db, hostId, b.id, { template: "followup", to: "invitee", start: b.start }, b.end + et.config.followup.after * MINUTE, "followup"));
  }
  return out;
}

export function clearReminders(db: D1Database, bookingId: string): D1PreparedStatement {
  return db.prepare("DELETE FROM jobs WHERE booking_id = ? AND done_at IS NULL AND tag IN ('reminder', 'followup')").bind(bookingId);
}

export interface Hook {
  id: string;
  events: string[];
}

/** One delivery per webhook that wants this event; the body is fixed now and signed when sent. */
export function webhookJobs(db: D1Database, hooks: Hook[], hostId: string, bookingId: string, type: string, booking: unknown, now: number): D1PreparedStatement[] {
  const body = JSON.stringify({ type, at: new Date(now).toISOString(), booking });
  return hooks.filter((h) => h.events.includes(type)).map((h) => job(db, hostId, bookingId, "webhook", "webhook", now, { webhookId: h.id, type, body } satisfies WebhookPayload));
}

export async function hooksOf(db: D1Database, hostId: string): Promise<Hook[]> {
  const { results } = await db.prepare("SELECT id, events FROM webhooks WHERE host_id = ?").bind(hostId).all<{ id: string; events: string }>();
  return results.map((r) => ({ id: r.id, events: JSON.parse(r.events) }));
}
