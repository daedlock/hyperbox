// Fixed-window counters in D1, keyed by a hash of the client's address (never stored plain).

import type { Env } from "./env.ts";
import { HttpError } from "./http.ts";
import { sha256Hex } from "./ids.ts";

export async function rateLimit(env: Env, bucket: string, who: string, max: number, windowSeconds: number, now: number): Promise<void> {
  const size = windowSeconds * 1000;
  const slot = Math.floor(now / size);
  const key = `${bucket}:${(await sha256Hex(who)).slice(0, 32)}:${slot}`;
  const row = await env.DB.prepare(
    "INSERT INTO rate_limits (key, count, expires_at) VALUES (?, 1, ?) ON CONFLICT (key) DO UPDATE SET count = count + 1 RETURNING count",
  )
    .bind(key, (slot + 1) * size)
    .first<{ count: number }>();
  if ((row?.count ?? 0) > max) throw new HttpError(429, "rate_limited", "Too many tries. Wait a few minutes and try again.");
}

/**
 * The limit for page reads (slots): in memory at the edge, so a page view writes nothing. Without
 * the binding (tests, local dev) it falls back to the stored counter.
 */
export async function pageLimit(env: Env, bucket: string, who: string, now: number): Promise<void> {
  if (!env.PAGE_LIMIT) return rateLimit(env, bucket, who, 120, 60, now);
  const { success } = await env.PAGE_LIMIT.limit({ key: `${bucket}:${who}` });
  if (!success) throw new HttpError(429, "rate_limited", "Too many tries. Wait a few minutes and try again.");
}

export function clientIp(req: Request): string {
  return req.headers.get("cf-connecting-ip") ?? "unknown";
}
