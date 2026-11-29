// The calendar events the service writes for bookings. A one-on-one booking has its own
// event; the seats of a group time share one event whose attendees are all its invitees.

import { connectionById, markConnectionError, markConnectionOk, openConnection } from "./busy.ts";
import { CalendarError } from "./calendars/types.ts";
import type { EventDraft, EventRef } from "./calendars/types.ts";
import type { CalendarRow, ConnectionRow, StoredBooking, StoredEventType } from "./db.ts";
import type { Ctx } from "./env.ts";
import { randomId } from "./ids.ts";
import type { Location } from "./model.ts";
import { locationLabel, manageUrl } from "./views.ts";

export interface Target {
  calendar: CalendarRow;
  connection: ConnectionRow;
}

/** The calendar that takes new bookings; null while the host has none (booking pauses). */
export async function target(c: Ctx): Promise<Target | null> {
  // Both rows in one round: the connection is found through the target calendar.
  const [calendar, connection] = await Promise.all([
    c.env.DB.prepare("SELECT * FROM calendars WHERE host_id = ? AND target = 1").bind(c.host.id).first<CalendarRow>(),
    c.env.DB.prepare("SELECT * FROM connections WHERE host_id = ? AND id = (SELECT connection_id FROM calendars WHERE host_id = ? AND target = 1)")
      .bind(c.host.id, c.host.id)
      .first<ConnectionRow>(),
  ]);
  return calendar && connection ? { calendar, connection } : null;
}

/** The place as far as it is known before the event exists (a Meet link comes from Google). */
export function placeFor(l: Location | null): string {
  if (!l) return "";
  if (l.kind === "jitsi") return `https://meet.jit.si/hyperbox-${randomId(12).replace(/[-_]/g, "x")}`;
  if (l.kind === "meet") return "";
  return l.value ?? "";
}

/** Increases with time, so a CalDAV client sees each rewrite as newer. */
const sequence = (now: number) => Math.floor((now - Date.UTC(2026, 0)) / 1000);

function answerLines(et: StoredEventType, b: StoredBooking): string[] {
  return et.config.questions
    .filter((q) => b.answers[q.id] !== undefined)
    .map((q) => {
      const a = b.answers[q.id];
      return `${q.label}: ${Array.isArray(a) ? a.join(", ") : a}`;
    });
}

function draftFor(c: Ctx, et: StoredEventType, seats: StoredBooking[], place: string, meet: boolean, isNew: boolean): EventDraft {
  const first = seats[0];
  const group = et.config.seats > 1;
  const lines: string[] = [];
  if (group) {
    lines.push(`${et.title}: ${seats.length} booked with Hyperbox.`);
  } else {
    lines.push(`${et.title}, booked with Hyperbox.`, "", `Invitee: ${first.name} <${first.email}>`);
    if (first.guests.length) lines.push(`Guests: ${first.guests.join(", ")}`);
    if (place && first.location && first.location.kind !== "meet") lines.push(`Where: ${place}`);
    const answers = answerLines(et, first);
    if (answers.length) lines.push("", ...answers);
    lines.push("", `Change or cancel: ${manageUrl(c.env, first.token)}`);
  }
  return {
    bookingId: first.id,
    summary: group ? et.title : `${et.title}: ${first.name}`,
    description: lines.join("\n"),
    start: first.start,
    end: first.end,
    location: meet ? "" : place || (first.location ? locationLabel(first.location, c.host.name) : ""),
    organizer: { name: c.host.name, email: c.host.email },
    attendees: seats.flatMap((s) => [{ name: s.name, email: s.email }, ...s.guests.map((g) => ({ name: g, email: g }))]),
    meet,
    sequence: isNew ? 0 : sequence(c.now),
  };
}

const wantsMeet = (b: StoredBooking, connection: ConnectionRow) => b.location?.kind === "meet" && connection.kind === "google";

/** Runs a calendar call and records the connection's health from its result. */
async function guarded<T>(c: Ctx, connection: ConnectionRow, call: () => Promise<T>): Promise<T> {
  let out: T;
  try {
    out = await call();
  } catch (e) {
    await markConnectionError(c, connection, e);
    throw e;
  }
  await markConnectionOk(c, connection);
  return out;
}

async function connectionOf(c: Ctx, ref: EventRef): Promise<ConnectionRow> {
  const row = await connectionById(c, ref.connectionId);
  if (!row) throw new CalendarError("rejected", "The calendar of this booking was removed.");
  return row;
}

export interface WrittenEvent {
  ref: EventRef;
  place: string;
}

/** Writes a new one-on-one event on the target calendar. */
export async function createEvent(c: Ctx, t: Target, et: StoredEventType, b: StoredBooking): Promise<WrittenEvent> {
  const meet = wantsMeet(b, t.connection);
  return guarded(c, t.connection, async () => {
    const client = await openConnection(c, t.connection);
    const w = await client.create(t.calendar.remote_id, draftFor(c, et, [b], b.place, meet, true));
    return {
      ref: { connectionId: t.connection.id, calendarId: t.calendar.remote_id, eventId: w.eventId },
      place: meet ? (w.meetLink ?? "") : b.place,
    };
  });
}

/** Moves or rewrites a one-on-one event in place; the place (a Meet link) stays. */
export async function updateEvent(c: Ctx, et: StoredEventType, b: StoredBooking, ref: EventRef): Promise<void> {
  const connection = await connectionOf(c, ref);
  await guarded(c, connection, async () => {
    const client = await openConnection(c, connection);
    await client.update(ref.calendarId, ref.eventId, draftFor(c, et, [b], b.place, false, false));
  });
}

export async function removeEvent(c: Ctx, ref: EventRef): Promise<void> {
  const connection = await connectionOf(c, ref);
  await guarded(c, connection, async () => (await openConnection(c, connection)).remove(ref.calendarId, ref.eventId));
}

/**
 * Makes a group time's shared event match its confirmed seats: creates it for the first seat,
 * rewrites its attendees after a change, removes it when no seat is left. `known` is the
 * event of the group when no seat holds its ref any more.
 */
export async function syncGroup(c: Ctx, t: Target | null, et: StoredEventType, seats: StoredBooking[], known: EventRef | null): Promise<WrittenEvent | null> {
  const ref = seats.find((s) => s.eventRef)?.eventRef ?? known;
  if (seats.length === 0) {
    if (ref) await removeEvent(c, ref);
    return null;
  }
  const place = seats.find((s) => s.eventRef && s.place)?.place ?? seats[0].place;
  if (ref) {
    const connection = await connectionOf(c, ref);
    await guarded(c, connection, async () => {
      const client = await openConnection(c, connection);
      await client.update(ref.calendarId, ref.eventId, draftFor(c, et, seats, place, false, false));
    });
    return { ref, place };
  }
  if (!t) throw new CalendarError("rejected", "No calendar takes bookings.");
  const meet = wantsMeet(seats[0], t.connection);
  return guarded(c, t.connection, async () => {
    const client = await openConnection(c, t.connection);
    const w = await client.create(t.calendar.remote_id, draftFor(c, et, seats, place, meet, true));
    return { ref: { connectionId: t.connection.id, calendarId: t.calendar.remote_id, eventId: w.eventId }, place: meet ? (w.meetLink ?? "") : place };
  });
}
