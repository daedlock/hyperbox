import { DurableObject } from "cloudflare:workers";
import { perform } from "./booking.ts";
import type { LockOp, Outcome } from "./booking.ts";
import type { Env } from "./env.ts";

/** One per host: every change to the host's bookings runs here, one after another. */
export class HostLock extends DurableObject<Env> {
  #tail: Promise<unknown> = Promise.resolve();

  // Input gates release the object while it awaits a fetch to a calendar, so two bookings
  // could interleave their check and write. The promise chain keeps each one whole.
  run(hostId: string, op: LockOp): Promise<Outcome> {
    const result = this.#tail.then(() => perform(this.env, hostId, op));
    this.#tail = result.catch(() => undefined);
    return result;
  }
}

export function hostLock(env: Env, hostId: string) {
  return env.HOST_LOCK.get(env.HOST_LOCK.idFromName(hostId));
}
