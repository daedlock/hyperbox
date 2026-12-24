// What the mailbox keeps of a message beside its raw bytes: the header section, the preview, and
// the key that finds a second delivery of it. All of it comes from the first part of the message
// and a running hash, so a message is never whole in memory.

import type { Field } from "./mime/fields.ts";
import { first, HeaderEnd, messageIds, parseFields, split, values } from "./mime/fields.ts";
import { preview } from "./mime/preview.ts";
import type { Delivery } from "./receive.ts";

/** The first part of a message that is read for its header section and preview. */
export const HEAD_BYTES = 256 * 1024;
/** The most bytes of header section kept: a page of `maxObjectsInGet` Emails stays far under the 32 MB that the app reads. */
const MAX_HEADERS = 64 * 1024;
/** The most fields kept: the app reads the first 500. */
const MAX_FIELDS = 500;
/** The most characters kept of one field: a list of thousands of recipients. */
const MAX_FIELD = 16 * 1024;
/** Seconds between a delivery and a Date that can stand for its message: a clock that is not set is far away. */
const CLOCK_ERROR = 7 * 24 * 3600;
/** The ids that join a message to its thread; the newest references are the last. */
const MAX_REFERENCES = 50;

export interface Described {
  /** The header section, without the empty line. */
  headers: string;
  preview: string;
  /** What Cloudflare said of SPF, DKIM and DMARC. */
  authentication: string | null;
  /** Its own Message-ID and the ones it refers to: a thread's messages share one. */
  threadIds: string[];
  /** Two deliveries with one key are one message; null: it never counts as a second one. */
  deliveryKey: string | null;
}

/** What the header section and preview give, for a message that was not delivered. */
export function describe(start: Uint8Array): Omit<Described, "authentication" | "deliveryKey"> & { fields: Field[] } {
  const { head, body } = split(start);
  const fields = parseFields(head);
  const refs = [...messageIds(fields, "in-reply-to"), ...messageIds(fields, "references")];
  return {
    fields,
    headers: kept(fields).map((f) => `${f.name}:${f.value}`).join("\r\n"),
    preview: preview(fields, body),
    threadIds: [...new Set([...messageIds(fields, "message-id").slice(0, 1), ...refs.slice(-MAX_REFERENCES)])],
  };
}

/** Reads a delivered message as it streams past, on its way to R2 or back from it. */
export class Reader {
  #start: Uint8Array[] = [];
  #kept = 0;
  #end = new HeaderEnd();
  #inBody = false;
  #digest = new crypto.DigestStream("SHA-256");
  #body = this.#digest.getWriter();

  /** Passes the bytes on unchanged. */
  through(): TransformStream<Uint8Array, Uint8Array> {
    return new TransformStream({
      transform: async (chunk, controller) => {
        await this.#read(chunk);
        controller.enqueue(chunk);
      },
    });
  }

  async #read(chunk: Uint8Array): Promise<void> {
    if (this.#kept < HEAD_BYTES) {
      // A copy: the chunk's memory belongs to the stream.
      const part = chunk.slice(0, HEAD_BYTES - this.#kept);
      this.#start.push(part);
      this.#kept += part.length;
    }
    let from = 0;
    if (!this.#inBody) {
      from = this.#end.feed(chunk);
      if (from < 0) return;
      this.#inBody = true;
    }
    if (from < chunk.length) await this.#body.write(chunk.slice(from));
  }

  /** After the last byte. */
  async described(delivery: Pick<Delivery, "recipient" | "received">): Promise<Described> {
    await this.#body.close();
    const bodyHash = hex(await this.#digest.digest);
    const start = new Uint8Array(this.#kept);
    let at = 0;
    for (const part of this.#start) {
      start.set(part, at);
      at += part.length;
    }
    const { fields, ...message } = describe(start);
    return { ...message, authentication: authentication(fields), deliveryKey: this.#inBody ? await deliveryKey(fields, delivery, bodyHash) : null };
  }
}

/**
 * The same for each try of one delivery, and different for two mails. A try can add its own trace
 * fields, so the raw bytes are no key; a broken program can give one Message-ID to all its mail, so
 * the Message-ID is none either. The key is the envelope recipient, the body, and every field that
 * says what the message is and how it reads: a machine that sends the same text each night with one
 * Message-ID gives each its Date, and a forged copy with another type does not hide the real mail.
 *
 * Without a Message-ID only the Date tells two such mails apart, so it must come from a clock that
 * is right. With neither, no mail is ever taken for a second delivery: to show one twice is better
 * than to lose one.
 */
async function deliveryKey(fields: Field[], { recipient, received }: Pick<Delivery, "recipient" | "received">, bodyHash: string): Promise<string | null> {
  const dated = Math.abs(Date.parse(first(fields, "date") ?? "") / 1000 - received) <= CLOCK_ERROR;
  if (!first(fields, "message-id") && !dated) return null;
  const parts = [recipient.toLowerCase(), bodyHash, ...[...NEEDED].map((name) => values(fields, name))];
  return hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(parts))));
}

/** Cloudflare puts its own result first; one with another id came with the message and proves nothing. */
function authentication(fields: Field[]): string | null {
  const value = first(fields, "authentication-results");
  return value && /^mx\.cloudflare\.net[\s;]/i.test(value) ? value.slice(0, MAX_FIELD) : null;
}

/**
 * The fields that say what a message is and how it reads. They stay when a section is too long. The
 * servers on the way do not write them, so each try of one delivery has the same.
 */
const NEEDED = new Set([
  "from", "sender", "reply-to", "to", "cc", "bcc", "subject", "date", "message-id", "in-reply-to", "references",
  "content-type", "content-transfer-encoding", "content-disposition", "list-id", "list-unsubscribe", "list-unsubscribe-post", "auto-submitted", "precedence",
]);

function kept(fields: Field[]): Field[] {
  const encoder = new TextEncoder();
  let room = MAX_HEADERS;
  const chosen = new Set<Field>();
  const take = (field: Field) => {
    const size = encoder.encode(`${field.name}:${field.value}\r\n`).length;
    if (size > room || chosen.size === MAX_FIELDS) return;
    room -= size;
    chosen.add(field);
  };
  const short = fields.map((f) => ({ name: f.name, value: shortened(f.value) }));
  for (const field of short) if (NEEDED.has(field.name.toLowerCase())) take(field);
  for (const field of short) if (!chosen.has(field)) take(field);
  return short.filter((f) => chosen.has(f));
}

/** A value of at most MAX_FIELD characters, cut after a whole address or word. */
function shortened(value: string): string {
  if (value.length <= MAX_FIELD) return value;
  const cut = value.slice(0, MAX_FIELD);
  const comma = cut.lastIndexOf(",");
  const end = comma > MAX_FIELD - 1000 ? comma : cut.lastIndexOf(" ");
  return (end > 0 ? cut.slice(0, end) : cut).trimEnd().toWellFormed();
}

function hex(bytes: ArrayBuffer): string {
  return Array.from(new Uint8Array(bytes), (x) => x.toString(16).padStart(2, "0")).join("");
}
