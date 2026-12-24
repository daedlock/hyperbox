// One message to Email Sending, and what its answer proves. Sending twice is the second worst that
// can happen, after losing mail: only an error that says for certain that nothing left is a refusal.

import { EmailMessage } from "cloudflare:email";
import type { Env } from "./env.ts";
import type { SetError } from "./jmap/method.ts";
import { addressList } from "./mime/addresses.ts";
import { binary } from "./mime/decode.ts";
import type { Field } from "./mime/fields.ts";
import { rewritten, split, values } from "./mime/fields.ts";
import { isInvitation } from "./mime/invitation.ts";
import { entity } from "./mime/parts.ts";
import { Inexpressible, structured } from "./mime/structured.ts";

/** What Email Sending takes. */
export const MAX_MESSAGE = 25 * 1024 * 1024;
export const MAX_RECIPIENTS = 50;

type Argument = EmailMessage | EmailMessageBuilder;
/** The call's argument for one recipient. */
export type Each = (recipient: string) => EmailMessage;
/** A message as one call to Email Sending, or as one call for each recipient. */
export type Outgoing = Whole | { each: Each };
export interface Whole {
  whole: Argument;
  isInvitation: () => boolean;
}

/**
 * How a message from `address` goes out, or why it cannot. The raw send leaves the message as it is,
 * but takes one recipient, and a second call gives the same message a second Message-ID: the
 * answers to it would be in two threads. So a message to more people goes as fields. Only an
 * invitation goes as several raw sends: the fields cannot say it, and a calendar knows it by the
 * UID of its event, not by its Message-ID.
 */
export function outgoing(raw: Uint8Array, fields: Field[], address: string, recipients: string[]): Outgoing | SetError {
  const from = values(fields, "from").map(addressList);
  const sender = values(fields, "sender").map(addressList);
  const isOwn = (list: ReturnType<typeof addressList>) => list?.length === 1 && list[0].email.toLowerCase() === address.toLowerCase();
  if (from.length !== 1 || ![...from, ...sender].every(isOwn)) return { type: "forbiddenFrom", description: "The message is not from the address of this mailbox." };
  const parsed = () => entity(fields, binary(split(raw).body));
  if (recipients.length === 1) return { whole: rawSend(raw, fields)(recipients[0]), isInvitation: () => isInvitation(parsed()) };
  const message = parsed();
  if (isInvitation(message)) return { each: rawSend(raw, fields) };
  try {
    return { whole: structured(message, recipients), isInvitation: () => false };
  } catch (e) {
    if (!(e instanceof Inexpressible)) throw e;
    return { type: "invalidEmail", description: `${e.message} Cloudflare cannot send it to more than one person.` };
  }
}

/** The raw send of a message from one address, for any recipient. */
export function rawSend(raw: Uint8Array, fields: Field[]): Each {
  const [from] = addressList(values(fields, "from")[0])!;
  const bytes = withoutBcc(raw);
  const text = utf8(bytes);
  // Bytes that are not UTF-8 would change as text. A stream is read once.
  return (recipient) => new EmailMessage(from.email, recipient, text ?? new Response(bytes).body!);
}

/** Email Sending delivers a Bcc field of the message to everyone. */
function withoutBcc(raw: Uint8Array): Uint8Array {
  const { head, body } = split(raw);
  const kept = rewritten(head, "Bcc", null);
  const out = new Uint8Array(kept.length + body.length);
  out.set(kept);
  out.set(body, kept.length);
  return out;
}

function utf8(bytes: Uint8Array): string | null {
  try {
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return null;
  }
}

/**
 * How a send ended: it left, with the Message-ID that Cloudflare gave it (null: the answer has none);
 * or it did not.
 */
export type End = Left | NotSent;
export interface Left {
  sentId: string | null;
  /** The one that it left to, when each recipient has a send. */
  recipient?: string;
}
export interface NotSent {
  /** Why nothing left; null when nobody knows whether it left. */
  refusal: SetError | null;
  /** Another recipient can have another end. */
  ofRecipient: boolean;
}

/** One call to Email Sending. After `wait` ms, when given, its end is not known. */
export async function attempt(env: Env, message: Argument, wait?: number): Promise<End> {
  try {
    return { sentId: await (wait === undefined ? send(env, message) : within(wait, send(env, message))) };
  } catch (e) {
    const refusal = refusalOf(e);
    const code = e instanceof Error && "code" in e ? e.code : "no code";
    if (!refusal) console.error("mailbox: a send has no known end:", code);
    return { refusal, ofRecipient: OF_RECIPIENT.has(code) };
  }
}

async function within<T>(ms: number, work: Promise<T>): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | null = null;
  const end = new Promise<never>((_, reject) => (timer = setTimeout(() => reject(new Error("no answer in time")), ms)));
  try {
    return await Promise.race([work, end]);
  } finally {
    clearTimeout(timer);
  }
}

/** The Message-ID that the message left with, with its brackets; null when the answer has none. */
async function send(env: Env, message: Argument): Promise<string | null> {
  const { messageId } = (await env.EMAIL.send(message as EmailMessage)) ?? {};
  return typeof messageId === "string" && /^<[\x21-\x3b\x3d\x3f-\x7e]{1,900}>$/.test(messageId) ? messageId : null;
}

/** The errors of Email Sending that come before a message leaves, as the client's kinds: `rateLimit` is tried again, the others are not. */
const REFUSALS: Record<string, string> = {
  E_VALIDATION_ERROR: "invalidEmail",
  E_FIELD_MISSING: "invalidEmail",
  E_TOO_MANY_ATTACHMENTS: "invalidEmail",
  E_HEADER_NOT_ALLOWED: "invalidEmail",
  E_HEADER_USE_API_FIELD: "invalidEmail",
  E_HEADER_VALUE_INVALID: "invalidEmail",
  E_HEADER_VALUE_TOO_LONG: "invalidEmail",
  E_HEADER_NAME_INVALID: "invalidEmail",
  E_HEADERS_TOO_LARGE: "invalidEmail",
  E_HEADERS_TOO_MANY: "invalidEmail",
  E_TOO_MANY_RECIPIENTS: "tooManyRecipients",
  E_CONTENT_TOO_LARGE: "tooLarge",
  E_SENDER_NOT_VERIFIED: "forbiddenFrom",
  E_SENDER_DOMAIN_NOT_AVAILABLE: "forbiddenToSend",
  E_SENDER_DOMAIN_NOT_CONFIGURED: "forbiddenToSend",
  E_ACCOUNT_SUSPENDED: "forbiddenToSend",
  E_RECIPIENT_NOT_ALLOWED: "forbiddenToSend",
  E_RECIPIENT_PLAN_RESTRICTED: "forbiddenToSend",
  E_RECIPIENT_SUPPRESSED: "invalidRecipients",
  E_EMAIL_SENDING_NOT_READY: "rateLimit",
  E_RATE_LIMIT_EXCEEDED: "rateLimit",
  E_DAILY_LIMIT_EXCEEDED: "rateLimit",
};

/**
 * The errors that can be of one recipient only. An address that Cloudflare cannot read is a
 * validation error, and a delivery fails also when the recipient's own server refuses it.
 */
const OF_RECIPIENT = new Set<unknown>(["E_DELIVERY_FAILED", "E_RECIPIENT_SUPPRESSED", "E_RECIPIENT_NOT_ALLOWED", "E_RECIPIENT_PLAN_RESTRICTED", "E_VALIDATION_ERROR"]);

/**
 * The refusal that an error proves; null when the message may have left. E_DELIVERY_FAILED and
 * E_INTERNAL_SERVER_ERROR are such: some of the recipients can have it. So is any new code.
 */
function refusalOf(e: unknown): SetError | null {
  const code = e instanceof Error && "code" in e ? e.code : undefined;
  if (typeof code === "string" && Object.hasOwn(REFUSALS, code)) return refusal(REFUSALS[code], code);
  // The documented error of an argument that is not of the right form; it has no code.
  return e instanceof TypeError && code === undefined ? refusal("invalidEmail", "TypeError") : null;
}

/** Cloudflare's own text can name an address, so only its code goes on. */
function refusal(type: string, code: string): SetError {
  return {
    type,
    description: `Cloudflare refused the message (${code}).`,
    ...(type === "tooLarge" ? { maxSize: MAX_MESSAGE } : {}),
    ...(type === "tooManyRecipients" ? { maxRecipients: MAX_RECIPIENTS } : {}),
  };
}
