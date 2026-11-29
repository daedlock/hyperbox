// Time zone math without a library: Intl gives the wall clock of an instant in a zone, and
// zonedToUtc inverts it. Dates are "YYYY-MM-DD" keys; times of day are minutes from midnight.

export const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;

const formats = new Map<string, Intl.DateTimeFormat>();

function format(tz: string): Intl.DateTimeFormat {
  let f = formats.get(tz);
  if (!f) {
    f = new Intl.DateTimeFormat("en-US", {
      timeZone: tz,
      hourCycle: "h23",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
    formats.set(tz, f);
  }
  return f;
}

export interface Wall {
  y: number;
  m: number;
  d: number;
  minute: number;
  second: number;
}

export function isValidZone(tz: string): boolean {
  if (!tz || tz.length > 64) return false;
  try {
    format(tz);
    return true;
  } catch {
    return false;
  }
}

export function wall(ms: number, tz: string): Wall {
  const p: Record<string, number> = {};
  for (const part of format(tz).formatToParts(new Date(ms))) {
    if (part.type !== "literal") p[part.type] = Number(part.value);
  }
  return { y: p.year, m: p.month, d: p.day, minute: p.hour * 60 + p.minute, second: p.second };
}

function wallAsUtc(w: Wall): number {
  return Date.UTC(w.y, w.m - 1, w.d, 0, w.minute, w.second);
}

/** The zone's offset from UTC at an instant, in ms (Berlin in winter: +3 600 000). */
export function offset(ms: number, tz: string): number {
  const whole = Math.floor(ms / 1000) * 1000;
  return wallAsUtc(wall(whole, tz)) - whole;
}

/**
 * The instant of a wall time in a zone. A time that does not exist (the hour skipped when
 * clocks go forward) is null; a time that exists twice (clocks go back) is the earlier instant.
 */
export function zonedToUtc(date: string, minute: number, tz: string): number | null {
  const [y, m, d] = parseDate(date);
  const asUtc = Date.UTC(y, m - 1, d, 0, minute);
  const candidates = new Set<number>();
  for (const probe of [asUtc - DAY / 2, asUtc, asUtc + DAY / 2]) {
    candidates.add(asUtc - offset(probe, tz));
  }
  const hits = [...candidates].filter((t) => wallAsUtc(wall(t, tz)) === asUtc).sort((a, b) => a - b);
  return hits.length ? hits[0] : null;
}

export function dateKey(ms: number, tz: string): string {
  const w = wall(ms, tz);
  return `${w.y}-${pad(w.m)}-${pad(w.d)}`;
}

export function parseDate(date: string): [number, number, number] {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (!m) throw new RangeError(`bad date ${date}`);
  return [Number(m[1]), Number(m[2]), Number(m[3])];
}

export function isDate(s: unknown): s is string {
  if (typeof s !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
  const [y, m, d] = parseDate(s);
  const t = new Date(Date.UTC(y, m - 1, d));
  return t.getUTCFullYear() === y && t.getUTCMonth() === m - 1 && t.getUTCDate() === d;
}

export function addDays(date: string, n: number): string {
  const [y, m, d] = parseDate(date);
  const t = new Date(Date.UTC(y, m - 1, d + n));
  return `${t.getUTCFullYear()}-${pad(t.getUTCMonth() + 1)}-${pad(t.getUTCDate())}`;
}

/** 0 = Sunday … 6 = Saturday. */
export function weekday(date: string): number {
  const [y, m, d] = parseDate(date);
  return new Date(Date.UTC(y, m - 1, d)).getUTCDay();
}

/** The Monday that starts the date's week. */
export function weekStart(date: string): string {
  return addDays(date, -((weekday(date) + 6) % 7));
}

export function daysBetween(a: string, b: string): number {
  const [ay, am, ad] = parseDate(a);
  const [by, bm, bd] = parseDate(b);
  return Math.round((Date.UTC(by, bm - 1, bd) - Date.UTC(ay, am - 1, ad)) / DAY);
}

export function pad(n: number): string {
  return String(n).padStart(2, "0");
}

/** "20261125T140000Z", the iCalendar UTC form. */
export function icsStamp(ms: number): string {
  return new Date(ms).toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "");
}
