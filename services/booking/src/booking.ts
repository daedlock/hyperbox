// Every change to a host's bookings. These run inside the host's HostLock, one at a time, so
// the live check of the calendars and the writes that follow see no other booking between
// them: the rule "never a double booking" rests on that.

import { isFree, slotAt } from "./availability.ts";
import { calendarBusy } from "./busy.ts";
import { CalendarError } from "./calendars/types.ts";
import type { EventRef } from "./calendars/types.ts";
import { addChange, bookingById, eventTypeById, eventTypeBySlug, groupBookings, hostById, insertBooking, updateBooking } from "./db.ts";
import type { HostRow, StoredBooking, StoredEventType } from "./db.ts";
import type { Ctx, Env } from "./env.ts";
import { createEvent, placeFor, removeEvent, syncGroup, target, updateEvent } from "./events.ts";
import type { Target, WrittenEvent } from "./events.ts";
import { gone, HttpError, invalid, notFound, taken, tooLate, unreachable } from "./http.ts";
import type { ErrorBody } from "./http.ts";
import { randomId } from "./ids.ts";
import { calendarJob, clearReminders, hooksOf, notifyJob, reminderJobs, webhookJobs } from "./jobs.ts";
import type { Extra, Template } from "./jobs.ts";
import { slotQuery } from "./slots.ts";
import { MINUTE } from "./time.ts";
import { answers as checkAnswers, chosenLocation, guests as checkGuests } from "./validate.ts";
import type { BookingInput } from "./validate.ts";
import { bookingHostView, canCancel, canReschedule, isoTime, noticeText } from "./views.ts";

export type LockOp =
  | { op: "book"; input: BookingInput }
  | { op: "reschedule"; bookingId: string; start: number; timezone: string | null; by: "invitee" | "host" }
  | { op: "cancel"; bookingId: string; reason: string; by: "invitee" | "host" }
  | { op: "approve"; bookingId: string }
  | { op: "decline"; bookingId: string; message: string }
  | { op: "syncGroup"; eventTypeId: string; start: number; ref: EventRef | null };

export type Outcome = { ok: true; bookingId: string | null } | { ok: false; status: number; error: ErrorBody };

export async function perform(env: Env, hostId: string, op: LockOp): Promise<Outcome> {
  const host = await hostById(env.DB, hostId);
  if (!host) return { ok: false, status: 404, error: notFound().body() };
  const c: Ctx = { env, host, now: Date.now() };
  try {
    return { ok: true, bookingId: await dispatch(c, op) };
  } catch (e) {
    if (e instanceof HttpError) return { ok: false, status: e.status, error: e.body() };
    throw e;
  }
}

function dispatch(c: Ctx, op: LockOp): Promise<string | null> {
  switch (op.op) {
    case "book":
      return book(c, op.input);
    case "reschedule":
      return reschedule(c, op.bookingId, op.start, op.timezone, op.by);
    case "cancel":
      return cancel(c, op.bookingId, op.reason, op.by);
    case "approve":
      return approve(c, op.bookingId);
    case "decline":
      return decline(c, op.bookingId, op.message);
    case "syncGroup":
      return retryGroup(c, op.eventTypeId, op.start, op.ref);
  }
}

// ---- Shared steps ----

function notice(c: Ctx, b: StoredBooking, template: Template, to: "invitee" | "host", extra: Extra = {}): D1PreparedStatement {
  return notifyJob(c.env.DB, c.host.id, b.id, { template, to, extra }, c.now);
}

async function webhooks(c: Ctx, et: StoredEventType, b: StoredBooking, type: string): Promise<D1PreparedStatement[]> {
  return webhookJobs(c.env.DB, await hooksOf(c.env.DB, c.host.id), c.host.id, b.id, type, bookingHostView(c.env, c.host, et, b, c.now), c.now);
}

/** The emails and reminders of a booking that just became confirmed. */
function confirmedJobs(c: Ctx, et: StoredEventType, b: StoredBooking, notifyHost: boolean): D1PreparedStatement[] {
  const out = [notice(c, b, "confirmation", "invitee"), ...reminderJobs(c.env.DB, c.host.id, et, b, c.now)];
  if (notifyHost && et.config.notifyHost) out.push(notice(c, b, "new_booking", "host"));
  return out;
}

/** Writes a confirmed booking's event: its own, or its seat in the group time's shared event. */
async function writeEvent(c: Ctx, t: Target, et: StoredEventType, b: StoredBooking): Promise<WrittenEvent> {
  if (et.config.seats === 1) return createEvent(c, t, et, b);
  const seats = await groupBookings(c.env.DB, c.host.id, et.id, b.start);
  return (await syncGroup(c, t, et, [...seats.filter((s) => s.id !== b.id), b], null)) as WrittenEvent;
}

function refusal(host: HostRow, et: StoredEventType, b: StoredBooking, now: number): HttpError {
  const reach = `Reply to the confirmation email to reach ${host.name}.`;
  if (b.start <= now) return tooLate("This meeting has already started.");
  if (et.config.changeNotice > 0 && b.start - now < et.config.changeNotice * MINUTE) {
    const n = noticeText(et.config.changeNotice);
    return tooLate(`${host.name} asks for ${n}${n.endsWith("s") ? "'" : "'s"} notice. ${reach}`);
  }
  return tooLate(`${host.name} handles changes to this booking. ${reach}`);
}

type NewBooking = Pick<StoredBooking, "start" | "end" | "status" | "name" | "email" | "guests" | "answers" | "timezone" | "location" | "place">;

function newBooking(c: Ctx, et: StoredEventType, fields: NewBooking): StoredBooking {
  const id = randomId();
  return {
    ...fields,
    id,
    token: randomId(24),
    hostId: c.host.id,
    eventTypeId: et.id,
    noShow: false,
    hostNote: "",
    cancelReason: "",
    canceledBy: null,
    rescheduledFrom: null,
    createdAt: c.now,
    eventRef: null,
    icsUid: `${id}@hyperbox-booking`,
  };
}

async function loadBooking(c: Ctx, id: string): Promise<{ b: StoredBooking; et: StoredEventType }> {
  const b = await bookingById(c.env.DB, c.host.id, id);
  const et = b && (await eventTypeById(c.env.DB, c.host.id, b.eventTypeId));
  if (!b || !et) throw notFound("This booking does not exist.");
  return { b, et };
}

// ---- Book ----

async function book(c: Ctx, input: BookingInput): Promise<string> {
  const { env, host, now } = c;
  const et = await eventTypeBySlug(env.DB, host.id, input.eventType);
  if (!et) throw notFound();
  if (input.single) {
    const single = await env.DB.prepare("SELECT event_type_id, used_at FROM single_use WHERE token = ? AND host_id = ?")
      .bind(input.single, host.id)
      .first<{ event_type_id: string; used_at: number | null }>();
    if (!single || single.event_type_id !== et.id) throw notFound();
    if (single.used_at !== null) throw gone(`This link was used. Ask ${host.name} for a new one.`);
  } else if (!et.active) {
    throw gone();
  }
  const cfg = et.config;
  const duration = input.duration ?? cfg.defaultDuration;
  if (!cfg.durations.includes(duration)) throw invalid("duration", "Pick one of the lengths.");
  const location = chosenLocation(cfg.locations, input.location);
  const answers = checkAnswers(cfg.questions, input.answers);
  const guests = checkGuests(input.guests, cfg.allowGuests, cfg.maxGuests, input.email);
  const t = await target(c);
  if (!t) throw unreachable(`${host.name} is not taking bookings right now.`);

  const end = input.start + duration * MINUTE;
  // The service's own bookings first: a time just taken fails without calling any calendar.
  const q = await slotQuery(c, et, duration, { start: input.start, end }, null);
  if (!slotAt(q, input.start)) throw taken();
  const live = await calendarBusy(c, { start: input.start - cfg.bufferBefore * MINUTE, end: end + cfg.bufferAfter * MINUTE }, "live");
  if (!live.failed && !slotAt({ ...q, busy: live.busy }, input.start)) throw taken();

  const b = newBooking(c, et, {
    start: input.start,
    end,
    status: "pending",
    name: input.name,
    email: input.email,
    guests,
    answers,
    timezone: input.timezone,
    location,
    place: placeFor(location),
  });
  // A calendar that cannot be read or written holds the booking for the host to confirm.
  let held = live.failed;
  if (!cfg.requiresApproval && !held) {
    try {
      const w = await writeEvent(c, t, et, { ...b, status: "confirmed" });
      b.status = "confirmed";
      b.eventRef = w.ref;
      b.place = w.place;
    } catch (e) {
      if (!(e instanceof CalendarError)) throw e;
      held = true;
    }
  }

  const db = env.DB;
  const stmts = [insertBooking(db, b), addChange(db, host.id, b.status === "confirmed" ? "created" : "pending", b.id, now)];
  if (input.single) stmts.push(db.prepare("UPDATE single_use SET used_at = ?, booking_id = ? WHERE token = ?").bind(now, b.id, input.single));
  if (et.kind === "one_off") stmts.push(db.prepare("UPDATE event_types SET active = 0 WHERE host_id = ? AND id = ?").bind(host.id, et.id));
  if (b.status === "confirmed") stmts.push(...confirmedJobs(c, et, b, true));
  else stmts.push(notice(c, b, "requested", "invitee"), notice(c, b, held ? "held" : "approval_request", "host"));
  stmts.push(...(await webhooks(c, et, b, b.status === "confirmed" ? "created" : "pending")));
  try {
    await db.batch(stmts);
  } catch (e) {
    if (b.eventRef && cfg.seats === 1) await removeEvent(c, b.eventRef).catch(() => undefined);
    throw e;
  }
  return b.id;
}

// ---- Reschedule ----

async function moveEvent(c: Ctx, et: StoredEventType, old: StoredBooking, b: StoredBooking): Promise<void> {
  if (et.config.seats === 1) {
    if (old.eventRef) await updateEvent(c, et, b, old.eventRef);
    return;
  }
  const t = await target(c);
  const left = (await groupBookings(c.env.DB, c.host.id, et.id, old.start)).filter((s) => s.id !== b.id);
  await syncGroup(c, t, et, left, old.eventRef);
  if (!t) throw new CalendarError("rejected", "No calendar takes bookings.");
  const w = await writeEvent(c, t, et, { ...b, eventRef: null });
  b.eventRef = w.ref;
  b.place = w.place;
}

async function reschedule(c: Ctx, id: string, start: number, timezone: string | null, by: "invitee" | "host"): Promise<string> {
  const { b, et } = await loadBooking(c, id);
  if (b.status === "canceled" || b.status === "declined") throw gone("This booking was canceled.");
  if (by === "invitee" && !canReschedule(b, et, c.now)) throw refusal(c.host, et, b, c.now);
  if (start <= c.now) throw invalid("start", "Pick a time in the future.");
  if (start === b.start) return b.id;
  const duration = (b.end - b.start) / MINUTE;
  const end = start + duration * MINUTE;
  const q = await slotQuery(c, et, duration, { start, end }, b.id);
  // The host moves a booking anywhere free; the invitee only to a time the page offers.
  const free = (busy: typeof q.busy) => (by === "invitee" ? slotAt({ ...q, busy }, start) !== null : isFree({ ...q, busy }, start, end));
  if (!free([])) throw taken();
  const pad = by === "invitee" ? et.config : { bufferBefore: 0, bufferAfter: 0 };
  const live = await calendarBusy(c, { start: start - pad.bufferBefore * MINUTE, end: end + pad.bufferAfter * MINUTE }, "live");
  if (live.failed) throw unreachable("Booking cannot reach the calendar now. Try again in a few minutes.");
  if (!free(live.busy)) throw taken();

  const old = { ...b };
  b.start = start;
  b.end = end;
  if (timezone) b.timezone = timezone;
  b.rescheduledFrom = isoTime(old.start);
  if (b.status === "confirmed") {
    try {
      await moveEvent(c, et, old, b);
    } catch (e) {
      if (e instanceof CalendarError) throw unreachable("Booking cannot reach the calendar now. Try again in a few minutes.");
      throw e;
    }
  }
  const db = c.env.DB;
  const extra: Extra = { oldStart: old.start, by };
  const stmts = [updateBooking(db, b), clearReminders(db, b.id), addChange(db, c.host.id, "rescheduled", b.id, c.now), notice(c, b, "rescheduled", "invitee", extra)];
  if (b.status === "confirmed") stmts.push(...reminderJobs(db, c.host.id, et, b, c.now));
  if (by === "invitee" && et.config.notifyHost) stmts.push(notice(c, b, "rescheduled", "host", extra));
  stmts.push(...(await webhooks(c, et, b, "rescheduled")));
  await db.batch(stmts);
  return b.id;
}

// ---- Cancel, approve, decline ----

async function cancel(c: Ctx, id: string, reason: string, by: "invitee" | "host"): Promise<string> {
  const { b, et } = await loadBooking(c, id);
  if (b.status === "canceled" || b.status === "declined") throw gone("This booking is already canceled.");
  if (by === "invitee" && !canCancel(b, et, c.now)) throw refusal(c.host, et, b, c.now);
  const ref = b.eventRef;
  const wasConfirmed = b.status === "confirmed";
  b.status = "canceled";
  b.canceledBy = by;
  b.cancelReason = reason;
  b.eventRef = null;
  const db = c.env.DB;
  const stmts = [updateBooking(db, b), clearReminders(db, b.id), addChange(db, c.host.id, "canceled", b.id, c.now)];
  if (by === "host") stmts.push(notice(c, b, "canceled", "invitee", { by, message: reason }));
  else if (et.config.notifyHost) stmts.push(notice(c, b, "canceled", "host", { by }));
  stmts.push(...(await webhooks(c, et, b, "canceled")));
  await db.batch(stmts);

  // The booking is canceled whatever the calendar says; a failed removal is retried by the cron.
  if (wasConfirmed) {
    const group = et.config.seats > 1;
    try {
      if (group) await syncGroup(c, await target(c), et, await groupBookings(db, c.host.id, et.id, b.start), ref);
      else if (ref) await removeEvent(c, ref);
    } catch (e) {
      if (!(e instanceof CalendarError)) throw e;
      const retry = group ? { op: "group" as const, eventTypeId: et.id, start: b.start, ref } : ref && { op: "remove" as const, ref };
      if (retry) await calendarJob(db, c.host.id, b.id, retry, c.now + 5 * MINUTE).run();
    }
  }
  return b.id;
}

async function approve(c: Ctx, id: string): Promise<string> {
  const { b, et } = await loadBooking(c, id);
  if (b.status !== "pending") throw invalid("status", "This booking is not waiting for approval.");
  if (b.start <= c.now) throw invalid("start", "This time has passed.");
  const t = await target(c);
  if (!t) throw unreachable("No calendar takes bookings. Pick one in Settings › Booking.");
  try {
    const w = await writeEvent(c, t, et, { ...b, status: "confirmed" });
    b.eventRef = w.ref;
    b.place = w.place;
  } catch (e) {
    if (e instanceof CalendarError) throw unreachable("Booking cannot reach your calendar. Sign in again in Settings › Booking.");
    throw e;
  }
  b.status = "confirmed";
  const db = c.env.DB;
  await db.batch([updateBooking(db, b), addChange(db, c.host.id, "approved", b.id, c.now), ...confirmedJobs(c, et, b, false), ...(await webhooks(c, et, b, "approved"))]);
  return b.id;
}

async function decline(c: Ctx, id: string, message: string): Promise<string> {
  const { b, et } = await loadBooking(c, id);
  if (b.status !== "pending") throw invalid("status", "This booking is not waiting for approval.");
  b.status = "declined";
  b.canceledBy = "host";
  b.cancelReason = message;
  const db = c.env.DB;
  await db.batch([
    updateBooking(db, b),
    addChange(db, c.host.id, "declined", b.id, c.now),
    notice(c, b, "declined", "invitee", { message }),
    ...(await webhooks(c, et, b, "declined")),
  ]);
  return b.id;
}

/** A group event whose update failed earlier: bring it in line with its seats again. */
async function retryGroup(c: Ctx, eventTypeId: string, start: number, ref: EventRef | null): Promise<null> {
  const et = await eventTypeById(c.env.DB, c.host.id, eventTypeId);
  if (!et) return null;
  const seats = await groupBookings(c.env.DB, c.host.id, et.id, start);
  const w = await syncGroup(c, await target(c), et, seats, ref);
  if (w) {
    const stmt = c.env.DB.prepare("UPDATE bookings SET event_ref = ?, place = ? WHERE id = ?");
    await c.env.DB.batch(seats.map((s) => stmt.bind(JSON.stringify(w.ref), w.place, s.id)));
  }
  return null;
}
