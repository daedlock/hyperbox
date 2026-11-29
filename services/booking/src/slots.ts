// The slots answer of API.md, shared by the public page and the desktop app ("Share times").

import { days, slots, wallInstant } from "./availability.ts";
import type { Interval, Slot, SlotQuery } from "./availability.ts";
import { calendarBusy } from "./busy.ts";
import { heldBookings, scheduleById } from "./db.ts";
import type { StoredBooking, StoredEventType } from "./db.ts";
import type { Ctx } from "./env.ts";
import { target } from "./events.ts";
import { gone, invalid } from "./http.ts";
import { addDays, dateKey, DAY, daysBetween, MINUTE } from "./time.ts";
import { date, int, zone } from "./validate.ts";
import { isoTime } from "./views.ts";

export interface SlotsParams {
  from: string;
  to: string;
  tz: string;
  duration: number | null;
}

export function slotsParams(url: URL): SlotsParams {
  const p = url.searchParams;
  const from = date(p.get("from"), "from");
  const to = date(p.get("to"), "to");
  if (to < from) throw invalid("to", "The end must not be before the start.");
  if (daysBetween(from, to) > 41) throw invalid("to", "Ask for at most 42 days.");
  const d = p.get("duration");
  return { from, to, tz: zone(p.get("tz"), "tz"), duration: d === null || d === "" ? null : int(Number(d), "duration", 5, 720) };
}

/** A query for one event type with the host's bookings around `range` (whole weeks, for limits). */
export async function slotQuery(c: Ctx, et: StoredEventType, duration: number, range: Interval, exclude: string | null): Promise<SlotQuery> {
  const [schedule, bookings] = await Promise.all([
    et.config.fixedSlots ? null : scheduleById(c.env.DB, c.host.id, et.config.scheduleId),
    heldBookings(c.env.DB, c.host.id, range.start - 8 * DAY, range.end + 8 * DAY),
  ]);
  if (!schedule && !et.config.fixedSlots) throw gone();
  return {
    eventTypeId: et.id,
    config: et.config,
    schedule,
    zone: schedule?.timezone ?? c.host.timezone,
    duration,
    now: c.now,
    busy: [],
    bookings,
    exclude,
  };
}

/** Where a search for the next free time stops: the horizon, or a year. */
function searchEnd(q: SlotQuery, from: number): number {
  const c = q.config;
  if (c.fixedSlots) return Math.max(...c.fixedSlots) + 1;
  const h = c.horizon;
  if (h.kind === "rolling") return wallInstant(addDays(dateKey(q.now, q.zone), h.days), 0, q.zone);
  if (h.kind === "range") return wallInstant(addDays(h.end, 1), 0, q.zone);
  return from + 365 * DAY;
}

const WINDOW = 60 * DAY;

export async function slotsAnswer(c: Ctx, et: StoredEventType, p: SlotsParams, moving: StoredBooking | null) {
  const duration = moving ? (moving.end - moving.start) / MINUTE : (p.duration ?? et.config.defaultDuration);
  if (!moving && !et.config.durations.includes(duration)) throw invalid("duration", "Pick one of the lengths.");
  const start = wallInstant(p.from, 0, p.tz);
  const end = wallInstant(addDays(p.to, 1), 0, p.tz);
  // The first window's own reads go in the same round as the target check.
  const [hasTarget, first] = await Promise.all([target(c), slotQuery(c, et, duration, { start, end: end + WINDOW }, moving?.id ?? null)]);
  // Without a calendar to add bookings to, booking pauses: no times.
  if (!hasTarget) {
    const dates: string[] = [];
    for (let d = p.from; d <= p.to; d = addDays(d, 1)) dates.push(d);
    return { timezone: p.tz, days: dates.map((date) => ({ date, slots: [] })), next: null };
  }
  const margin = (et.config.bufferBefore + et.config.bufferAfter + duration) * MINUTE;
  const seats = et.config.seats > 1 && et.config.showSeatsLeft;
  const view = (s: Slot) => (seats ? { start: isoTime(s.start), seatsLeft: s.seatsLeft } : { start: isoTime(s.start) });

  // A window is read from the calendars only when it has times the schedule offers.
  const query = async (from: number, to: number, read?: SlotQuery) => {
    const q = read ?? (await slotQuery(c, et, duration, { start: from, end: to }, moving?.id ?? null));
    if (slots(q, from, to).length > 0) q.busy = (await calendarBusy(c, { start: from - margin, end: to + margin }, "page")).busy;
    return q;
  };
  // One read covers the asked days and a window after them for `next`.
  let windowEnd = end + WINDOW;
  const q = await query(start, windowEnd, first);
  const stop = searchEnd(q, end);
  const out = days(q, p.from, p.to, p.tz).map((d) => ({ date: d.date, slots: d.slots.map(view) }));
  let next = slots(q, end, Math.min(windowEnd, stop))[0] ?? null;
  for (let cursor = windowEnd; !next && cursor < stop; cursor = windowEnd) {
    windowEnd = Math.min(cursor + WINDOW, stop);
    next = slots(await query(cursor, windowEnd), cursor, windowEnd)[0] ?? null;
  }
  return { timezone: p.tz, days: out, next: next ? dateKey(next.start, p.tz) : null };
}
