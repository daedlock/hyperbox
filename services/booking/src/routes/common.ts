// Helpers every route module uses.

import type { LockOp, Outcome } from "../booking.ts";
import { runJobs } from "../cron.ts";
import type { HostRow } from "../db.ts";
import type { Ctx } from "../env.ts";
import { HttpError, notFound } from "../http.ts";
import { hostLock } from "../lock.ts";
import type { Route } from "../router.ts";

export const ctx = (r: Route, host: HostRow): Ctx => ({ env: r.env, host, now: r.now, defer: (work) => r.exec.waitUntil(work) });

/** Path parameters that do not have the shape of an id lead nowhere: 404, not 422. */
export function pathParam(v: string | undefined, shape: RegExp): string {
  if (!v || !shape.test(v)) throw notFound();
  return v;
}

export const SLUG = /^[a-z0-9](?:[a-z0-9-]{0,58}[a-z0-9])?$/;
export const TOKEN = /^[A-Za-z0-9_-]{8,64}$/;
export const ID = /^[A-Za-z0-9_.:@-]{1,128}$/;

/** A change's emails and webhooks go out right after the answer; the cron retries failures. */
export function flushJobs(r: Route, hostId: string): void {
  r.exec.waitUntil(runJobs(r.env, Date.now(), hostId));
}

/** Runs a change in the host's lock and turns a refusal back into its HTTP error. */
export async function locked(r: Route, hostId: string, op: LockOp): Promise<string | null> {
  const out: Outcome = await hostLock(r.env, hostId).run(hostId, op);
  flushJobs(r, hostId);
  if (out.ok) return out.bookingId;
  throw new HttpError(out.status, out.error.error, out.error.message, out.error.field);
}
