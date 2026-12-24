// The whole service on this machine: the Worker, its Durable Object and its bucket. Tests go in
// through `email()` and `fetch()`, as Cloudflare does.

import assert from "node:assert/strict";
import "./workers.ts";
import type { Env } from "../../src/env.ts";
import type { Mailbox as MailboxType } from "../../src/mailbox.ts";
import { FakeEmail } from "./email.ts";
import { FakeBucket } from "./r2.ts";
import { FakeStorage } from "./storage.ts";

const { default: worker, Mailbox } = await import("../../src/index.ts");

export const ADDRESS = "ada@example.com";
export const PASSWORD = "a-long-test-password";
export const ORIGIN = "https://mail.example.com";

export type Json = Record<string, any>;

export class World {
  bucket = new FakeBucket();
  storage = new FakeStorage();
  outbox = new FakeEmail(ADDRESS);
  /** Runs before and after each call from the Worker to the Durable Object. */
  before: (method: string) => void | Promise<void> = () => {};
  after: (method: string) => void | Promise<void> = () => {};
  env: Env;
  #box: MailboxType | null = null;

  constructor() {
    const stub = new Proxy({}, {
      get: (_, method: string) => async (...args: unknown[]) => {
        await this.before(method);
        const box = this.box as unknown as Record<string, (...args: unknown[]) => Promise<unknown>>;
        // What goes to another isolate is copied; a request and its answer are passed on.
        const out = method === "fetch" ? await box.fetch(...args) : structuredClone(await box[method](...structuredClone(args)));
        await this.after(method);
        return out;
      },
    });
    this.env = {
      MAIL: this.bucket,
      BOX: { idFromName: (name: string) => name, get: () => stub },
      EMAIL: this.outbox,
      MAILBOX_ADDRESS: ADDRESS,
      MAILBOX_PASSWORD: PASSWORD,
    } as unknown as Env;
  }

  get box(): MailboxType {
    this.#box ??= new Mailbox({ storage: this.storage } as unknown as DurableObjectState, this.env);
    return this.#box;
  }

  /** The Durable Object starts again: only its storage stays. */
  restart(): void {
    this.#box = null;
  }

  /** Fires the alarm if it is due, as the runtime does. False when it is not. */
  async runAlarm(): Promise<boolean> {
    if (this.storage.alarm === null || this.storage.alarm > Date.now()) return false;
    this.storage.alarm = null;
    await this.box.alarm();
    return true;
  }

  /** One delivery by Email Routing. A throw is a try that the sender makes again. */
  async deliver(raw: string | Uint8Array, { to = ADDRESS, chunk = 64 * 1024 } = {}): Promise<void> {
    const bytes = typeof raw === "string" ? new TextEncoder().encode(raw) : raw;
    let at = 0;
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        if (at >= bytes.length) return controller.close();
        controller.enqueue(bytes.slice(at, (at += chunk)));
      },
    });
    await this.email({ to, rawSize: bytes.length, raw: stream });
  }

  /** The Worker's `email()`, with the bytes as a stream. */
  async email(message: { raw: ReadableStream<Uint8Array>; rawSize: number; to?: string }): Promise<void> {
    const whole = { from: "sam@example.com", to: ADDRESS, setReject: () => assert.fail("setReject refuses the mail for good"), ...message };
    await worker.email(whole as unknown as ForwardableEmailMessage, this.env);
  }

  fetch(path: string, init: RequestInit = {}): Promise<Response> {
    const headers = new Headers(init.headers);
    if (!headers.has("authorization")) headers.set("authorization", basic(ADDRESS, PASSWORD));
    return worker.fetch(new Request(new URL(path, ORIGIN), { ...init, headers }), this.env);
  }

  /** Writes an event as a calendar app does. */
  putEvent(name: string, text: string | Uint8Array, headers: Record<string, string> = {}): Promise<Response> {
    return this.fetch(`/dav/calendars/calendar/${name}`, { method: "PUT", body: text as BodyInit, headers: { "content-type": "text/calendar; charset=utf-8", ...headers } });
  }

  async request(methodCalls: unknown[], extra: Json = {}): Promise<Json> {
    const body = JSON.stringify({ using: ["core", "mail", "submission"].map((name) => `urn:ietf:params:jmap:${name}`), methodCalls, ...extra });
    const answer = await this.fetch("/jmap/", { method: "POST", body, headers: { "content-type": "application/json" } });
    assert.equal(answer.status, 200, await answer.clone().text());
    return await answer.json() as Json;
  }

  /** The result of one call; a method error is `{ error: type }`. */
  async call(name: string, args: Json = {}): Promise<Json> {
    const { methodResponses } = await this.request([[name, { accountId: "mailbox", ...args }, "c0"]]);
    const [got, result] = methodResponses[0];
    return got === "error" ? { error: result.type } : result;
  }

  async upload(raw: string | Uint8Array): Promise<string> {
    const body = typeof raw === "string" ? new TextEncoder().encode(raw) : raw;
    const answer = await this.fetch("/jmap/upload/mailbox/", { method: "POST", body: body as BodyInit, headers: { "content-type": "message/rfc822", "content-length": String(body.length) } });
    assert.equal(answer.status, 201, await answer.clone().text());
    return (await answer.json() as Json).blobId;
  }

  async import(raw: string, mailbox = "drafts", more: Json = {}): Promise<string> {
    const blobId = await this.upload(raw);
    const result = await this.call("Email/import", { emails: { m: { blobId, mailboxIds: { [mailbox]: true }, ...more } } });
    assert.ok(result.created?.m, JSON.stringify(result));
    return result.created.m.id;
  }

  /**
   * Sends a message as the app does (crates/jmap/src/submit.rs): an upload, then the import and the
   * submission in one request. The result is what the app makes of the answer.
   */
  async send(raw: string | Uint8Array, to: string[], more: Json = {}): Promise<{ sent: string } | { refused: string } | "unconfirmed"> {
    const accountId = "mailbox";
    const blobId = await this.upload(raw);
    const { list: [{ id: identityId }] } = await this.call("Identity/get", { properties: ["email"] });
    const envelope = { mailFrom: { email: ADDRESS }, rcptTo: to.map((email) => ({ email })) };
    const { methodResponses: [[, imported], [name, submitted]] } = await this.request([
      ["Email/import", { accountId, emails: { m: { blobId, mailboxIds: { drafts: true }, keywords: { $draft: true, $seen: true } } } }, "c0"],
      ["EmailSubmission/set", {
        accountId,
        create: { s: { emailId: "#m", identityId, envelope, ...more } },
        onSuccessUpdateEmail: { "#s": { "mailboxIds/drafts": null, "mailboxIds/sent": true, "keywords/$draft": null } },
      }, "c1"],
    ]);
    const email = imported.created?.m.id;
    if (!email) return { refused: imported.notCreated.m.type };
    if (name === "error") return ["serverFail", "serverPartialFail"].includes(submitted.type) ? "unconfirmed" : { refused: submitted.type };
    if (submitted.created?.s) return { sent: email };
    await this.call("Email/set", { destroy: [email] });
    return { refused: submitted.notCreated.s.type };
  }

  /** The raw bytes of an Email, one character for each. */
  async raw(email: Json): Promise<string> {
    const answer = await this.fetch(`/jmap/download/mailbox/${email.blobId}/message.eml?type=message%2Frfc822`);
    assert.equal(answer.status, 200);
    return Buffer.from(await answer.arrayBuffer()).toString("latin1");
  }

  /** Every Email, newest first, with all its properties. */
  async emails(filter: Json | null = null): Promise<Json[]> {
    const { ids } = await this.call("Email/query", { filter });
    return (await this.call("Email/get", { ids })).list;
  }

  async subjects(filter: Json | null = null): Promise<string[]> {
    return (await this.emails(filter)).map(subject);
  }

  async state(): Promise<string> {
    return (await this.call("Email/get", { ids: [] })).state;
  }

  /** Each object in R2 has a use, and each use has its object. */
  checkObjects(): void {
    const rows = (table: string) => this.storage.db.prepare(`SELECT blob FROM ${table}`).all().map((r) => `mail/${r.blob}`);
    const objects = new Set(this.bucket.objects.keys());
    for (const key of rows("emails")) assert.ok(objects.has(key), "an Email has no object");
    const used = new Set(["emails", "deliveries", "uploads", "garbage", "fanouts"].flatMap(rows));
    for (const key of objects) assert.ok(used.has(key), "an object that nothing knows of");
    const kept = new Set([...rows("emails"), ...rows("deliveries"), ...rows("fanouts")]);
    for (const key of rows("garbage")) assert.ok(!kept.has(key), "an object in use is garbage");
  }
}

export function basic(user: string, password: string): string {
  return `Basic ${Buffer.from(`${user}:${password}`).toString("base64")}`;
}

export function header(email: Json, name: string): string | undefined {
  return email.headers.find((h: Json) => h.name.toLowerCase() === name.toLowerCase())?.value.trim();
}

export function subject(email: Json): string {
  return header(email, "subject") ?? "";
}

/** A small message; `more` sets or, with null, takes away a header field. */
export function mail(subject: string, more: Record<string, string | null> = {}, body = `Text of ${subject}.`): string {
  const fields = {
    From: "Sam <sam@example.com>",
    To: "Ada <ada@example.com>",
    Subject: subject,
    Date: "Tue, 22 Dec 2026 09:00:00 +0000",
    "Message-ID": `<${encodeURIComponent(subject)}@example.com>`,
    ...more,
  };
  const lines = Object.entries(fields).filter(([, v]) => v !== null).map(([k, v]) => `${k}: ${v}`);
  return `${lines.join("\r\n")}\r\n\r\n${body}\r\n`;
}

/** An event of an hour; `lines` go before its end. */
export function event(uid: string, lines = "SUMMARY:Lunch", start = "20261222T120000Z"): string {
  const text = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//example.com//test//EN", "BEGIN:VEVENT", `UID:${uid}`, "DTSTAMP:20261222T090000Z", `DTSTART:${start}`, "DURATION:PT1H", lines, "END:VEVENT", "END:VCALENDAR", ""];
  return text.join("\r\n");
}
