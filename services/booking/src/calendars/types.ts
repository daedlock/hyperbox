// The one interface every calendar provider implements.

import type { Busy, Interval } from "../availability.ts";
import type { Person } from "./ics.ts";

export interface CalendarInfo {
  remoteId: string;
  name: string;
  primary: boolean;
  writable: boolean;
}

/** The event the service writes for a booking (or for a group time with all its seats). */
export interface EventDraft {
  bookingId: string;
  summary: string;
  description: string;
  start: number;
  end: number;
  location: string;
  organizer: Person;
  attendees: Person[];
  /** Ask the provider for a video link (Google Meet). */
  meet: boolean;
  sequence: number;
}

/** Where a written event lives: the provider's event id (Google) or the resource href (CalDAV). */
export interface EventRef {
  connectionId: string;
  calendarId: string;
  eventId: string;
}

export interface Written {
  eventId: string;
  meetLink: string | null;
}

export interface CalendarClient {
  /** Proves the credential works; throws CalendarError("auth") when it does not. */
  check(): Promise<void>;
  listCalendars(): Promise<CalendarInfo[]>;
  busy(calendarIds: string[], range: Interval): Promise<Busy[]>;
  create(calendarId: string, draft: EventDraft): Promise<Written>;
  update(calendarId: string, eventId: string, draft: EventDraft): Promise<Written>;
  remove(calendarId: string, eventId: string): Promise<void>;
}

/**
 * auth: the credential is revoked or expired; the host must sign in again.
 * unreachable: network, rate limits or provider errors after one retry.
 * rejected: the provider refused this request (bad calendar id, no write access).
 */
export type CalendarErrorKind = "auth" | "unreachable" | "rejected";

export class CalendarError extends Error {
  kind: CalendarErrorKind;
  /** The credential field the provider refused, when it is not the main one (`readRefreshToken`). */
  field?: string;

  constructor(kind: CalendarErrorKind, message: string) {
    super(message);
    this.kind = kind;
  }
}

/** Answers worth one retry: rate limits and server trouble. 501 is a real answer ("not supported"). */
export function transient(status: number): boolean {
  return status === 429 || status === 500 || status === 502 || status === 503 || status === 504;
}
