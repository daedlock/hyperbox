// The ids and states that clients see, and what they mean in the store. An Email's id is `m` and
// its number, a thread's is `t` and the number of its first Email.

import type { Store } from "../store.ts";

export const emailId = (num: number) => `m${num}`;
export const threadId = (num: number) => `t${num}`;

/** The Email's number, or null for text that is no id of this server. */
export function emailNum(id: unknown): number | null {
  return typeof id === "string" && /^m[1-9]\d{0,14}$/.test(id) ? Number(id.slice(1)) : null;
}

/** The change sequence, for this store only: `<epoch>-<number>`. */
export function stateOf(store: Store, seq = store.seq()): string {
  return `${store.epoch}-${seq}`;
}

/** The number in a state that this store gave, or null: another store's, or one not reached yet. */
export function seqOf(store: Store, state: unknown): number | null {
  const m = typeof state === "string" ? /^([0-9a-f]+)-(\d{1,15})$/.exec(state) : null;
  return m && m[1] === store.epoch && Number(m[2]) <= store.seq() ? Number(m[2]) : null;
}

/** Unix seconds as a UTCDate (RFC 8620 §1.4): no zero fraction. */
export function utcDate(seconds: number): string {
  return new Date(seconds * 1000).toISOString().replace(".000Z", "Z");
}

/** A UTCDate as the first whole Unix second that is not before it, or null. */
export function secondsOf(date: unknown): number | null {
  if (typeof date !== "string" || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d{1,9})?Z$/.test(date)) return null;
  const ms = Date.parse(date);
  return Number.isNaN(ms) ? null : Math.ceil(ms / 1000);
}
