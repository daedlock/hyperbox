// Receiving: Email Routing calls `email()` once for each envelope recipient. Losing mail is the
// worst that can happen, so the order is fixed:
//
// 1. The Durable Object records that a delivery is on its way.
// 2. The raw bytes go to R2.
// 3. The Durable Object stores the Email and clears the record, in one transaction.
//
// Any failure throws, and the sender tries again: `setReject` would refuse the mail for good. When
// step 3 fails after step 2, the record is still there and the alarm finishes the work (sweep.ts);
// whichever of the two comes second finds the mail there and adds nothing (store.ts).

import { newBlob, put } from "./blobs.ts";
import type { Env } from "./env.ts";
import { mailbox } from "./env.ts";
import { Reader } from "./message.ts";

/** One delivery, from the envelope. */
export interface Delivery {
  blob: string;
  sender: string;
  recipient: string;
  size: number;
  /** Unix seconds. */
  received: number;
}

export async function receive(message: ForwardableEmailMessage, env: Env): Promise<void> {
  const delivery: Delivery = {
    blob: newBlob(),
    sender: message.from,
    recipient: message.to,
    size: message.rawSize,
    received: Math.floor(Date.now() / 1000),
  };
  const box = mailbox(env);
  await box.beginDelivery(delivery);
  const reader = new Reader();
  await put(env, delivery.blob, message.raw.pipeThrough(reader.through()), delivery.size);
  await box.endDelivery(delivery, await reader.described(delivery));
}
