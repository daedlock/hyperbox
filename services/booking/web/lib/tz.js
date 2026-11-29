const FALLBACK_ZONES = [
  "UTC", "America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles",
  "America/Toronto", "America/Sao_Paulo", "America/Mexico_City", "Europe/London",
  "Europe/Berlin", "Europe/Paris", "Europe/Madrid", "Europe/Rome", "Europe/Amsterdam",
  "Europe/Zurich", "Europe/Stockholm", "Europe/Warsaw", "Europe/Athens", "Europe/Istanbul",
  "Africa/Cairo", "Africa/Johannesburg", "Asia/Dubai", "Asia/Riyadh", "Asia/Kolkata",
  "Asia/Bangkok", "Asia/Singapore", "Asia/Shanghai", "Asia/Tokyo", "Asia/Seoul",
  "Australia/Sydney", "Pacific/Auckland",
];

let cachedZones = null;

export function detectZone() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}

export function isValidZone(tz) {
  if (!tz) return false;
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: tz });
    return true;
  } catch {
    return false;
  }
}

export function listZones() {
  if (cachedZones) return cachedZones;
  try {
    if (typeof Intl.supportedValuesOf === "function") {
      const vals = Intl.supportedValuesOf("timeZone");
      cachedZones = vals.includes("UTC") ? vals : ["UTC", ...vals];
      return cachedZones;
    }
  } catch {}
  cachedZones = FALLBACK_ZONES;
  return cachedZones;
}

export function detectHour12(locale) {
  try {
    const resolved = new Intl.DateTimeFormat(locale || undefined, { hour: "numeric" }).resolvedOptions();
    return Boolean(resolved.hour12);
  } catch {
    return false;
  }
}

export function firstDayOfWeek(locale) {
  try {
    const loc = new Intl.Locale(locale || "en");
    const info = typeof loc.getWeekInfo === "function" ? loc.getWeekInfo() : loc.weekInfo;
    if (info && typeof info.firstDay === "number") return info.firstDay % 7;
  } catch {}
  const low = (locale || "en").toLowerCase();
  if (low.startsWith("en-us") || low.startsWith("en-ca") || low.startsWith("ar")) return 0;
  return 1;
}

export function pad(n) {
  return String(n).padStart(2, "0");
}

export function dateKeyInZone(date, tz) {
  const d = date instanceof Date ? date : new Date(date);
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone: tz,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(d);
  const m = {};
  for (const p of parts) m[p.type] = p.value;
  return `${m.year}-${m.month}-${m.day}`;
}

export function todayKey(tz) {
  return dateKeyInZone(new Date(), tz);
}

export function parseDateStr(str) {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(str || "");
  if (!m) return null;
  return [Number(m[1]), Number(m[2]), Number(m[3])];
}

export function parseMonthStr(str) {
  const m = /^(\d{4})-(\d{2})$/.exec(str || "");
  if (!m) return null;
  const y = Number(m[1]);
  const mo = Number(m[2]);
  if (mo < 1 || mo > 12) return null;
  return [y, mo];
}

export function monthRange(year, month) {
  const daysInMonth = new Date(Date.UTC(year, month, 0)).getUTCDate();
  const from = `${year}-${pad(month)}-01`;
  const to = `${year}-${pad(month)}-${pad(daysInMonth)}`;
  const firstDow = new Date(Date.UTC(year, month - 1, 1)).getUTCDay();
  return { from, to, daysInMonth, firstDow };
}

export function addMonths(year, month, delta) {
  const d = new Date(Date.UTC(year, month - 1 + delta, 1));
  return [d.getUTCFullYear(), d.getUTCMonth() + 1];
}

export function addDaysStr(dateStr, delta) {
  const p = parseDateStr(dateStr);
  if (!p) return dateStr;
  const d = new Date(Date.UTC(p[0], p[1] - 1, p[2] + delta));
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
}

export function addMinutesIso(iso, minutes) {
  return new Date(Date.parse(iso) + minutes * 60_000).toISOString();
}

function monthYearFormat(locale) {
  return new Intl.DateTimeFormat(locale, { month: "long", year: "numeric", timeZone: "UTC" });
}

export function formatMonthYear(year, month, locale) {
  return monthYearFormat(locale).format(new Date(Date.UTC(year, month - 1, 15)));
}

/** The month label in parts, so the year can take its own color. */
export function monthYearParts(year, month, locale) {
  return monthYearFormat(locale).formatToParts(new Date(Date.UTC(year, month - 1, 15)));
}

export function weekdayLabels(locale, weekStart = 1) {
  const fmt = new Intl.DateTimeFormat(locale, { weekday: "short", timeZone: "UTC" });
  const fmtLong = new Intl.DateTimeFormat(locale, { weekday: "long", timeZone: "UTC" });
  // 2026-11-01 is a Sunday
  const labels = [];
  for (let i = 0; i < 7; i++) {
    const dow = (weekStart + i) % 7;
    const d = new Date(Date.UTC(2026, 10, 1 + dow));
    labels.push({ short: fmt.format(d), long: fmtLong.format(d), dow });
  }
  return labels;
}


export function formatFullDate(isoOrDate, tz, locale) {
  const p = parseDateStr(isoOrDate);
  if (p) {
    return new Intl.DateTimeFormat(locale, {
      weekday: "long",
      month: "long",
      day: "numeric",
      year: "numeric",
      timeZone: "UTC",
    }).format(new Date(Date.UTC(p[0], p[1] - 1, p[2])));
  }
  return new Intl.DateTimeFormat(locale, {
    weekday: "long",
    month: "long",
    day: "numeric",
    year: "numeric",
    timeZone: tz,
  }).format(new Date(isoOrDate));
}

export function formatTime(iso, tz, hour12, locale) {
  return new Intl.DateTimeFormat(locale, {
    hour: "numeric",
    minute: "2-digit",
    hour12,
    timeZone: tz,
  }).format(new Date(iso));
}

/** "10:00 – 10:30 AM": formatRange writes the day period once. */
export function formatTimeRange(startIso, endIso, tz, hour12, locale) {
  const fmt = new Intl.DateTimeFormat(locale, { hour: "numeric", minute: "2-digit", hour12, timeZone: tz });
  const start = new Date(startIso);
  const end = new Date(endIso);
  if (typeof fmt.formatRange === "function") return fmt.formatRange(start, end);
  return `${fmt.format(start)} – ${fmt.format(end)}`;
}


export function prettyZone(tz) {
  return tz.replaceAll("_", " ");
}

/** "Monday, November 30" for a YYYY-MM-DD date; "Mon, Nov 30" when short. */
export function formatDayHeading(dateStr, locale, short = false) {
  const p = parseDateStr(dateStr);
  if (!p) return dateStr;
  return new Intl.DateTimeFormat(locale, {
    weekday: short ? "short" : "long",
    month: short ? "short" : "long",
    day: "numeric",
    timeZone: "UTC",
  }).format(new Date(Date.UTC(p[0], p[1] - 1, p[2])));
}

/** "Mon, Nov 30" for an instant in a zone. */
export function formatShortDate(iso, tz, locale) {
  return new Intl.DateTimeFormat(locale, { weekday: "short", month: "short", day: "numeric", timeZone: tz }).format(new Date(iso));
}

/**
 * A meeting's date and time: date ["Monday,", "November 30, 2026"] and time "10:00 – 10:30 AM".
 * The date may break only after the weekday; the time never breaks.
 */
export function formatWhen(startIso, endIso, tz, hour12, locale) {
  const parts = new Intl.DateTimeFormat(locale, { weekday: "long", month: "long", day: "numeric", year: "numeric", timeZone: tz })
    .formatToParts(new Date(startIso));
  const full = parts.map((x) => x.value).join("");
  let date = [full];
  if (parts[0]?.type === "weekday" && parts[1]?.type === "literal") {
    const head = `${parts[0].value}${parts[1].value}`.trimEnd();
    const tail = parts.slice(2).map((x) => x.value).join("").trim();
    if (tail) date = [head, tail];
  }
  return { date, time: formatTimeRange(startIso, endIso, tz, hour12, locale) };
}

export function formatNumber(n, locale) {
  try {
    return new Intl.NumberFormat(locale, { useGrouping: false }).format(n);
  } catch {
    return String(n);
  }
}

const zoneNameCache = new Map();

/** The zone's long name in the page language ("Central European Time"), else its city. */
export function zoneName(tz, locale) {
  const key = `${locale}|${tz}`;
  if (zoneNameCache.has(key)) return zoneNameCache.get(key);
  let name = "";
  for (const style of ["longGeneric", "long"]) {
    try {
      const part = new Intl.DateTimeFormat(locale, { timeZone: tz, timeZoneName: style })
        .formatToParts(new Date())
        .find((x) => x.type === "timeZoneName");
      if (part?.value && !/^(GMT|UTC)[+\-−]/.test(part.value)) {
        name = part.value;
        break;
      }
    } catch {}
  }
  if (!name) name = `${zoneCity(tz)} (${zoneOffset(tz)})`;
  zoneNameCache.set(key, name);
  return name;
}

export function zoneCity(tz) {
  return prettyZone(String(tz).split("/").pop());
}

export function zoneOffset(tz) {
  try {
    const part = new Intl.DateTimeFormat("en-US", { timeZone: tz, timeZoneName: "shortOffset" })
      .formatToParts(new Date())
      .find((x) => x.type === "timeZoneName");
    return part?.value || "GMT";
  } catch {
    return "GMT";
  }
}

