// The slot engine: which start times an event type offers. Pure: the caller loads the
// schedule, the busy blocks of the calendars and the host's own bookings.
//
// Candidates come from the schedule's wall clock (weekly hours, or the date's override) in
// the schedule's zone, so a DST change never moves "09:00". Each candidate then passes the
// rules: notice, horizon, limits per day and week, seats, and busy time with buffers.

import type { EventTypeConfig, Range, Schedule } from "./model.ts";
import { addDays, dateKey, DAY, MINUTE, offset, parseDate, weekday, weekStart, zonedToUtc } from "./time.ts";

export interface Interval {
  start: number;
  end: number;
}

/** A calendar busy block; bookingId is set when the event carries the service's marker. */
export interface Busy extends Interval {
  bookingId?: string;
}

/** One of the host's confirmed or pending bookings. */
export interface Held extends Interval {
  id: string;
  eventTypeId: string;
}

export interface Slot {
  start: number;
  /** Seats still free at this time (1 for one-on-one). */
  seatsLeft: number;
}

export interface SlotQuery {
  eventTypeId: string;
  config: EventTypeConfig;
  /** Null for one-off meetings: their times are config.fixedSlots. */
  schedule: Schedule | null;
  /** The zone that counts days and weeks for limits and the horizon (the schedule's). */
  zone: string;
  duration: number;
  now: number;
  /** Busy blocks from the host's calendars. */
  busy: Busy[];
  bookings: Held[];
  /** A booking being rescheduled: it neither blocks nor counts. */
  exclude?: string | null;
}

/**
 * The first instant at or after a wall time. A time inside a DST gap does not exist, so the
 * range edge moves to the moment the clocks jump.
 */
export function wallInstant(date: string, minute: number, tz: string): number {
  // Minute steps find a DST jump exactly; a zone that skipped a whole day (Pacific/Apia,
  // 2011-12-30) needs the wider steps after.
  for (let m = minute; m <= minute + 2 * 1440; m += m - minute < 180 ? 1 : 15) {
    const t = zonedToUtc(date, m, tz);
    if (t !== null) return t;
  }
  throw new RangeError(`no instant near ${date} ${minute} in ${tz}`);
}

/**
 * Like zonedToUtc, but a time in a DST gap moves forward by the gap (RFC 5545 3.3.5), so a
 * recurring 02:30 event on the spring-forward day happens at 03:30.
 */
export function wallInstantShifted(date: string, minute: number, tz: string): number {
  const t = zonedToUtc(date, minute, tz);
  if (t !== null) return t;
  const [y, m, d] = parseDate(date);
  const asUtc = Date.UTC(y, m - 1, d, 0, minute);
  return asUtc - offset(asUtc - DAY, tz);
}

function hoursOn(schedule: Schedule, date: string): Range[] {
  return schedule.overrides[date] ?? schedule.weekly[weekday(date)] ?? [];
}

function scheduleCandidates(schedule: Schedule, config: EventTypeConfig, duration: number, from: number, to: number): number[] {
  const tz = schedule.timezone;
  const inc = config.increment;
  const out: number[] = [];
  const last = dateKey(to - 1, tz);
  for (let date = dateKey(from, tz); date <= last; date = addDays(date, 1)) {
    for (const [a, b] of hoursOn(schedule, date)) {
      const rangeEnd = wallInstant(date, b, tz);
      for (let m = Math.ceil(a / inc) * inc; m < b; m += inc) {
        const s = zonedToUtc(date, m, tz);
        if (s === null) continue;
        if (s + duration * MINUTE > rangeEnd) break;
        if (s >= from && s < to) out.push(s);
      }
    }
  }
  return [...new Set(out)].sort((x, y) => x - y);
}

/** Sorted, disjoint union of the blocks. */
export function merge(blocks: Interval[]): Interval[] {
  const sorted = blocks.filter((b) => b.end > b.start).sort((a, b) => a.start - b.start);
  const out: Interval[] = [];
  for (const b of sorted) {
    const top = out[out.length - 1];
    if (top && b.start <= top.end) top.end = Math.max(top.end, b.end);
    else out.push({ start: b.start, end: b.end });
  }
  return out;
}

/** True when [a, b) meets a block of the sorted disjoint list. */
function hits(merged: Interval[], a: number, b: number): boolean {
  let lo = 0;
  let hi = merged.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (merged[mid].end <= a) lo = mid + 1;
    else hi = mid;
  }
  return lo < merged.length && merged[lo].start < b;
}

/**
 * The calendar blocks without the service's own events: those are the bookings, which the
 * engine counts itself (a group time takes more seats; a rescheduled booking moves). A block
 * is one of them when it carries the marker, or, from a FreeBusy answer that has no ids, when
 * it is exactly a booking's time. A merged block that only contains one stays: it blocks,
 * because a double booking is worse than a missed time.
 */
function foreignBusy(busy: Busy[], bookings: Held[]): Interval[] {
  const ids = new Set(bookings.map((b) => b.id));
  const spans = new Set(bookings.map((b) => `${b.start}/${b.end}`));
  return merge(busy.filter((b) => !(b.bookingId ? ids.has(b.bookingId) : spans.has(`${b.start}/${b.end}`))));
}

interface Prepared {
  q: SlotQuery;
  calendar: Interval[];
  own: Held[];
  sameType: Held[];
  perDay: Map<string, number>;
  perWeek: Map<string, number>;
  today: string;
}

function prepare(q: SlotQuery): Prepared {
  const own = q.bookings.filter((b) => b.id !== q.exclude);
  const calendar = foreignBusy(q.busy, q.bookings);
  const sameType = own.filter((b) => b.eventTypeId === q.eventTypeId);
  const group = q.config.seats > 1;
  const perDay = new Map<string, number>();
  const perWeek = new Map<string, number>();
  // A group time is one meeting however many seats it holds.
  const counted = group ? [...new Map(sameType.map((b) => [b.start, b])).values()] : sameType;
  for (const b of counted) {
    const day = dateKey(b.start, q.zone);
    perDay.set(day, (perDay.get(day) ?? 0) + 1);
    const week = weekStart(day);
    perWeek.set(week, (perWeek.get(week) ?? 0) + 1);
  }
  return { q, calendar, own, sameType, perDay, perWeek, today: dateKey(q.now, q.zone) };
}

function inHorizon(p: Prepared, day: string): boolean {
  const h = p.q.config.horizon;
  if (h.kind === "rolling") return day < addDays(p.today, h.days);
  if (h.kind === "range") return day >= h.start && day <= h.end;
  return true;
}

function check(p: Prepared, s: number): Slot | null {
  const { q } = p;
  const c = q.config;
  const fixed = c.fixedSlots !== null;
  if (s < q.now + c.minNotice * MINUTE) return null;
  const day = dateKey(s, q.zone);
  if (!fixed && !inHorizon(p, day)) return null;

  const group = c.seats > 1;
  const sameStart = group ? p.sameType.filter((b) => b.start === s) : [];
  const seatsLeft = group ? c.seats - sameStart.length : 1;
  if (seatsLeft <= 0) return null;

  // Joining a group time that exists adds no meeting, so the limits do not apply to it.
  if (sameStart.length === 0) {
    if (c.maxPerDay !== null && (p.perDay.get(day) ?? 0) >= c.maxPerDay) return null;
    if (c.maxPerWeek !== null && (p.perWeek.get(weekStart(day)) ?? 0) >= c.maxPerWeek) return null;
  }

  const a = s - c.bufferBefore * MINUTE;
  const b = s + q.duration * MINUTE + c.bufferAfter * MINUTE;
  if (hits(p.calendar, a, b)) return null;
  for (const o of p.own) {
    if (sameStart.includes(o)) continue;
    if (o.start < b && o.end > a) return null;
  }
  return { start: s, seatsLeft };
}

function candidates(q: SlotQuery, from: number, to: number): number[] {
  if (q.config.fixedSlots !== null) return [...new Set(q.config.fixedSlots)].filter((s) => s >= from && s < to).sort((x, y) => x - y);
  if (!q.schedule) return [];
  return scheduleCandidates(q.schedule, q.config, q.duration, from, to);
}

/** Every free slot that starts in [from, to). */
export function slots(q: SlotQuery, from: number, to: number): Slot[] {
  if (to <= from) return [];
  const p = prepare(q);
  const out: Slot[] = [];
  for (const s of candidates(q, from, to)) {
    const slot = check(p, s);
    if (slot) out.push(slot);
  }
  return out;
}

/** The slot at exactly this start, or null when the time is not offered or not free. */
export function slotAt(q: SlotQuery, start: number): Slot | null {
  return slots(q, start, start + 1)[0] ?? null;
}

export interface Day {
  date: string;
  slots: Slot[];
}

/** The days from..to (dates in tz, inclusive), each with its free slots. */
export function days(q: SlotQuery, from: string, to: string, tz: string): Day[] {
  const start = wallInstant(from, 0, tz);
  const end = wallInstant(addDays(to, 1), 0, tz);
  const byDate = new Map<string, Slot[]>();
  for (let d = from; d <= to; d = addDays(d, 1)) byDate.set(d, []);
  for (const slot of slots(q, start, end)) byDate.get(dateKey(slot.start, tz))?.push(slot);
  return [...byDate].map(([date, list]) => ({ date, slots: list }));
}

/** For a host's own reschedule: only busy time counts, not hours, notice or limits. */
export function isFree(q: SlotQuery, start: number, end: number): boolean {
  const p = prepare(q);
  if (hits(p.calendar, start, end)) return false;
  return !p.own.some((o) => o.start < end && o.end > start);
}
