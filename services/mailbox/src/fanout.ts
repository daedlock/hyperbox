// A message that goes as one raw send for each recipient (send.ts): an invitation. The mailbox does
// what a mail server does:
//
// 1. Each recipient has a row (store.ts), which is on disk before the send.
// 2. The first copy that leaves decides the answer. Until then an end is the end of the whole
//    message, as for one recipient: a refusal means that nothing left, an unknown end is unconfirmed.
// 3. After it the answer is success, and the alarm sends the rest at once. What Cloudflare does not
//    take now, a limit for one, goes later, for at most a day.
// 4. A recipient whose send has no known end never gets a second one from here. The person hears of
//    each recipient that did not get the message, or perhaps did not, in one notice.
// 5. Each recipient gets its invitations in the order that the person sent them: a calendar that
//    hears first of the cancellation would add the meeting after it.

import { newBlob, objectKey, put } from "./blobs.ts";
import type { Env } from "./env.ts";
import { describe } from "./message.ts";
import { parseFields, split } from "./mime/fields.ts";
import { notice } from "./notice.ts";
import type { Each, End, NotSent, Whole } from "./send.ts";
import { attempt, rawSend } from "./send.ts";
import type { Fanout, Store } from "./store.ts";

/**
 * No further send begins in the client's request after this, and one of an earlier message takes no
 * longer: the client waits 60 seconds for an answer, and the Sent copy can take 10 of them
 * (jmap/submission.ts).
 */
const REQUEST_TIME = 20_000;
/** The longest wait of the alarm for the end of one send: one that hangs does not hold up the others. */
const SEND_TIME = 60_000;
const MINUTE = 60_000;

/** An earlier message did not go to the recipient yet. A later try can work. */
const HELD: NotSent = { refusal: { type: "serverFail", description: "An earlier invitation to this person did not leave yet." }, ofRecipient: true };

/** The send of a message that is one call. An invitation goes after the earlier ones to its recipient. */
export async function sendWhole(store: Store, env: Env, messageId: string, started: number, message: Whole, recipients: string[]): Promise<End> {
  if (recipients.length === 1 && store.earlier(messageId, recipients[0]) && message.isInvitation()) {
    const held = await heldInRequest(store, env, messageId, recipients[0], started);
    if (held) return held;
  }
  return attempt(env, message.whole);
}

/**
 * Sends in the client's request until a copy left. A recipient that Cloudflare refuses for good does
 * not stop the others. When the time of the request is over the message counts as sent, with no
 * recipient that has it yet. `known`: an earlier try of the message had success meanwhile.
 */
export async function sendFirst(store: Store, env: Env, messageId: string, started: number, each: Each): Promise<End | "known"> {
  let refused: NotSent | null = null;
  for (const { address } of store.recipients(messageId)) {
    const held = await heldInRequest(store, env, messageId, address, started);
    // A try that took so long that the person began another one stops here.
    if (!store.isTrying(messageId, started)) break;
    if (refused && Date.now() - started >= REQUEST_TIME) return { sentId: null };
    if (held) return held;
    store.claim(messageId, address, started);
    await store.saved();
    const end = await attempt(env, each(address));
    if ("sentId" in end) return { ...end, recipient: address };
    const known = isKnown(store, messageId);
    // At a limit the recipient waits for the alarm, when the alarm has the message by now.
    store.endTry(messageId, address, started, !end.refusal ? "unknown" : known && isLimit(end) ? "waiting" : "refused");
    if (!end.refusal || !end.ofRecipient) return known ? "known" : end;
    refused = end;
  }
  return isKnown(store, messageId) || !refused ? "known" : refused;
}

function isKnown(store: Store, messageId: string): boolean {
  return store.sendBy(messageId)?.state === "sent";
}

/** Why the message cannot go to this recipient in this request, as a refusal: nothing of it left. */
async function heldInRequest(store: Store, env: Env, messageId: string, address: string, started: number): Promise<NotSent | null> {
  try {
    const held = await sendEarlier(store, env, messageId, address, REQUEST_TIME, started + REQUEST_TIME);
    return held && (held.refusal ? held : HELD);
  } catch (e) {
    console.error("mailbox: an earlier message did not go to a recipient:", e instanceof Error ? e.message : String(e));
    return HELD;
  }
}

/**
 * Sends to the recipient what still goes to it from the messages before this one, oldest first. Null
 * when there is no more, else why not: no send begins after `stop` (Unix ms).
 */
async function sendEarlier(store: Store, env: Env, messageId: string, address: string, wait: number, stop: number): Promise<NotSent | null> {
  for (let earlier; (earlier = store.earlier(messageId, address)); ) {
    if (!earlier.ready || Date.now() >= stop) return HELD;
    const end = await sendOne(store, env, earlier.messageId, earlier.address, await copies(env, earlier.blob), wait);
    if (end && isOfAll(end)) return end;
    // Cloudflare takes messages again, so the others of that message do not wait longer.
    if (end && "sentId" in end) store.postponeFanout(earlier.messageId, 0, Date.now());
  }
  return null;
}

/** The raw send of a message in R2, for any recipient. */
async function copies(env: Env, blob: string): Promise<Each> {
  const object = await env.MAIL.get(objectKey(blob));
  if (!object) throw new Error("a message to send has no object in R2");
  const raw = new Uint8Array(await object.arrayBuffer());
  return rawSend(raw, parseFields(split(raw).head));
}

/** One send of a message whose first copy left. Null when the recipient does not wait any more. */
async function sendOne(store: Store, env: Env, messageId: string, address: string, each: Each, wait: number): Promise<End | null> {
  const started = Date.now();
  if (!store.claim(messageId, address, started)) return null;
  await store.saved();
  const end = await attempt(env, each(address), wait);
  if ("sentId" in end) store.sentTo(messageId, address, end.sentId);
  else store.endTry(messageId, address, started, !end.refusal ? "unknown" : isLimit(end) ? "waiting" : "refused");
  return end;
}

function isLimit({ refusal }: NotSent): boolean {
  return refusal?.type === "rateLimit";
}

/** Cloudflare has a limit or a failure, so other recipients would get the same end. */
function isOfAll(end: End): end is NotSent {
  return !("sentId" in end) && (end.refusal ? isLimit(end) : !end.ofRecipient);
}

/**
 * The alarm's part: sends to the recipients that wait, until `stop` (Unix ms). When each one has an
 * end, the person hears of the bad ones and the message is done. The caller has put it off already.
 */
export async function sendRest(store: Store, env: Env, fanout: Fanout, stop: number): Promise<void> {
  const last = Date.now() >= fanout.until;
  try {
    await sendWaiting(store, env, fanout, stop);
  } finally {
    if (last) store.giveUp(fanout.messageId);
  }
  const recipients = store.recipients(fanout.messageId);
  if (recipients.some((r) => r.state === "waiting" || r.state === "sending")) return;
  if (recipients.every((r) => r.state === "sent")) return store.endFanout(fanout.messageId, null);
  const raw = notice(fanout, recipients, env.MAILBOX_ADDRESS);
  const blob = newBlob();
  store.beginUpload(blob, raw.length);
  await put(env, blob, new Response(raw).body!, raw.length);
  store.endFanout(fanout.messageId, { ...describe(raw), blob, size: raw.length, received: Math.floor(Date.now() / 1000), mailboxes: ["inbox"], keywords: [], draftId: null });
}

async function sendWaiting(store: Store, env: Env, { messageId, blob, until }: Fanout, stop: number): Promise<void> {
  const waiting = store.recipients(messageId).filter((r) => r.state === "waiting");
  if (waiting.length === 0) return;
  const each = await copies(env, blob);
  let left = false;
  for (const { address } of waiting) {
    if (Date.now() >= stop) return store.postponeFanout(messageId, 0, Date.now());
    const held = await sendEarlier(store, env, messageId, address, SEND_TIME, stop);
    const end = held ?? (await sendOne(store, env, messageId, address, each, SEND_TIME));
    if (end && isOfAll(end)) {
      // The waits grow only while nothing leaves.
      if (left) store.postponeFanout(messageId, 1, Math.min(Date.now() + MINUTE, until));
      return;
    }
    left ||= end !== null && "sentId" in end;
  }
}
