// Sending (RFC 8621 §6, §7): the one identity, and EmailSubmission/set. The client imports the
// message as a draft and submits it in one request, and it keeps one Message-ID for the message over
// every try. So the send record (store.ts) is by that Message-ID:
//
// 1. A message that was sent is never sent again; the answer is success, with the same Email.
// 2. The record is on disk before the call to Email Sending.
// 3. A refusal is a SetError: nothing left, and the client can say why, or try again (`rateLimit`,
//    `serverFail`).
// 4. An end that proves nothing is the method error `serverFail`, not a SetError: the client then
//    says that the message may have left and does not try again by itself. The next submission is
//    the person's own choice, and it sends.
//
// A message that goes as one send for each recipient is sent when the first copy left; the alarm has
// the rest (fanout.ts).

import { objectKey } from "../blobs.ts";
import { sendFirst, sendWhole } from "../fanout.ts";
import { isAddress } from "../mime/addresses.ts";
import { oneLine, wordsDecoded } from "../mime/decode.ts";
import { first, messageId, parseFields, split } from "../mime/fields.ts";
import type { Outgoing } from "../send.ts";
import { MAX_MESSAGE, MAX_RECIPIENTS, outgoing } from "../send.ts";
import { rewriteCopy } from "../sent.ts";
import type { Email, Store } from "../store.ts";
import { updateEmail } from "./email.ts";
import { emailId, emailNum, stateOf } from "./ids.ts";
import type { Context, Json, SetError } from "./method.ts";
import { check, checkSet, invalid, isObject, MethodError, objects, wantedIds, wantedProperties } from "./method.ts";
import { ACCOUNT, SESSION_STATE } from "./session.ts";

const IDENTITY = "me";
const IDENTITY_PROPERTIES = ["id", "name", "email", "replyTo", "bcc", "textSignature", "htmlSignature", "mayDelete"];
/** The longest that an answer waits for the rewrite of the Sent copy; the message has left by then. */
const COPY_WAIT = 10_000;
/** The most characters of a subject that the notice of a send names. */
const MAX_SUBJECT = 200;

export function getIdentities(args: Json, { env }: Context): Json {
  check(args, ["ids", "properties"]);
  const properties = wantedProperties(args, IDENTITY_PROPERTIES);
  const ids = wantedIds(args) ?? [IDENTITY];
  const identity: Json = { id: IDENTITY, name: "", email: env.MAILBOX_ADDRESS, replyTo: null, bcc: null, textSignature: "", htmlSignature: "", mayDelete: false };
  return {
    accountId: ACCOUNT,
    state: SESSION_STATE,
    list: ids.includes(IDENTITY) ? [Object.fromEntries(Object.entries(identity).filter(([name]) => properties.has(name)))] : [],
    notFound: ids.filter((id) => id !== IDENTITY),
  };
}

export async function submit(args: Json, ctx: Context): Promise<Json> {
  check(args, ["ifInState", "create", "onSuccessUpdateEmail"]);
  const { store } = ctx;
  const creates = objects(args, "create");
  const patches = new Map(objects(args, "onSuccessUpdateEmail"));
  const oldState = stateOf(store);
  checkSet(args, oldState, creates.length);
  // An unknown end is the end of the whole call, so a call has one message.
  if (creates.length > 1) throw new MethodError("requestTooLarge", "One call sends one message.");
  for (const [id, patch] of patches) if (!isObject(patch) || !creates.some(([c]) => id === `#${c}`)) throw invalid("onSuccessUpdateEmail must have a patch for a message of this call.");

  const answer = (more: Json) => ({ accountId: ACCOUNT, oldState, newState: stateOf(store), created: null, updated: null, destroyed: null, notCreated: null, notUpdated: null, notDestroyed: null, ...more });
  if (creates.length === 0) return answer({});
  const [[creationId, wanted]] = creates;
  const patch = patches.get(`#${creationId}`);
  const before = stateOf(store);
  const result = await submitOne(ctx, wanted, patch);
  if ("type" in result) return answer({ notCreated: { [creationId]: result } });
  if (patch !== undefined) {
    const id = emailId(result.email);
    ctx.also("Email/set", {
      accountId: ACCOUNT,
      oldState: before,
      newState: stateOf(store),
      created: null,
      updated: result.notUpdated ? null : { [id]: null },
      destroyed: null,
      notCreated: null,
      notUpdated: result.notUpdated ? { [id]: result.notUpdated } : null,
      notDestroyed: null,
    });
  }
  const id = `s${result.email}`;
  ctx.created.set(creationId, id);
  return answer({ created: { [creationId]: { id, undoStatus: "final" } } });
}

interface Sent {
  /** The Email that is the message's copy now. */
  email: number;
  /** Why the patch was not made. */
  notUpdated: SetError | null;
}

async function submitOne(ctx: Context, wanted: unknown, patch: unknown): Promise<Sent | SetError> {
  const { store, created } = ctx;
  if (!isObject(wanted)) return { type: "invalidProperties" };
  const given = wanted.emailId;
  const num = emailNum(typeof given === "string" && given.startsWith("#") ? created.get(given.slice(1)) : given);
  const [email] = num === null ? [] : store.emails([num], false);
  if (!email) return noEmail();
  const result = await submitEmail(ctx, email, wanted, patch);
  if ("type" in result) return result;
  try {
    const [now] = store.emails([result.email], false);
    if (now) ctx.changed(emailId(email.num), { id: emailId(now.num), blobId: now.blob, size: now.size });
  } catch (e) {
    failed("the copy of a sent message", e);
  }
  return result;
}

async function submitEmail(ctx: Context, email: Email, wanted: Json, patch: unknown): Promise<Sent | SetError> {
  const { store, env } = ctx;
  // Before any refusal: the client destroys the Email of a refused submission, and this one is the
  // copy of a message that left.
  const earlier = store.sendOf(email.num);
  if (earlier && earlier.state !== "unknown") return again(store, earlier.messageId, email.num, patch);

  const recipients = recipientsOf(wanted, env.MAILBOX_ADDRESS);
  if (!Array.isArray(recipients)) return recipients;
  const message = await prepared(ctx, email, recipients);
  if ("type" in message) return message;

  const { id, subject, out } = message;
  const started = Date.now();
  const begin = store.beginSend(id, email.num, started, "each" in out ? { blob: email.blob, subject, recipients } : null);
  if (begin === "known") return again(store, id, email.num, patch);
  if (begin === "gone") return noEmail();
  await store.saved();
  if ("each" in out) await ctx.arm();
  const end = "each" in out ? await sendFirst(store, env, id, started, out.each) : await sendWhole(store, env, id, started, out, recipients);
  if (end === "known") return again(store, id, email.num, patch);
  if (!("sentId" in end)) {
    if (!end.refusal) {
      store.sendUnknown(id, started);
      throw unconfirmed();
    }
    store.sendRefused(id, started);
    return end.refusal;
  }
  // The message left: whatever fails from here on, the answer says so.
  const sent: Sent = { email: email.num, notUpdated: { type: "serverFail" } };
  try {
    sent.notUpdated = store.transaction(() => {
      store.sent(id, email.num, end.sentId);
      if ("each" in out) store.takeOver(id, end.recipient ?? null, end.sentId);
      return patch === undefined ? null : updateEmail(store, emailId(email.num), patch);
    });
  } catch (e) {
    failed("the record of a sent message", e);
    // With no record nobody sends to the rest of the recipients.
    if ("each" in out) throw unconfirmed();
    return sent;
  }
  try {
    if ("each" in out) await ctx.arm();
    await copied(ctx, id);
    // The copy can be a new Email (store.ts, replaceCopy).
    sent.email = store.sendBy(id)?.email ?? sent.email;
  } catch (e) {
    failed("the copy of a sent message", e);
  }
  return sent;
}

function noEmail(): SetError {
  return { type: "invalidProperties", properties: ["emailId"], description: "There is no such Email." };
}

function unconfirmed(): MethodError {
  return new MethodError("serverFail", "The message may have left.");
}

/** A submission of a message that was sent or is on its way. */
function again(store: Store, id: string, num: number, patch: unknown): Sent {
  const { state, email } = store.sendBy(id)!;
  if (email !== num && (state !== "sent" || store.emails([email], false).length > 0)) {
    // Two requests imported it at the same moment: one copy stays.
    store.dropDraft(num);
    num = email;
  }
  if (state !== "sent") throw unconfirmed();
  if (email === num) return { email, notUpdated: null };
  // The person deleted the copy since, and the client brought a new one.
  return store.transaction(() => {
    store.adoptCopy(id, num);
    return { email: num, notUpdated: patch === undefined ? null : updateEmail(store, emailId(num), patch) };
  });
}

/** The envelope's recipients, each once. */
function recipientsOf(wanted: Json, address: string): string[] | SetError {
  if (wanted.identityId !== IDENTITY) return { type: "invalidProperties", properties: ["identityId"] };
  const { envelope } = wanted;
  const emailOf = (v: unknown) => (isObject(v) && typeof v.email === "string" && Object.keys(isObject(v.parameters) ? v.parameters : {}).length === 0 ? v.email : null);
  const from = isObject(envelope) ? emailOf(envelope.mailFrom) : null;
  if (!isObject(envelope) || from === null || !Array.isArray(envelope.rcptTo)) return { type: "invalidProperties", properties: ["envelope"] };
  if (from.toLowerCase() !== address.toLowerCase()) return { type: "forbiddenMailFrom", description: "The sender is not the address of this mailbox." };
  const recipients = new Map<string, string>();
  for (const one of envelope.rcptTo) {
    const email = emailOf(one);
    if (email === null || !isAddress(email)) return { type: "invalidRecipients" };
    if (!recipients.has(email.toLowerCase())) recipients.set(email.toLowerCase(), email);
  }
  if (recipients.size === 0) return { type: "noRecipients" };
  return recipients.size > MAX_RECIPIENTS ? { type: "tooManyRecipients", maxRecipients: MAX_RECIPIENTS } : [...recipients.values()];
}

/** The message as Email Sending takes it, its Message-ID and its subject as text; or why it cannot go. */
async function prepared({ env }: Context, email: Email, recipients: string[]): Promise<{ id: string; subject: string; out: Outgoing } | SetError> {
  if (email.size > MAX_MESSAGE) return { type: "tooLarge", maxSize: MAX_MESSAGE };
  let raw: Uint8Array;
  try {
    const object = await env.MAIL.get(objectKey(email.blob));
    if (!object) throw new Error("a blob has no object in R2");
    raw = new Uint8Array(await object.arrayBuffer());
  } catch (e) {
    failed("a message to send", e);
    return { type: "serverFail" };
  }
  const fields = parseFields(split(raw).head);
  const id = messageId(fields);
  if (id === null) return { type: "invalidEmail", description: "The message has no Message-ID, so a second try could send it twice." };
  const out = outgoing(raw, fields, env.MAILBOX_ADDRESS, recipients);
  if ("type" in out) return out;
  return { id, subject: [...oneLine(wordsDecoded(first(fields, "subject") ?? "")).trim()].slice(0, MAX_SUBJECT).join(""), out };
}

/** The Sent copy gets its new Message-ID before the client sees it, when that is quick; else the alarm does it. */
async function copied({ store, env }: Context, id: string): Promise<void> {
  const copy = store.copyOf(id);
  if (!copy) return;
  const work = rewriteCopy(store, env, copy).catch((e) => failed("a Sent copy", e));
  let timer: ReturnType<typeof setTimeout> | null = null;
  await Promise.race([work, new Promise((done) => (timer = setTimeout(done, COPY_WAIT)))]);
  clearTimeout(timer);
}

function failed(what: string, e: unknown): void {
  console.error(`mailbox: ${what}:`, e instanceof Error ? e.message : String(e));
}
