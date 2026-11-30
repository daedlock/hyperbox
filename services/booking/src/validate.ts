// Every input from outside passes through here. Each check throws a 422 `invalid` with the
// field and a message for people; nothing untrusted reaches SQL, headers or emails unchecked.

import { DEFAULT_CONFIG } from "./model.ts";
import type {
  EmailTexts,
  EventType,
  EventTypeConfig,
  Horizon,
  Location,
  LocationKind,
  Question,
  QuestionKind,
  Range,
  Reminder,
  Schedule,
} from "./model.ts";
import { invalid } from "./http.ts";
import { isDate, isValidZone } from "./time.ts";

export type Obj = Record<string, unknown>;

const CONTROL = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F\u2028\u2029]/;
const LINE_BREAK = /[\r\n\t]/;

export function object(v: unknown, field: string): Obj {
  if (typeof v !== "object" || v === null || Array.isArray(v)) throw invalid(field, "Must be an object.");
  return v as Obj;
}

export function list(v: unknown, field: string, max: number): unknown[] {
  if (!Array.isArray(v)) throw invalid(field, "Must be a list.");
  if (v.length > max) throw invalid(field, `At most ${max} items.`);
  return v;
}

/** Trimmed text without control characters; line breaks only when `multiline`. */
export function text(v: unknown, field: string, max: number, opts: { min?: number; multiline?: boolean } = {}): string {
  if (typeof v !== "string") throw invalid(field, "Must be text.");
  const s = v.trim();
  if (s.length < (opts.min ?? 0)) throw invalid(field, opts.min === 1 ? "This field is required." : `At least ${opts.min} characters.`);
  if (s.length > max) throw invalid(field, `At most ${max} characters.`);
  if (CONTROL.test(s) || (!opts.multiline && LINE_BREAK.test(s))) throw invalid(field, "Contains characters that are not allowed.");
  return s.replace(/\r\n?/g, "\n");
}

export function optionalText(v: unknown, field: string, max: number, multiline = false): string {
  return v === undefined || v === null ? "" : text(v, field, max, { multiline });
}

const EMAIL = /^[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+@[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)+$/;

export function email(v: unknown, field: string): string {
  if (typeof v !== "string") throw invalid(field, "Enter an email address.");
  const s = v.trim();
  if (s.length > 254 || !EMAIL.test(s) || s.split("@")[0].length > 64) throw invalid(field, "Enter a valid email address.");
  return s;
}

export function int(v: unknown, field: string, min: number, max: number): number {
  if (typeof v !== "number" || !Number.isInteger(v) || v < min || v > max) throw invalid(field, `Must be a whole number from ${min} to ${max}.`);
  return v;
}

export function bool(v: unknown, field: string): boolean {
  if (typeof v !== "boolean") throw invalid(field, "Must be true or false.");
  return v;
}

export function zone(v: unknown, field: string): string {
  if (typeof v !== "string" || !isValidZone(v)) throw invalid(field, "Pick a valid time zone.");
  return v;
}

export function date(v: unknown, field: string): string {
  if (!isDate(v) || v < "2000-01-01" || v > "2199-12-31") throw invalid(field, "Must be a date (YYYY-MM-DD).");
  return v;
}

const ISO = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d{1,3})?)?(?:Z|[+-]\d{2}:\d{2})$/;

/** An ISO 8601 instant → UTC ms. */
export function instant(v: unknown, field: string): number {
  if (typeof v !== "string" || !ISO.test(v)) throw invalid(field, "Must be a time like 2026-11-25T14:00:00Z.");
  const ms = Date.parse(v);
  if (!Number.isFinite(ms) || ms < Date.UTC(2000, 0) || ms > Date.UTC(2200, 0)) throw invalid(field, "Must be a valid time.");
  return ms;
}

/** An https URL (http too when `allowHttp`, for local development). */
export function url(v: unknown, field: string, allowHttp = false): string {
  if (typeof v !== "string" || v.length > 2000) throw invalid(field, "Enter a valid link.");
  let u: URL;
  try {
    u = new URL(v.trim());
  } catch {
    throw invalid(field, "Enter a valid link.");
  }
  if (u.protocol !== "https:" && !(allowHttp && u.protocol === "http:")) throw invalid(field, "The link must start with https://.");
  if (u.username || u.password) throw invalid(field, "The link must not hold a login.");
  return u.toString();
}

const RESERVED = new Set([
  "api", "s", "booking", "bookings", "embed", "admin", "www", "app", "assets", "static", "help", "about",
  "privacy", "terms", "hyperbox", "login", "signup", "settings", "dashboard", "support", "status", "blog", "docs", "team", "teams",
]);

/** A host's link name: 3–40 lowercase letters, digits and inner hyphens. */
export function hostSlug(v: unknown, field = "slug"): string {
  if (typeof v !== "string" || !/^[a-z0-9](?:[a-z0-9-]{1,38})[a-z0-9]$/.test(v)) {
    throw invalid(field, "Use 3–40 lowercase letters, digits and hyphens.");
  }
  if (RESERVED.has(v)) throw invalid(field, "This name is reserved.");
  return v;
}

export function eventSlug(v: unknown, field = "slug"): string {
  if (typeof v !== "string" || !/^[a-z0-9](?:[a-z0-9-]{0,58}[a-z0-9])?$/.test(v)) {
    throw invalid(field, "Use 1–60 lowercase letters, digits and hyphens.");
  }
  return v;
}

/** Ids chosen by the desktop app (account ids, event type ids). */
export function appId(v: unknown, field: string): string {
  if (typeof v !== "string" || !/^[A-Za-z0-9_.:@-]{1,128}$/.test(v)) throw invalid(field, "Not a valid id.");
  return v;
}

export function color(v: unknown, field: string): string | null {
  if (v === null) return null;
  if (typeof v !== "string" || !/^#[0-9a-fA-F]{6}$/.test(v)) throw invalid(field, "Use a color like #5b5bd6.");
  return v.toLowerCase();
}

const PHONE = /^\+?[0-9][0-9 ().-]{3,30}$/;

export function phone(v: unknown, field: string): string {
  const s = text(v, field, 32, { min: 1 });
  const digits = s.replace(/\D/g, "").length;
  if (!PHONE.test(s) || digits < 4 || digits > 20) throw invalid(field, "Enter a valid phone number.");
  return s;
}

// ---- Schedules ----

/** Ranges as minutes [start, end) of one day, sorted and merged. */
export function ranges(v: unknown, field: string): Range[] {
  const out: Range[] = [];
  for (const [i, r] of list(v, field, 24).entries()) {
    if (!Array.isArray(r) || r.length !== 2) throw invalid(`${field}.${i}`, "Each range is [start, end] in minutes.");
    const a = int(r[0], `${field}.${i}`, 0, 1439);
    const b = int(r[1], `${field}.${i}`, 1, 1440);
    if (b <= a) throw invalid(`${field}.${i}`, "The end must be after the start.");
    out.push([a, b]);
  }
  out.sort((x, y) => x[0] - y[0]);
  const merged: Range[] = [];
  for (const r of out) {
    const top = merged[merged.length - 1];
    if (top && r[0] <= top[1]) top[1] = Math.max(top[1], r[1]);
    else merged.push([r[0], r[1]]);
  }
  return merged;
}

export function schedule(body: Obj, id: string): Schedule {
  const weekly = list(body.weekly, "weekly", 7);
  if (weekly.length !== 7) throw invalid("weekly", "Give hours for each of the 7 days, Sunday first.");
  const overridesIn = body.overrides === undefined ? {} : object(body.overrides, "overrides");
  const keys = Object.keys(overridesIn);
  if (keys.length > 500) throw invalid("overrides", "At most 500 date overrides.");
  const overrides: Record<string, Range[]> = {};
  for (const k of keys) overrides[date(k, "overrides")] = ranges(overridesIn[k], `overrides.${k}`);
  return {
    id,
    name: text(body.name, "name", 80, { min: 1 }),
    timezone: zone(body.timezone, "timezone"),
    weekly: weekly.map((d, i) => ranges(d, `weekly.${i}`)),
    overrides,
  };
}

// ---- Event types ----

const LOCATION_KINDS: LocationKind[] = ["meet", "jitsi", "phone_host", "phone_invitee", "address", "link", "text", "ask"];
const QUESTION_KINDS: QuestionKind[] = ["line", "text", "choice", "choices", "select", "phone"];
const INCREMENTS = [5, 10, 15, 20, 30, 45, 60, 90, 120];

export function location(v: unknown, field: string, allowHttp = false): Location {
  const o = object(v, field);
  const kind = o.kind as LocationKind;
  if (!LOCATION_KINDS.includes(kind)) throw invalid(`${field}.kind`, "Pick a valid place.");
  switch (kind) {
    case "address":
    case "text":
      return { kind, value: text(o.value, `${field}.value`, 500, { min: 1 }) };
    case "link":
      return { kind, value: url(o.value, `${field}.value`, allowHttp) };
    case "phone_host":
      return { kind, value: phone(o.value, `${field}.value`) };
    default:
      return { kind };
  }
}

function question(v: unknown, field: string): Question {
  const o = object(v, field);
  const kind = o.kind as QuestionKind;
  if (!QUESTION_KINDS.includes(kind)) throw invalid(`${field}.kind`, "Pick a valid question type.");
  const id = o.id;
  if (typeof id !== "string" || !/^[A-Za-z0-9_-]{1,32}$/.test(id)) throw invalid(`${field}.id`, "Not a valid id.");
  const q: Question = { id, label: text(o.label, `${field}.label`, 300, { min: 1 }), kind, required: bool(o.required ?? false, `${field}.required`) };
  if (kind === "choice" || kind === "choices" || kind === "select") {
    const options = list(o.options, `${field}.options`, 50).map((x, i) => text(x, `${field}.options.${i}`, 200, { min: 1 }));
    if (options.length === 0) throw invalid(`${field}.options`, "Add at least one option.");
    if (new Set(options).size !== options.length) throw invalid(`${field}.options`, "Options must differ.");
    q.options = options;
  }
  return q;
}

function horizon(v: unknown): Horizon {
  const o = object(v, "config.horizon");
  if (o.kind === "rolling") return { kind: "rolling", days: int(o.days, "config.horizon.days", 1, 730) };
  if (o.kind === "range") {
    const start = date(o.start, "config.horizon.start");
    const end = date(o.end, "config.horizon.end");
    if (end < start) throw invalid("config.horizon.end", "The end must not be before the start.");
    return { kind: "range", start, end };
  }
  if (o.kind === "none") return { kind: "none" };
  throw invalid("config.horizon.kind", "Pick rolling, range or none.");
}

function reminders(v: unknown): Reminder[] {
  return list(v, "config.reminders", 10).map((r, i) => {
    const o = object(r, `config.reminders.${i}`);
    if (o.to !== "invitee" && o.to !== "host") throw invalid(`config.reminders.${i}.to`, "Pick invitee or host.");
    return { before: int(o.before, `config.reminders.${i}.before`, 1, 43200), to: o.to };
  });
}

// Host texts that go into emails to strangers are short: a long text is room for a spam letter.
const TITLE_MAX = 80;
const EMAIL_TEXT_MAX = 1000;
const NOTE_MAX = 500;

function emailTexts(v: unknown): EmailTexts {
  const o = object(v, "config.emails");
  const out: EmailTexts = {};
  for (const k of ["confirmation", "reminder", "cancel", "followup"] as const) {
    if (o[k] !== undefined && o[k] !== null && o[k] !== "") out[k] = text(o[k], `config.emails.${k}`, EMAIL_TEXT_MAX, { multiline: true });
  }
  return out;
}

/** A full config: missing fields take the defaults of model.ts. */
export function eventConfig(v: unknown, allowHttp = false): EventTypeConfig {
  const o = object(v ?? {}, "config");
  const has = (k: string) => o[k] !== undefined;
  const c: EventTypeConfig = { ...structuredClone(DEFAULT_CONFIG), scheduleId: "" };

  if (has("durations")) {
    const ds = list(o.durations, "config.durations", 8).map((d, i) => int(d, `config.durations.${i}`, 5, 720));
    if (ds.length === 0) throw invalid("config.durations", "Add at least one length.");
    c.durations = [...new Set(ds)].sort((a, b) => a - b);
  }
  c.defaultDuration = has("defaultDuration") ? int(o.defaultDuration, "config.defaultDuration", 5, 720) : c.durations[0];
  if (!c.durations.includes(c.defaultDuration)) throw invalid("config.defaultDuration", "The default length must be one of the lengths.");
  if (has("locations")) c.locations = list(o.locations, "config.locations", 8).map((l, i) => location(l, `config.locations.${i}`, allowHttp));
  if (has("fixedSlots") && o.fixedSlots !== null) {
    const slots = list(o.fixedSlots, "config.fixedSlots", 50).map((s, i) => {
      if (typeof s === "number") return int(s, `config.fixedSlots.${i}`, Date.UTC(2000, 0), Date.UTC(2200, 0));
      return instant(s, `config.fixedSlots.${i}`);
    });
    if (slots.length === 0) throw invalid("config.fixedSlots", "Add at least one time.");
    c.fixedSlots = [...new Set(slots)].sort((a, b) => a - b);
  }
  if (has("scheduleId") && o.scheduleId !== "") c.scheduleId = appId(o.scheduleId, "config.scheduleId");
  if (!c.scheduleId && c.fixedSlots === null) throw invalid("config.scheduleId", "Pick a schedule.");
  if (has("bufferBefore")) c.bufferBefore = int(o.bufferBefore, "config.bufferBefore", 0, 1440);
  if (has("bufferAfter")) c.bufferAfter = int(o.bufferAfter, "config.bufferAfter", 0, 1440);
  if (has("minNotice")) c.minNotice = int(o.minNotice, "config.minNotice", 0, 129600);
  if (has("horizon")) c.horizon = horizon(o.horizon);
  if (has("maxPerDay")) c.maxPerDay = o.maxPerDay === null ? null : int(o.maxPerDay, "config.maxPerDay", 1, 1000);
  if (has("maxPerWeek")) c.maxPerWeek = o.maxPerWeek === null ? null : int(o.maxPerWeek, "config.maxPerWeek", 1, 5000);
  if (has("increment")) {
    c.increment = int(o.increment, "config.increment", 5, 120);
    if (!INCREMENTS.includes(c.increment)) throw invalid("config.increment", `Pick one of ${INCREMENTS.join(", ")} minutes.`);
  }
  if (has("questions")) {
    c.questions = list(o.questions, "config.questions", 30).map((q, i) => question(q, `config.questions.${i}`));
    if (new Set(c.questions.map((q) => q.id)).size !== c.questions.length) throw invalid("config.questions", "Question ids must differ.");
  }
  if (has("allowGuests")) c.allowGuests = bool(o.allowGuests, "config.allowGuests");
  if (has("maxGuests")) c.maxGuests = int(o.maxGuests, "config.maxGuests", 0, 10);
  if (has("seats")) c.seats = int(o.seats, "config.seats", 1, 1000);
  if (has("showSeatsLeft")) c.showSeatsLeft = bool(o.showSeatsLeft, "config.showSeatsLeft");
  if (has("requiresApproval")) c.requiresApproval = bool(o.requiresApproval, "config.requiresApproval");
  if (has("changeNotice")) c.changeNotice = int(o.changeNotice, "config.changeNotice", 0, 43200);
  if (has("allowInviteeCancel")) c.allowInviteeCancel = bool(o.allowInviteeCancel, "config.allowInviteeCancel");
  if (has("allowInviteeReschedule")) c.allowInviteeReschedule = bool(o.allowInviteeReschedule, "config.allowInviteeReschedule");
  if (has("redirectUrl")) c.redirectUrl = o.redirectUrl === null || o.redirectUrl === "" ? null : url(o.redirectUrl, "config.redirectUrl", allowHttp);
  if (has("passDetailsToRedirect")) c.passDetailsToRedirect = bool(o.passDetailsToRedirect, "config.passDetailsToRedirect");
  if (has("confirmationNote")) c.confirmationNote = optionalText(o.confirmationNote, "config.confirmationNote", NOTE_MAX, true);
  if (has("reminders")) c.reminders = reminders(o.reminders);
  if (has("followup")) {
    if (o.followup === null) c.followup = null;
    else {
      const f = object(o.followup, "config.followup");
      c.followup = { after: int(f.after, "config.followup.after", 0, 43200), text: text(f.text, "config.followup.text", EMAIL_TEXT_MAX, { min: 1, multiline: true }) };
    }
  }
  if (has("emails")) c.emails = emailTexts(o.emails);
  if (has("notifyHost")) c.notifyHost = bool(o.notifyHost, "config.notifyHost");
  if (has("color")) c.color = int(o.color, "config.color", 1, 4);
  return c;
}

export function eventType(body: Obj, id: string, allowHttp = false): EventType {
  const kind = body.kind ?? "standard";
  if (kind !== "standard" && kind !== "one_off") throw invalid("kind", "Pick standard or one_off.");
  return {
    id,
    slug: eventSlug(body.slug),
    title: text(body.title, "title", TITLE_MAX, { min: 1 }),
    description: optionalText(body.description, "description", 5000, true),
    secret: bool(body.secret ?? false, "secret"),
    active: bool(body.active ?? true, "active"),
    kind,
    config: eventConfig(body.config, allowHttp),
    position: int(body.position ?? 0, "position", 0, 10000),
  };
}

// ---- Hosts and connections ----

export function name(v: unknown, field = "name"): string {
  return text(v, field, 100, { min: 1 });
}

export function locale(v: unknown): string {
  if (v === undefined) return "en";
  if (typeof v !== "string" || !/^[A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8}){0,3}$/.test(v)) throw invalid("locale", "Not a valid language tag.");
  return v;
}

export interface HostInput {
  slug: string;
  name: string;
  email: string;
  timezone: string;
  locale: string;
}

export function hostCreate(body: Obj): HostInput {
  return {
    slug: hostSlug(body.slug),
    name: name(body.name),
    email: email(body.email, "email"),
    timezone: zone(body.timezone, "timezone"),
    locale: locale(body.locale),
  };
}

export interface HostPatch {
  slug?: string;
  name?: string;
  welcome?: string;
  avatarUrl?: string | null;
  timezone?: string;
  email?: string;
  brandColor?: string | null;
  notifyEmail?: boolean;
}

export function hostPatch(body: Obj): HostPatch {
  const p: HostPatch = {};
  if (body.slug !== undefined) p.slug = hostSlug(body.slug);
  if (body.name !== undefined) p.name = name(body.name);
  if (body.welcome !== undefined) p.welcome = optionalText(body.welcome, "welcome", 500, true);
  if (body.avatarUrl !== undefined) p.avatarUrl = body.avatarUrl === null || body.avatarUrl === "" ? null : url(body.avatarUrl, "avatarUrl");
  if (body.timezone !== undefined) p.timezone = zone(body.timezone, "timezone");
  if (body.email !== undefined) p.email = email(body.email, "email");
  if (body.brandColor !== undefined) p.brandColor = color(body.brandColor, "brandColor");
  if (body.notifyEmail !== undefined) p.notifyEmail = bool(body.notifyEmail, "notifyEmail");
  return p;
}

export type ConnectionSecret =
  | { kind: "google"; refreshToken: string; readRefreshToken: string | null }
  | { kind: "caldav"; url: string; username: string; password: string };

export interface ConnectionInput {
  account: string;
  secret: ConnectionSecret;
}

export function connection(body: Obj, allowHttp = false): ConnectionInput {
  const account = text(body.account, "account", 254, { min: 1 });
  if (body.kind === "google") {
    const token = (v: unknown, field: string) => {
      const s = text(v, field, 4096, { min: 1 });
      if (/\s/.test(s)) throw invalid(field, "Not a valid token.");
      return s;
    };
    return {
      account,
      secret: {
        kind: "google",
        refreshToken: token(body.refreshToken, "refreshToken"),
        readRefreshToken: body.readRefreshToken === undefined || body.readRefreshToken === null ? null : token(body.readRefreshToken, "readRefreshToken"),
      },
    };
  }
  if (body.kind === "caldav") {
    const password = body.password;
    if (typeof password !== "string" || password.length === 0 || password.length > 1024 || CONTROL.test(password)) throw invalid("password", "Enter the password.");
    return {
      account,
      secret: { kind: "caldav", url: url(body.url, "url", allowHttp), username: text(body.username, "username", 254, { min: 1 }), password },
    };
  }
  throw invalid("kind", "Pick google or caldav.");
}

export interface CalendarChoice {
  connectionId: string;
  remoteId: string;
  name: string;
  checkBusy: boolean;
  target: boolean;
}

export function calendars(body: Obj): CalendarChoice[] {
  const out = list(body.calendars, "calendars", 100).map((v, i) => {
    const o = object(v, `calendars.${i}`);
    return {
      connectionId: appId(o.connectionId, `calendars.${i}.connectionId`),
      remoteId: text(o.remoteId, `calendars.${i}.remoteId`, 1024, { min: 1 }),
      name: text(o.name ?? "", `calendars.${i}.name`, 200),
      checkBusy: bool(o.checkBusy, `calendars.${i}.checkBusy`),
      target: bool(o.target, `calendars.${i}.target`),
    };
  });
  if (out.filter((c) => c.target).length !== 1) throw invalid("calendars", "Pick exactly one calendar to add bookings to.");
  if (new Set(out.map((c) => `${c.connectionId}\n${c.remoteId}`)).size !== out.length) throw invalid("calendars", "A calendar is listed twice.");
  return out;
}

// ---- Bookings ----

export interface BookingInput {
  host: string;
  eventType: string;
  start: number;
  duration: number | null;
  timezone: string;
  name: string;
  email: string;
  guests: string[];
  answers: Obj;
  location: { kind: string; value?: string } | null;
  single: string | null;
}

export function token(v: unknown, field: string): string {
  if (typeof v !== "string" || !/^[A-Za-z0-9_-]{8,64}$/.test(v)) throw invalid(field, "Not a valid link.");
  return v;
}

export function bookingRequest(body: Obj): BookingInput {
  if (body.website !== undefined && body.website !== "") throw invalid("website", "Leave this field empty.");
  let loc: BookingInput["location"] = null;
  if (body.location !== undefined && body.location !== null) {
    const o = object(body.location, "location");
    if (typeof o.kind !== "string" || o.kind.length > 32) throw invalid("location.kind", "Pick a place.");
    loc = { kind: o.kind };
    if (o.value !== undefined && o.value !== null && o.value !== "") loc.value = text(o.value, "location.value", 500, { min: 1 });
  }
  return {
    host: hostSlug(body.host, "host"),
    eventType: eventSlug(body.eventType, "eventType"),
    start: instant(body.start, "start"),
    duration: body.duration === undefined || body.duration === null ? null : int(body.duration, "duration", 5, 720),
    timezone: zone(body.timezone, "timezone"),
    name: name(body.name),
    email: email(body.email, "email"),
    guests: list(body.guests ?? [], "guests", 10).map((g, i) => email(g, `guests.${i}`)),
    answers: body.answers === undefined ? {} : object(body.answers, "answers"),
    location: loc,
    single: body.single === undefined || body.single === null ? null : token(body.single, "single"),
  };
}

/** The answers to the event type's questions; unknown keys are dropped. */
export function answers(questions: Question[], raw: Obj): Record<string, string | string[]> {
  const out: Record<string, string | string[]> = {};
  for (const q of questions) {
    const field = `answers.${q.id}`;
    const v = raw[q.id];
    const empty = v === undefined || v === null || v === "" || (Array.isArray(v) && v.length === 0);
    if (empty) {
      if (q.required) throw invalid(field, "This question needs an answer.");
      continue;
    }
    switch (q.kind) {
      case "line":
        out[q.id] = text(v, field, 500, { min: 1 });
        break;
      case "text":
        out[q.id] = text(v, field, 5000, { min: 1, multiline: true });
        break;
      case "phone":
        out[q.id] = phone(v, field);
        break;
      case "choice":
      case "select":
        if (typeof v !== "string" || !q.options?.includes(v)) throw invalid(field, "Pick one of the options.");
        out[q.id] = v;
        break;
      case "choices": {
        const picked = list(v, field, q.options?.length ?? 0);
        if (!picked.every((p) => typeof p === "string" && q.options?.includes(p))) throw invalid(field, "Pick from the options.");
        out[q.id] = [...new Set(picked as string[])];
        break;
      }
    }
  }
  return out;
}

/** The place the invitee picked among the event type's places. */
export function chosenLocation(locations: Location[], picked: BookingInput["location"]): Location | null {
  if (locations.length === 0) return null;
  const match = picked
    ? locations.find((l) => l.kind === picked.kind && (l.value === undefined || picked.value === undefined || l.value === picked.value))
    : locations.length === 1
      ? locations[0]
      : undefined;
  if (!match) throw invalid("location", "Pick a place.");
  if (match.kind === "phone_invitee") return { kind: match.kind, value: phone(picked?.value, "location.value") };
  if (match.kind === "ask") return { kind: match.kind, value: text(picked?.value, "location.value", 500, { min: 1 }) };
  return match;
}

export function guests(raw: string[], allow: boolean, max: number, invitee: string): string[] {
  const unique = [...new Set(raw.map((g) => g.toLowerCase()))].filter((g) => g !== invitee.toLowerCase());
  if (unique.length > 0 && !allow) throw invalid("guests", "This event type takes no guests.");
  if (unique.length > max) throw invalid("guests", `Add at most ${max} guests.`);
  return unique;
}

// ---- Webhooks and one-off meetings ----

const WEBHOOK_EVENTS = ["created", "canceled", "rescheduled", "pending", "approved", "declined"] as const;

export function webhook(body: Obj, allowHttp = false): { url: string; events: string[]; secret: string | null } {
  const events = list(body.events, "events", WEBHOOK_EVENTS.length).map((e, i) => {
    if (typeof e !== "string" || !(WEBHOOK_EVENTS as readonly string[]).includes(e)) throw invalid(`events.${i}`, `Use ${WEBHOOK_EVENTS.join(", ")}.`);
    return e;
  });
  if (events.length === 0) throw invalid("events", "Pick at least one event.");
  let secret: string | null = null;
  if (body.secret !== undefined && body.secret !== null) {
    secret = text(body.secret, "secret", 200, { min: 16 });
    if (/\s/.test(secret)) throw invalid("secret", "The secret must not hold spaces.");
  }
  return { url: url(body.url, "url", allowHttp), events: [...new Set(events)], secret };
}

function instants(v: unknown, field: string, max: number): number[] {
  const out = list(v, field, max).map((s, i) => instant(s, `${field}.${i}`));
  if (out.length === 0) throw invalid(field, "Add at least one time.");
  return [...new Set(out)].sort((a, b) => a - b);
}

export interface OneOffInput {
  title: string;
  description: string;
  duration: number;
  location: Location;
  slots: number[];
  timezone: string;
}

export function oneOff(body: Obj, allowHttp = false): OneOffInput {
  return {
    title: text(body.title, "title", TITLE_MAX, { min: 1 }),
    description: optionalText(body.description, "description", 5000, true),
    duration: int(body.duration, "duration", 5, 720),
    location: location(body.location, "location", allowHttp),
    slots: instants(body.slots, "slots", 50),
    timezone: zone(body.timezone, "timezone"),
  };
}

export function message(body: Obj, field = "message"): string {
  return optionalText(body[field], field, NOTE_MAX, true);
}
