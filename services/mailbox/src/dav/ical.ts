// What the calendar must know of an event (RFC 5545): its uid, and a time in which all its dates
// are. The text itself is stored as it came.
//
// Nothing here expands a rule or knows a time zone. So the time can be too long, and is never too
// short: a list for a time range can have an event that has no date in it, and never leaves one
// out that has. A time that this file cannot read counts as each time.

import { ALWAYS } from "../store.ts";

/** Why a calendar does not take a text: the condition of RFC 4791 §5.3.2.1 that it breaks. */
export type Fault = "valid-calendar-data" | "valid-calendar-object-resource" | "supported-calendar-component";

export interface Described {
  uid: string;
  /** Unix seconds: no date begins before `first`, or ends after `last`. */
  first: number;
  last: number;
}

interface Property {
  name: string;
  parameters: string;
  value: string;
}

interface Component {
  name: string;
  properties: Property[];
}

/** From a time to the last one that it can mean. */
interface Moment {
  from: number;
  to: number;
  /** A date without a time of day. */
  day: boolean;
}

const DAY = 24 * 3600;
const MAX_UID = 1024;
/** XML 1.0 cannot carry these, and iCalendar does not have them. */
const CONTROL = /[\0-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]/;

/** One event, with the changed dates of its series: each in a VEVENT of its own, with the same uid. */
export function described(text: string): Described | Fault {
  if (CONTROL.test(text)) return "valid-calendar-data";
  const components = parts(text);
  if (!components) return "valid-calendar-data";
  const [calendar, ...inner] = components;
  // A METHOD is of a message to a guest, not of a stored event (RFC 4791 §4.1).
  if (calendar.properties.some((p) => p.name === "METHOD")) return "valid-calendar-object-resource";
  const events = inner.filter((c) => c.name === "VEVENT");
  if (inner.some((c) => ["VTODO", "VJOURNAL", "VFREEBUSY", "VAVAILABILITY"].includes(c.name))) return "supported-calendar-component";
  const uids = new Set(events.map(uidOf));
  const [uid] = uids;
  if (uids.size !== 1 || uid.trim() === "" || uid.length > MAX_UID) return "valid-calendar-object-resource";
  const times = events.map(span);
  return { uid, first: least(times.map((t) => t.first)), last: most(times.map((t) => t.last)) };
}

/** As Hyperbox reads it: it looks for the event by this text. So a space counts, and a backslash goes from each character. */
function uidOf(event: Component): string {
  return (first(event, "UID")?.value ?? "").replace(/\\(.)/g, (_, c: string) => (c === "n" || c === "N" ? "\n" : c));
}

/** The VCALENDAR and the components in it; what is in those (an alarm) is left out. Null when it is no iCalendar text. */
function parts(text: string): Component[] | null {
  const open: Component[] = [];
  const found: Component[] = [];
  for (const line of text.replace(/^\ufeff/, "").replace(/\r?\n[ \t]/g, "").split(/\r?\n/)) {
    if (line.trim() === "") continue;
    const property = read(line);
    // A line that is no property says nothing here, and each app reads the rest.
    if (!property) continue;
    const name = property.value.trim().toUpperCase();
    if (property.name === "BEGIN") {
      if (open.length === 0 && (name !== "VCALENDAR" || found.length > 0)) return null;
      const component = { name, properties: [] };
      open.push(component);
      if (open.length <= 2) found.push(component);
    } else if (property.name === "END") {
      if (open.pop()?.name !== name) return null;
    } else if (open.length === 0) {
      return null;
    } else {
      open[open.length - 1].properties.push(property);
    }
  }
  return open.length === 0 && found.length > 0 ? found : null;
}

/** `NAME;PARAMETER="a:b":value`. */
function read(line: string): Property | null {
  let quoted = false;
  for (let at = 0; at < line.length; at++) {
    if (line[at] === '"') quoted = !quoted;
    if (line[at] !== ":" || quoted) continue;
    const [name] = line.split(";", 1);
    const end = Math.min(name.length, at);
    return { name: line.slice(0, end).trim().toUpperCase(), parameters: line.slice(end, at).toUpperCase(), value: line.slice(at + 1) };
  }
  return null;
}

const first = (component: Component, name: string) => component.properties.find((p) => p.name === name);
const all = (component: Component, name: string) => component.properties.filter((p) => p.name === name);
// Not Math.min(...list): a long list is too many arguments.
const least = (list: number[]) => list.reduce((a, b) => Math.min(a, b));
const most = (list: number[]) => list.reduce((a, b) => Math.max(a, b));

/** The time from the first date of the event to the end of its last one. */
function span(event: Component): { first: number; last: number } {
  const each = { first: -ALWAYS, last: ALWAYS };
  const start = moment(first(event, "DTSTART")?.value);
  if (!start) return each;
  const end = endOf(event, start);
  if (end === null) return each;
  // How long a date is at most: its end is for the first one, whose hour can be another one.
  const length = end - start.from;
  const begins = [start.from];
  const ends = [end];
  for (const { value } of all(event, "RDATE")) {
    for (const date of value.split(",")) {
      const [from, to] = date.split("/");
      const begin = moment(from);
      const stop = to === undefined ? begin && begin.to + length : begin && (moment(to)?.to ?? later(begin, to));
      if (!begin || stop === null) return each;
      begins.push(begin.from);
      ends.push(stop);
    }
  }
  for (const { value } of all(event, "RRULE")) {
    const until = moment(/(?:^|;)UNTIL=([^;]*)/i.exec(value)?.[1]);
    // A COUNT has no simple end: a rule can leave out months, or years.
    ends.push(until ? until.to + (until.day ? DAY : 0) + length : ALWAYS);
  }
  // This date and each later one moved.
  if (first(event, "RECURRENCE-ID")?.parameters.includes("THISANDFUTURE")) ends.push(ALWAYS);
  return { first: least(begins), last: most(ends) };
}

/** The last time at which the first date can end; null when the text does not say it. */
function endOf(event: Component, start: Moment): number | null {
  const [end, duration] = [first(event, "DTEND"), first(event, "DURATION")];
  // A date without an end is a whole day, or one moment: that one is in the second that it begins.
  let last: number | null = start.to + (start.day ? DAY : 1);
  if (end) last = moment(end.value)?.to ?? null;
  else if (duration) last = later(start, duration.value);
  return last && Math.max(last, start.to + 1);
}

function later(start: Moment, duration: string): number | null {
  const m = /^\s*\+?P(?:(\d{1,6})W)?(?:(\d{1,6})D)?(?:T(?:(\d{1,8})H)?(?:(\d{1,8})M)?(?:(\d{1,9})S)?)?\s*$/i.exec(duration);
  if (!m) return null;
  const [weeks, days, hours, minutes, seconds] = m.slice(1).map((n) => Number(n ?? 0));
  return start.to + (weeks * 7 + days) * DAY + hours * 3600 + minutes * 60 + seconds;
}

/** A time in UTC is exact. One in a time zone, or in none, is at most a day away from the same time in UTC. */
function moment(value: string | undefined): Moment | null {
  const m = /^\s*(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(\d\d)(Z?))?\s*$/i.exec(value ?? "");
  if (!m) return null;
  const [, year, month, date, hour = "00", minute = "00", second = "00", utc] = m;
  const text = `${year}-${month}-${date}T${hour}:${minute}:${second}.000Z`;
  const time = Date.parse(text);
  // The 31st of a month without one would be a day of the next month.
  if (Number.isNaN(time) || new Date(time).toISOString() !== text) return null;
  const at = time / 1000;
  const away = utc ? 0 : DAY;
  return { from: at - away, to: at + away, day: m[4] === undefined };
}

/** The bound of a time range (RFC 4791 §9.9): a time in UTC, as Unix seconds. */
export function bound(value: string): number | null {
  const at = /Z\s*$/i.test(value) ? moment(value) : null;
  return at && at.from;
}
