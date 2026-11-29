// Dates and times as emails write them: 24-hour times, with the zone named.

const formats = new Map<string, Intl.DateTimeFormat>();

function fmt(tz: string, kind: "day" | "time" | "short"): Intl.DateTimeFormat {
  const key = `${kind}|${tz}`;
  let f = formats.get(key);
  if (!f) {
    const options: Intl.DateTimeFormatOptions =
      kind === "day"
        ? { weekday: "long", month: "long", day: "numeric", year: "numeric" }
        : kind === "time"
          ? { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }
          : { weekday: "short", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" };
    f = new Intl.DateTimeFormat("en-US", { ...options, timeZone: tz });
    formats.set(key, f);
  }
  return f;
}

/** "Tuesday, November 25, 2026, 15:00–15:30 (Europe/Berlin)" */
export function when(start: number, end: number, tz: string): string {
  return `${fmt(tz, "day").format(start)}, ${fmt(tz, "time").format(start)}–${fmt(tz, "time").format(end)} (${tz})`;
}

/** "Tue, Nov 25, 15:00" for subjects. */
export function short(ms: number, tz: string): string {
  return fmt(tz, "short").format(ms);
}
