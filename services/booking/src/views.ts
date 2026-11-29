// The JSON shapes of API.md, built from stored rows.

import { icsCalendar } from "./calendars/ics.ts";
import type { HostRow, StoredBooking, StoredEventType } from "./db.ts";
import type { Env } from "./env.ts";
import type { BookingStatus, Location, Question } from "./model.ts";
import { icsStamp, MINUTE } from "./time.ts";

export interface HostPublic {
  slug: string;
  name: string;
  avatarUrl: string | null;
  welcome: string;
  timezone: string;
  brandColor: string | null;
  /** For the "Email <host>" link on the no-times and link-off states. */
  email: string;
}

export interface LocationView {
  kind: string;
  label: string;
}

export interface EventTypePublic {
  slug: string;
  title: string;
  description: string;
  durations: number[];
  defaultDuration: number;
  color: number;
  locations: LocationView[];
  questions: Question[];
  allowGuests: boolean;
  maxGuests: number;
  seats: number;
  showSeatsLeft: boolean;
  requiresApproval: boolean;
  kind: "standard" | "one_off";
  /** Days ahead people can book; null when there is no end or the window is a date range. */
  horizonDays: number | null;
}

export interface BookingView {
  token: string;
  status: BookingStatus;
  start: string;
  end: string;
  timezone: string;
  host: { name: string; slug: string; email: string };
  eventType: { title: string; slug: string };
  name: string;
  email: string;
  guests: string[];
  answers: Record<string, string | string[]>;
  location: LocationView | null;
  place: string;
  canCancel: boolean;
  canReschedule: boolean;
  policy: string;
  cancelReason: string;
  canceledBy: "host" | "invitee" | null;
  redirect: string | null;
  confirmationNote: string;
  calendarLinks: { google: string; outlook: string; ics: string };
}

export interface BookingHost extends BookingView {
  id: string;
  eventTypeId: string;
  noShow: boolean;
  hostNote: string;
  createdAt: string;
  rescheduledFrom: string | null;
  canceledBy: "host" | "invitee" | null;
}

export const isoTime = (ms: number) => new Date(ms).toISOString().replace(".000Z", "Z");

const base = (env: Env) => env.PUBLIC_URL.replace(/\/$/, "");
export const hostUrl = (env: Env, slug: string) => `${base(env)}/${slug}`;
export const eventUrl = (env: Env, slug: string, eventSlug: string) => `${base(env)}/${slug}/${eventSlug}`;
export const manageUrl = (env: Env, token: string) => `${base(env)}/booking/${token}`;
export const singleUrl = (env: Env, token: string) => `${base(env)}/s/${token}`;
const icsUrl = (env: Env, token: string) => `${base(env)}/api/public/bookings/${token}/ics`;

export function hostPublic(h: HostRow): HostPublic {
  return { slug: h.slug, name: h.name, avatarUrl: h.avatar_url, welcome: h.welcome, timezone: h.timezone, brandColor: h.brand_color, email: h.email };
}

export function hostView(env: Env, h: HostRow) {
  return {
    id: h.id,
    slug: h.slug,
    name: h.name,
    email: h.email,
    timezone: h.timezone,
    welcome: h.welcome,
    avatarUrl: h.avatar_url,
    brandColor: h.brand_color,
    notifyEmail: h.notify_email === 1,
    url: hostUrl(env, h.slug),
    locale: h.locale,
  };
}

/**
 * What the page shows for a place: never the host's phone number before booking. A phone call
 * names who calls, because "I'll call you" reads both ways on the invitee's page.
 */
export function locationLabel(l: Location, hostName = ""): string {
  const host = hostName.trim().split(/\s+/)[0] || "The host";
  switch (l.kind) {
    case "meet":
      return "Google Meet";
    case "jitsi":
      return "Jitsi Meet";
    case "phone_invitee":
      return `Phone call · ${host} calls you`;
    case "phone_host":
      return `Phone call · you call ${host}`;
    case "address":
    case "text":
      return l.value ?? "";
    case "link":
      return "Web meeting";
    case "ask":
      return "Your choice of place";
  }
}

const locationView = (l: Location, hostName: string): LocationView => ({ kind: l.kind, label: locationLabel(l, hostName) });

export function eventTypePublic(et: StoredEventType, hostName: string): EventTypePublic {
  const c = et.config;
  return {
    slug: et.slug,
    title: et.title,
    description: et.description,
    durations: c.durations,
    defaultDuration: c.defaultDuration,
    color: c.color,
    locations: c.locations.map((l) => locationView(l, hostName)),
    questions: c.questions,
    allowGuests: c.allowGuests,
    maxGuests: c.maxGuests,
    seats: c.seats,
    showSeatsLeft: c.showSeatsLeft,
    requiresApproval: c.requiresApproval,
    kind: et.kind,
    horizonDays: c.horizon.kind === "rolling" ? c.horizon.days : null,
  };
}

export function eventTypeView(env: Env, host: HostRow, et: StoredEventType) {
  const { deleted: _, ...rest } = et;
  return { ...rest, url: eventUrl(env, host.slug, et.slug) };
}

/** "24 hours", "1 day", "90 minutes": the notice in the largest whole unit. */
export function noticeText(minutes: number): string {
  const [n, unit] = minutes % 1440 === 0 ? [minutes / 1440, "day"] : minutes % 60 === 0 ? [minutes / 60, "hour"] : [minutes, "minute"];
  return `${n} ${unit}${n === 1 ? "" : "s"}`;
}

export function policyText(et: StoredEventType): string {
  const n = et.config.changeNotice;
  if (n === 0) return "";
  const text = noticeText(n);
  return `Changes need ${text}${text.endsWith("s") ? "'" : "'s"} notice.`;
}

function open(b: StoredBooking, now: number): boolean {
  return (b.status === "confirmed" || b.status === "pending") && b.start > now;
}

function outsideNotice(b: StoredBooking, et: StoredEventType, now: number): boolean {
  return et.config.changeNotice === 0 || b.start - now >= et.config.changeNotice * MINUTE;
}

export function canCancel(b: StoredBooking, et: StoredEventType, now: number): boolean {
  return open(b, now) && et.config.allowInviteeCancel && outsideNotice(b, et, now);
}

export function canReschedule(b: StoredBooking, et: StoredEventType, now: number): boolean {
  return open(b, now) && et.config.allowInviteeReschedule && et.kind === "standard" && !et.deleted && et.config.fixedSlots === null && outsideNotice(b, et, now);
}

function redirectUrl(et: StoredEventType, b: StoredBooking): string | null {
  const target = et.config.redirectUrl;
  if (!target || b.status === "canceled" || b.status === "declined") return null;
  if (!et.config.passDetailsToRedirect) return target;
  const u = new URL(target);
  u.searchParams.set("name", b.name);
  u.searchParams.set("email", b.email);
  u.searchParams.set("event", et.title);
  u.searchParams.set("start", isoTime(b.start));
  u.searchParams.set("end", isoTime(b.end));
  u.searchParams.set("timezone", b.timezone);
  if (b.status === "confirmed" && b.place) u.searchParams.set("location", b.place);
  et.config.questions.forEach((q, i) => {
    const a = b.answers[q.id];
    if (a !== undefined) u.searchParams.set(`a${i + 1}`, Array.isArray(a) ? a.join(", ") : a);
  });
  return u.toString();
}

function calendarLinks(env: Env, host: HostRow, et: StoredEventType, b: StoredBooking) {
  const title = `${et.title} with ${host.name}`;
  const details = `Change or cancel: ${manageUrl(env, b.token)}`;
  const place = b.status === "confirmed" ? b.place : "";
  const google = new URLSearchParams({ action: "TEMPLATE", text: title, dates: `${icsStamp(b.start)}/${icsStamp(b.end)}`, details, location: place });
  const outlook = new URLSearchParams({
    path: "/calendar/action/compose",
    rru: "addevent",
    subject: title,
    startdt: isoTime(b.start),
    enddt: isoTime(b.end),
    body: details,
    location: place,
  });
  return {
    google: `https://calendar.google.com/calendar/render?${google}`,
    outlook: `https://outlook.live.com/calendar/0/action/compose?${outlook}`,
    ics: icsUrl(env, b.token),
  };
}

export function bookingView(env: Env, host: HostRow, et: StoredEventType, b: StoredBooking, now: number): BookingView {
  return {
    token: b.token,
    status: b.status,
    start: isoTime(b.start),
    end: isoTime(b.end),
    timezone: b.timezone,
    host: { name: host.name, slug: host.slug, email: host.email },
    eventType: { title: et.title, slug: et.slug },
    name: b.name,
    email: b.email,
    guests: b.guests,
    answers: b.answers,
    location: b.location ? locationView(b.location, host.name) : null,
    place: b.status === "confirmed" ? b.place : "",
    canCancel: canCancel(b, et, now),
    canReschedule: canReschedule(b, et, now),
    policy: policyText(et),
    cancelReason: b.cancelReason,
    canceledBy: b.canceledBy,
    redirect: redirectUrl(et, b),
    confirmationNote: et.config.confirmationNote,
    calendarLinks: calendarLinks(env, host, et, b),
  };
}

export function bookingHostView(env: Env, host: HostRow, et: StoredEventType, b: StoredBooking, now: number): BookingHost {
  return {
    ...bookingView(env, host, et, b, now),
    id: b.id,
    eventTypeId: b.eventTypeId,
    noShow: b.noShow,
    hostNote: b.hostNote,
    createdAt: isoTime(b.createdAt),
    rescheduledFrom: b.rescheduledFrom,
    canceledBy: b.canceledBy,
  };
}

/** The booking as an .ics file for the invitee (METHOD:PUBLISH: the provider sends the invitation). */
export function bookingIcs(env: Env, host: HostRow, et: StoredEventType, b: StoredBooking, now: number): string {
  const place = b.status === "confirmed" ? b.place : "";
  return icsCalendar(
    {
      uid: b.icsUid,
      sequence: Math.max(0, Math.floor((now - b.createdAt) / 1000)),
      start: b.start,
      end: b.end,
      summary: `${et.title} with ${host.name}`,
      description: `Change or cancel: ${manageUrl(env, b.token)}`,
      location: place || (b.location ? locationLabel(b.location, host.name) : ""),
      organizer: { name: host.name, email: host.email },
      attendees: [{ name: b.name, email: b.email }],
      bookingId: null,
      url: manageUrl(env, b.token),
      status: b.status === "canceled" || b.status === "declined" ? "CANCELLED" : "CONFIRMED",
      stamp: now,
    },
    "PUBLISH",
  );
}
