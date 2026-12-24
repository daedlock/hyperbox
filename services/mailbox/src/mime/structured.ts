// A MIME message as the fields of Email Sending's structured send, which writes the MIME anew. Only
// a message that means the same after that goes this way: the forms that Hyperbox and other mail
// programs write for text, HTML, inline images and files. Any other form, a signed message for
// one, is an `Inexpressible`: a damaged message is never sent.

import type { Address } from "./addresses.ts";
import { addressList } from "./addresses.ts";
import { binary, charsetDecoded, exactlyDecoded, exactText, oneLine, unbinary, wordsDecoded } from "./decode.ts";
import type { Field } from "./fields.ts";
import { first, messageIds, parameters, values } from "./fields.ts";
import type { Entity } from "./parts.ts";
import { children } from "./parts.ts";

export class Inexpressible extends Error {}

/** The longest value of a custom header, in bytes. */
const MAX_VALUE = 2048;
/** `mixed`, `alternative`, `related`, `alternative`: no form that is read here is deeper. */
const MAX_DEPTH = 4;
/**
 * The custom headers that Email Sending takes, beside `X-*`. It writes the fields of the format
 * itself (Date, Message-ID, MIME-Version, Content-*). A field that is in neither says nothing of
 * the message's text, User-Agent for one, and stays behind.
 */
const HEADERS = new Set([
  "in-reply-to", "references", "thread-index", "thread-topic", "list-unsubscribe", "list-unsubscribe-post", "list-id", "list-archive",
  "list-help", "list-owner", "list-post", "list-subscribe", "precedence", "auto-submitted", "content-language", "keywords", "comments",
  "importance", "priority", "sensitivity", "organization", "expires", "reply-by", "archived-at",
]);

interface Content {
  text: string | null;
  html: string | null;
  attachments: EmailAttachment[];
}

/**
 * The message for `recipients`, the envelope's. The ones that To and Cc do not name are Bcc. An
 * address of To or Cc that the envelope leaves out cannot stay: the structured send would mail it.
 */
export function structured(message: Entity, recipients: string[]): EmailMessageBuilder {
  const { fields } = message;
  const left = new Map(recipients.map((r) => [r.toLowerCase(), r]));
  const named = (field: string) =>
    addresses(fields, field).filter(({ email }) => {
      if (left.delete(email.toLowerCase())) return true;
      if (recipients.some((r) => r.toLowerCase() === email.toLowerCase())) return false;
      throw new Inexpressible(`${field} names an address that the envelope does not.`);
    });
  const [to, cc] = [named("To"), named("Cc")];
  const [from] = addresses(fields, "From");
  const replyTo = addresses(fields, "Reply-To");
  if (replyTo.length > 1) throw new Inexpressible("Reply-To has more than one address.");

  const content: Content = { text: null, html: null, attachments: [] };
  read(message, content, 0);
  const { text, html, attachments } = content;
  return {
    from: written(from),
    ...(to.length > 0 ? { to: to.map(written) } : {}),
    ...(cc.length > 0 ? { cc: cc.map(written) } : {}),
    ...(left.size > 0 ? { bcc: [...left.values()] } : {}),
    ...(replyTo.length > 0 ? { replyTo: written(replyTo[0]) } : {}),
    subject: oneLine(wordsDecoded(first(fields, "subject") ?? "")),
    // One of the two must not be empty.
    ...(text || !html ? { text: text || "\r\n" } : {}),
    ...(html ? { html } : {}),
    headers: headers(fields),
    ...(attachments.length > 0 ? { attachments } : {}),
  } as EmailMessageBuilder;
}

function addresses(fields: Field[], name: string): Address[] {
  return values(fields, name.toLowerCase()).flatMap((value) => {
    const list = addressList(value);
    if (!list) throw new Inexpressible(`${name} is not a list of addresses.`);
    return list;
  });
}

/** An address object needs a name. */
function written({ name, email }: Address): string | EmailAddress {
  return name === "" ? email : { name, email };
}

function headers(fields: Field[]): Record<string, string> {
  const out = new Map<string, [name: string, value: string]>();
  for (const { name } of fields) {
    const key = name.toLowerCase();
    if (out.has(key) || !(HEADERS.has(key) || key.startsWith("x-"))) continue;
    const value = key === "references" || key === "in-reply-to" ? references(fields, key) : first(fields, key);
    if (value) out.set(key, [name, value]);
  }
  return Object.fromEntries(out.values());
}

/** Too many ids: the first one, which began the thread, and the newest ones stay. */
function references(fields: Field[], key: string): string {
  const value = first(fields, key) ?? "";
  if (new TextEncoder().encode(value).length <= MAX_VALUE) return value;
  const [root, ...rest] = messageIds(fields, key).filter((id) => /^[\x21-\x7e]+$/.test(id));
  const kept: string[] = [];
  let room = MAX_VALUE - (root?.length ?? 0);
  while (rest.length > 0 && (room -= rest.at(-1)!.length + 1) >= 0) kept.unshift(rest.pop()!);
  return root ? [root, ...kept].join(" ") : "";
}

/** Reads the part that holds the body: a text, the forms of one, or one with its files. */
function read(part: Entity, content: Content, depth: number): void {
  if (part.attached) throw new Inexpressible("The message begins with a file.");
  if (part.type === "text/plain" || part.type === "text/html") return readText(part, content);
  if (!/^multipart\/(?:mixed|alternative|related)$/.test(part.type)) throw new Inexpressible(`The message has a part of the type ${part.type.slice(0, 100)}.`);
  if (depth === MAX_DEPTH) throw new Inexpressible("The message has too many levels.");
  const { parts, whole } = children(part);
  if (!whole || parts.length === 0) throw new Inexpressible("The message is not whole.");
  const [body, ...rest] = parts;
  switch (part.type) {
    case "multipart/alternative": {
      // The last form is the best one, and the structured send writes the HTML last.
      const forms = parts.map((p) => (p.type === "multipart/related" ? "text/html" : p.type)).join();
      if (!["text/plain", "text/html", "text/plain,text/html"].includes(forms)) throw new Inexpressible("The message has a form that is not text or HTML.");
      for (const form of parts) read(form, content, depth + 1);
      return;
    }
    case "multipart/related":
      read(body, content, depth + 1);
      if (content.html === null) throw new Inexpressible("The message has inline files without HTML.");
      for (const file of rest) content.attachments.push(attachment(file, true, content.html));
      return;
    default:
      if (depth > 0) throw new Inexpressible("The message has files inside its text.");
      read(body, content, depth + 1);
      for (const file of rest) {
        // Text without a name shows below the body, not as a file.
        if (!file.attached && file.type.startsWith("text/") && fileName(file) === null) throw new Inexpressible("The message has more than one text.");
        content.attachments.push(attachment(file, false, content.html));
      }
  }
}

function readText(part: Entity, content: Content): void {
  const form = part.type === "text/html" ? "html" : "text";
  const bytes = exactlyDecoded(part.body, part.encoding);
  const text = bytes && exactText(bytes, part.params.get("charset"));
  if (text === null || content[form] !== null) throw new Inexpressible("The text of the message is broken.");
  content[form] = text;
}

function attachment(part: Entity, related: boolean, html: string | null): EmailAttachment {
  if (part.type.startsWith("multipart/")) throw new Inexpressible("A file of the message has parts of its own.");
  const content = exactlyDecoded(part.body, part.encoding);
  if (!content) throw new Inexpressible("A file of the message is broken.");
  const contentId = first(part.fields, "content-id")?.replace(/^<|>$/g, "") ?? "";
  const file = { filename: fileName(part) ?? "attachment", type: typeOf(part), content };
  const inline = contentId !== "" && (related || html?.includes(`cid:${contentId}`));
  return inline ? { ...file, disposition: "inline", contentId } : { ...file, disposition: "attachment" };
}

/** The type with the parameters that say how to read the file. */
function typeOf({ type, params }: Entity): string {
  if (!/^[\w!#$&^.+-]+\/[\w!#$&^.+-]+$/.test(type)) return "application/octet-stream";
  const kept = ["method", "charset"].map((name) => [name, params.get(name) ?? ""]).filter(([, value]) => /^[\w.:+-]+$/.test(value));
  return [type, ...kept.map(([name, value]) => `${name}=${value}`)].join("; ");
}

/** The name of a file, from any of the ways that programs write it. */
function fileName(part: Entity): string | null {
  const disposition = parameters(first(part.fields, "content-disposition") ?? "").params;
  const name = parameter(disposition, "filename") ?? parameter(part.params, "name");
  return (name && oneLine(name).trim()) || null;
}

/** A parameter's text: whole, or in sections and percent-encoded (RFC 2231), or in encoded words. */
function parameter(params: Map<string, string>, name: string): string | null {
  const plain = params.get(name);
  const sections: { text: string; encoded: boolean }[] = [];
  const section = (key: string) => {
    const encoded = params.get(`${key}*`);
    const text = encoded ?? params.get(key);
    if (text !== undefined) sections.push({ text, encoded: encoded !== undefined });
    return text !== undefined;
  };
  if (params.has(`${name}*`)) section(name);
  else for (let i = 0; section(`${name}*${i}`); i++);
  if (sections.length === 0) return plain === undefined ? null : wordsDecoded(plain);
  let charset = "utf-8";
  if (sections[0].encoded) {
    const tagged = /^([^']*)'[^']*'(.*)$/s.exec(sections[0].text);
    if (tagged) [, charset, sections[0].text] = tagged;
  }
  const bytes = sections.map(({ text, encoded }) => {
    const utf8 = binary(new TextEncoder().encode(text));
    return encoded ? utf8.replace(/%([0-9A-Fa-f]{2})/g, (_, hex: string) => String.fromCharCode(parseInt(hex, 16))) : utf8;
  });
  return charsetDecoded(unbinary(bytes.join("")), charset);
}
