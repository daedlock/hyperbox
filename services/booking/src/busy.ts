// Busy time across every calendar the host checks, and the health of each connection.

import type { Busy, Interval } from "./availability.ts";
import { calendarClient } from "./calendars/index.ts";
import { CalendarError } from "./calendars/types.ts";
import type { CalendarClient } from "./calendars/types.ts";
import { hostKey, unseal } from "./crypto.ts";
import { addChange } from "./db.ts";
import type { ConnectionRow } from "./db.ts";
import type { Ctx } from "./env.ts";
import { notifyJob } from "./jobs.ts";
import type { ConnectionSecret } from "./validate.ts";

export const connectionAad = (hostId: string, id: string) => `connection:${hostId}:${id}`;

/** A client for a stored connection; the credential is decrypted only in memory. */
export async function openConnection(c: Ctx, row: ConnectionRow): Promise<CalendarClient> {
  let secret: ConnectionSecret;
  try {
    secret = JSON.parse(await unseal(await hostKey(c.env.MASTER_KEY, c.host.id), row.secret, connectionAad(c.host.id, row.id)));
  } catch {
    throw new CalendarError("auth", "The stored calendar access cannot be read.");
  }
  return calendarClient(c.env, secret, row.account, c.host.timezone);
}

export async function connectionById(c: Ctx, id: string): Promise<ConnectionRow | null> {
  return c.env.DB.prepare("SELECT * FROM connections WHERE host_id = ? AND id = ?").bind(c.host.id, id).first<ConnectionRow>();
}

/** A revoked credential: the app shows it, the host gets one email per break. */
export async function markConnectionError(c: Ctx, row: ConnectionRow, e: unknown): Promise<void> {
  if (!(e instanceof CalendarError) || e.kind !== "auth" || row.status === "error") return;
  row.status = "error";
  const message = "Booking cannot reach this calendar. Sign in again.";
  await c.env.DB.batch([
    c.env.DB.prepare("UPDATE connections SET status = 'error', error = ?, updated_at = ? WHERE host_id = ? AND id = ?").bind(message, c.now, c.host.id, row.id),
    addChange(c.env.DB, c.host.id, "connection_error", null, c.now),
    notifyJob(c.env.DB, c.host.id, null, { template: "calendar_error", to: "host", extra: { account: row.account } }, c.now),
  ]);
}

export async function markConnectionOk(c: Ctx, row: ConnectionRow): Promise<void> {
  if (row.status === "ok") return;
  row.status = "ok";
  await c.env.DB.prepare("UPDATE connections SET status = 'ok', error = NULL, updated_at = ? WHERE host_id = ? AND id = ?").bind(c.now, c.host.id, row.id).run();
}

/** A page answer may use calendar blocks this old without asking the calendar. */
export const FRESH = 60_000;
/** Older blocks still answer the page at once while a read refreshes them in the background. */
export const STALE = 15 * 60_000;
/** One read covers this far ahead, so most pages fall inside the cached window. */
const AHEAD = 62 * 24 * 60 * 60_000;

interface Window {
  start: number;
  end: number;
  blocks: Busy[];
  at: number;
}

async function readWindows(c: Ctx): Promise<Map<string, Window>> {
  const { results } = await c.env.DB.prepare("SELECT connection_id, start, end, blocks, at FROM busy_window WHERE host_id = ?")
    .bind(c.host.id)
    .all<{ connection_id: string; start: number; end: number; blocks: string; at: number }>();
  return new Map(results.map((r) => [r.connection_id, { start: r.start, end: r.end, blocks: JSON.parse(r.blocks) as Busy[], at: r.at }]));
}

async function saveWindow(c: Ctx, connectionId: string, w: Window): Promise<void> {
  await c.env.DB.prepare(
    "INSERT INTO busy_window (host_id, connection_id, start, end, blocks, at) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (host_id, connection_id) DO UPDATE SET start = excluded.start, end = excluded.end, blocks = excluded.blocks, at = excluded.at",
  )
    .bind(c.host.id, connectionId, w.start, w.end, JSON.stringify(w.blocks), w.at)
    .run();
}

const within = (blocks: Busy[], range: Interval) => blocks.filter((b) => b.start < range.end && b.end > range.start);

/** Reads a window that covers the range and the usual page horizon, and keeps it. */
async function refresh(c: Ctx, row: ConnectionRow, ids: string[], range: Interval): Promise<Busy[]> {
  const window = { start: Math.min(range.start, c.now), end: Math.max(range.end, c.now + AHEAD) };
  const blocks = await (await openConnection(c, row)).busy(ids, window);
  await markConnectionOk(c, row);
  await saveWindow(c, row.id, { ...window, blocks, at: c.now });
  return within(blocks, range);
}

export interface BusyResult {
  busy: Busy[];
  /** True when some calendar could not be read. */
  failed: boolean;
}

/**
 * Busy blocks of every calendar the host checks. "live" is for the booking check: a failure is
 * reported, never hidden. "page" keeps showing the last good blocks of a calendar that fails.
 */
export async function calendarBusy(c: Ctx, range: Interval, mode: "live" | "page"): Promise<BusyResult> {
  // One round: the calendars, their connections and, for the page, the cached windows.
  const [{ results: cals }, { results: conns }, windows] = await Promise.all([
    c.env.DB.prepare("SELECT connection_id, remote_id FROM calendars WHERE host_id = ? AND check_busy = 1")
      .bind(c.host.id)
      .all<{ connection_id: string; remote_id: string }>(),
    c.env.DB.prepare("SELECT * FROM connections WHERE host_id = ?").bind(c.host.id).all<ConnectionRow>(),
    mode === "page" ? readWindows(c) : new Map<string, Window>(),
  ]);
  if (cals.length === 0) return { busy: [], failed: false };
  let failed = false;
  const parts = await Promise.all(
    conns.map(async (row) => {
      const ids = cals.filter((x) => x.connection_id === row.id).map((x) => x.remote_id);
      if (ids.length === 0) return [];
      if (mode === "live") {
        try {
          const blocks = await (await openConnection(c, row)).busy(ids, range);
          await markConnectionOk(c, row);
          return blocks;
        } catch (e) {
          if (!(e instanceof CalendarError)) throw e;
          failed = true;
          await markConnectionError(c, row, e);
          return [];
        }
      }
      // The page: a fresh window answers alone; a stale one answers now and refreshes after the
      // response; otherwise the calendar is read. The booking itself always reads live.
      const cached = windows.get(row.id) ?? null;
      const covers = cached && cached.start <= range.start && cached.end >= range.end;
      const age = cached ? c.now - cached.at : Infinity;
      if (covers && age < FRESH) return within(cached.blocks, range);
      if (covers && age < STALE && c.defer) {
        c.defer(refresh(c, row, ids, range).catch((e) => (e instanceof CalendarError ? markConnectionError(c, row, e) : Promise.reject(e))));
        return within(cached.blocks, range);
      }
      try {
        return await refresh(c, row, ids, range);
      } catch (e) {
        if (!(e instanceof CalendarError)) throw e;
        failed = true;
        await markConnectionError(c, row, e);
        // A calendar that cannot be reached keeps its last good blocks on the page.
        return cached ? within(cached.blocks, range) : [];
      }
    }),
  );
  return { busy: parts.flat(), failed };
}
