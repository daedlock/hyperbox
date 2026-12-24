// The alarm's work: what a failure left between the Durable Object and R2. Each item that fails
// waits longer and is tried again, for ever: the runtime gives up on an alarm that throws, so one
// bad object must not end the work. A message is put off before it is read, not after it failed:
// the runtime can stop the Durable Object in the middle (time, memory), which no `catch` sees, and
// the next alarm must begin with the others.

import { objectKey } from "./blobs.ts";
import type { Env } from "./env.ts";
import { sendRest } from "./fanout.ts";
import { Reader } from "./message.ts";
import { rewriteCopy } from "./sent.ts";
import type { Store, Waiting } from "./store.ts";

/** Deliveries, and Sent copies, for one alarm: each one is read from R2 whole. */
const MESSAGES = 5;
const OBJECTS = 100;
const MINUTE = 60_000;
/** No send of the alarm begins after this: the runtime ends an alarm after 15 minutes. */
const SENDING = 5 * MINUTE;
/**
 * The longest wait between two tries of a message that goes to several people. A send with no known
 * end stops a try, so in the day that the tries go on there is one for each of 50 recipients.
 */
const FANOUT_WAIT = 25 * MINUTE;
/**
 * A delivery with no object in R2 after a day never came: its Worker ended long ago and told the
 * sender to try again. Before that, the write can still be on its way.
 */
const LOST_AFTER = 24 * 3600;

export async function sweep(store: Store, env: Env): Promise<void> {
  await recoverDeliveries(store, env);
  await rewriteCopies(store, env);
  store.expireUploads();
  await deleteGarbage(store, env);
  // The last one, as it can take minutes.
  await sendToTheRest(store, env);
}

/** Bytes that came to R2 and never became an Email become one now: they are never deleted here. */
async function recoverDeliveries(store: Store, env: Env): Promise<void> {
  for (const delivery of store.dueDeliveries(MESSAGES)) {
    store.postponeDelivery(delivery.blob, later(delivery));
    await store.saved();
    try {
      const object = await env.MAIL.get(objectKey(delivery.blob));
      if (object) {
        const reader = new Reader();
        await object.body.pipeThrough(reader.through()).pipeTo(new WritableStream());
        store.endDelivery(delivery, await reader.described(delivery));
      } else if (Date.now() / 1000 - delivery.received > LOST_AFTER) {
        store.dropDelivery(delivery.blob);
      }
    } catch (e) {
      failed("a delivery was not recovered", e);
    }
  }
}

/** Copies that did not get their new Message-ID at the send. */
async function rewriteCopies(store: Store, env: Env): Promise<void> {
  for (const copy of store.dueCopies(MESSAGES)) {
    store.postponeCopy(copy.messageId, later(copy));
    await store.saved();
    try {
      await rewriteCopy(store, env, copy);
    } catch (e) {
      failed("a Sent copy was not rewritten", e);
    }
  }
}

/** Messages whose first copy left go to the rest of their recipients. */
async function sendToTheRest(store: Store, env: Env): Promise<void> {
  const stop = Date.now() + SENDING;
  for (let fanout; Date.now() < stop && (fanout = store.dueFanout()); ) {
    const { messageId, tries, until } = fanout;
    if (!fanout.accepted) {
      // No copy is known to have left. A late end can still say so; after that only the person sends again.
      if (Date.now() < until) store.postponeFanout(messageId, 0, until);
      else store.dropFanout(messageId);
      continue;
    }
    const wait = later(fanout);
    // The last try is at the end of the time.
    store.postponeFanout(messageId, tries + 1, Date.now() < until ? Math.min(Date.now() + Math.min(wait, FANOUT_WAIT), until) : Date.now() + wait);
    await store.saved();
    try {
      await sendRest(store, env, fanout, stop);
    } catch (e) {
      failed("a message did not go to the rest of its recipients", e);
    }
  }
}

async function deleteGarbage(store: Store, env: Env): Promise<void> {
  const garbage = store.dueGarbage(OBJECTS);
  if (garbage.length === 0) return;
  try {
    await env.MAIL.delete(garbage.map((g) => objectKey(g.blob)));
    store.dropGarbage(garbage.map((g) => g.blob));
  } catch (e) {
    failed("objects were not deleted", e);
    for (const g of garbage) store.postponeGarbage(g.blob, later(g));
  }
}

/** 1, 2, 4 … minutes, at most 6 hours. */
function later({ tries }: Pick<Waiting, "tries">): number {
  return Math.min(2 ** Math.min(tries, 10), 360) * MINUTE;
}

function failed(what: string, e: unknown): void {
  console.error(`mailbox: ${what}:`, e instanceof Error ? e.message : String(e));
}
