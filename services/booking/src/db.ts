// D1 rows, their mapping to model.ts shapes, and the reads that many routes share.

import type { Held } from "./availability.ts";
import type { EventRef } from "./calendars/types.ts";
import type { Booking, BookingStatus, EventType, Location, Schedule } from "./model.ts";

export interface HostRow {
  id: string;
  slug: string;
  name: string;
  email: string;
  timezone: string;
  welcome: string;
  avatar_url: string | null;
  brand_color: string | null;
  notify_email: number;
  locale: string;
  api_key_hash: string;
  created_at: number;
  /** Set while the host's mail is stopped (src/email/guard.ts). */
  mail_suspended_at: number | null;
  mail_suspended_reason: string | null;
}

export interface EventTypeRow {
  host_id: string;
  id: string;
  slug: string;
  title: string;
  description: string;
  secret: number;
  active: number;
  kind: "standard" | "one_off";
  config: string;
  position: number;
  deleted: number;
}

export interface BookingRow {
  id: string;
  token: string;
  host_id: string;
  event_type_id: string;
  start: number;
  end: number;
  status: BookingStatus;
  name: string;
  email: string;
  guests: string;
  answers: string;
  timezone: string;
  location: string | null;
  place: string;
  no_show: number;
  host_note: string;
  cancel_reason: string;
  canceled_by: "host" | "invitee" | null;
  rescheduled_from: string | null;
  created_at: number;
  event_ref: string | null;
  ics_uid: string;
}

export interface ConnectionRow {
  host_id: string;
  id: string;
  kind: "google" | "caldav";
  account: string;
  secret: string;
  status: "ok" | "error";
  error: string | null;
  updated_at: number;
}

export interface CalendarRow {
  host_id: string;
  connection_id: string;
  remote_id: string;
  name: string;
  check_busy: number;
  target: number;
}

export interface ScheduleRow {
  host_id: string;
  id: string;
  name: string;
  timezone: string;
  weekly: string;
  overrides: string;
}

export interface StoredEventType extends EventType {
  deleted: boolean;
}

export interface StoredBooking extends Booking {
  token: string;
  hostId: string;
  eventRef: EventRef | null;
  /** The UID of its .ics file: an update keeps it, so the invitee's calendar has one event. */
  icsUid: string;
}

export function toEventType(r: EventTypeRow): StoredEventType {
  return {
    id: r.id,
    slug: r.slug,
    title: r.title,
    description: r.description,
    secret: r.secret === 1,
    active: r.active === 1,
    kind: r.kind,
    config: JSON.parse(r.config),
    position: r.position,
    deleted: r.deleted === 1,
  };
}

export function toSchedule(r: ScheduleRow): Schedule {
  return { id: r.id, name: r.name, timezone: r.timezone, weekly: JSON.parse(r.weekly), overrides: JSON.parse(r.overrides) };
}

export function toBooking(r: BookingRow): StoredBooking {
  return {
    id: r.id,
    token: r.token,
    hostId: r.host_id,
    eventTypeId: r.event_type_id,
    start: r.start,
    end: r.end,
    status: r.status,
    name: r.name,
    email: r.email,
    guests: JSON.parse(r.guests),
    answers: JSON.parse(r.answers),
    timezone: r.timezone,
    location: r.location ? (JSON.parse(r.location) as Location) : null,
    place: r.place,
    noShow: r.no_show === 1,
    hostNote: r.host_note,
    cancelReason: r.cancel_reason,
    canceledBy: r.canceled_by,
    rescheduledFrom: r.rescheduled_from,
    createdAt: r.created_at,
    eventRef: r.event_ref ? (JSON.parse(r.event_ref) as EventRef) : null,
    icsUid: r.ics_uid,
  };
}

function bookingRow(b: StoredBooking): BookingRow {
  return {
    id: b.id,
    token: b.token,
    host_id: b.hostId,
    event_type_id: b.eventTypeId,
    start: b.start,
    end: b.end,
    status: b.status,
    name: b.name,
    email: b.email,
    guests: JSON.stringify(b.guests),
    answers: JSON.stringify(b.answers),
    timezone: b.timezone,
    location: b.location ? JSON.stringify(b.location) : null,
    place: b.place,
    no_show: b.noShow ? 1 : 0,
    host_note: b.hostNote,
    cancel_reason: b.cancelReason,
    canceled_by: b.canceledBy,
    rescheduled_from: b.rescheduledFrom,
    created_at: b.createdAt,
    event_ref: b.eventRef ? JSON.stringify(b.eventRef) : null,
    ics_uid: b.icsUid,
  };
}

const BOOKING_COLUMNS: (keyof BookingRow)[] = [
  "id", "token", "host_id", "event_type_id", "start", "end", "status", "name", "email", "guests", "answers", "timezone",
  "location", "place", "no_show", "host_note", "cancel_reason", "canceled_by", "rescheduled_from", "created_at", "event_ref",
  "ics_uid",
];

export function insertBooking(db: D1Database, b: StoredBooking): D1PreparedStatement {
  const row = bookingRow(b);
  return db
    .prepare(`INSERT INTO bookings (${BOOKING_COLUMNS.join(", ")}) VALUES (${BOOKING_COLUMNS.map(() => "?").join(", ")})`)
    .bind(...BOOKING_COLUMNS.map((k) => row[k]));
}

/** Rewrites every column of a booking except its ids. */
export function updateBooking(db: D1Database, b: StoredBooking): D1PreparedStatement {
  const row = bookingRow(b);
  const cols = BOOKING_COLUMNS.filter((k) => k !== "id" && k !== "token" && k !== "host_id");
  return db.prepare(`UPDATE bookings SET ${cols.map((k) => `${k} = ?`).join(", ")} WHERE id = ?`).bind(...cols.map((k) => row[k]), b.id);
}

/** The event type by the host's slug, so it can be read in the same round as the host. */
export async function eventTypeByHostSlug(db: D1Database, hostSlug: string, slug: string): Promise<StoredEventType | null> {
  const r = await db
    .prepare("SELECT e.* FROM event_types e JOIN hosts h ON h.id = e.host_id WHERE h.slug = ? AND e.slug = ? AND e.deleted = 0")
    .bind(hostSlug, slug)
    .first<EventTypeRow>();
  return r ? toEventType(r) : null;
}

export async function hostBySlug(db: D1Database, slug: string): Promise<HostRow | null> {
  return db.prepare("SELECT * FROM hosts WHERE slug = ?").bind(slug).first<HostRow>();
}

export async function hostById(db: D1Database, id: string): Promise<HostRow | null> {
  return db.prepare("SELECT * FROM hosts WHERE id = ?").bind(id).first<HostRow>();
}

export async function eventTypeBySlug(db: D1Database, hostId: string, slug: string): Promise<StoredEventType | null> {
  const r = await db.prepare("SELECT * FROM event_types WHERE host_id = ? AND slug = ? AND deleted = 0").bind(hostId, slug).first<EventTypeRow>();
  return r ? toEventType(r) : null;
}

/** Deleted ones too: bookings keep their event type's title and rules. */
export async function eventTypeById(db: D1Database, hostId: string, id: string): Promise<StoredEventType | null> {
  const r = await db.prepare("SELECT * FROM event_types WHERE host_id = ? AND id = ?").bind(hostId, id).first<EventTypeRow>();
  return r ? toEventType(r) : null;
}

export async function scheduleById(db: D1Database, hostId: string, id: string): Promise<Schedule | null> {
  const r = await db.prepare("SELECT * FROM schedules WHERE host_id = ? AND id = ?").bind(hostId, id).first<ScheduleRow>();
  return r ? toSchedule(r) : null;
}

export async function bookingByToken(db: D1Database, token: string): Promise<StoredBooking | null> {
  const r = await db.prepare("SELECT * FROM bookings WHERE token = ?").bind(token).first<BookingRow>();
  return r ? toBooking(r) : null;
}

export async function bookingById(db: D1Database, hostId: string, id: string): Promise<StoredBooking | null> {
  const r = await db.prepare("SELECT * FROM bookings WHERE host_id = ? AND id = ?").bind(hostId, id).first<BookingRow>();
  return r ? toBooking(r) : null;
}

/** The host's confirmed and pending bookings that overlap [from, to). */
export async function heldBookings(db: D1Database, hostId: string, from: number, to: number): Promise<Held[]> {
  const { results } = await db
    .prepare("SELECT id, event_type_id, start, end FROM bookings WHERE host_id = ? AND status IN ('confirmed', 'pending') AND start < ? AND end > ?")
    .bind(hostId, to, from)
    .all<{ id: string; event_type_id: string; start: number; end: number }>();
  return results.map((r) => ({ id: r.id, eventTypeId: r.event_type_id, start: r.start, end: r.end }));
}

/** Confirmed seats of one group time, oldest first. */
export async function groupBookings(db: D1Database, hostId: string, eventTypeId: string, start: number): Promise<StoredBooking[]> {
  const { results } = await db
    .prepare("SELECT * FROM bookings WHERE host_id = ? AND event_type_id = ? AND start = ? AND status = 'confirmed' ORDER BY created_at, id")
    .bind(hostId, eventTypeId, start)
    .all<BookingRow>();
  return results.map(toBooking);
}

export function addChange(db: D1Database, hostId: string, type: string, bookingId: string | null, at: number): D1PreparedStatement {
  return db.prepare("INSERT INTO changes (host_id, type, booking_id, at) VALUES (?, ?, ?, ?)").bind(hostId, type, bookingId, at);
}
