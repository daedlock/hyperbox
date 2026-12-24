import { DurableObject } from "cloudflare:workers";
import { answer as answerDav } from "./dav/api.ts";
import { stateOf as calendarStateOf } from "./dav/resources.ts";
import type { Env } from "./env.ts";
import { answer } from "./jmap/api.ts";
import { stateOf } from "./jmap/ids.ts";
import type { Described } from "./message.ts";
import { Streams } from "./push.ts";
import type { States } from "./push.ts";
import type { Delivery } from "./receive.ts";
import { Store } from "./store.ts";
import { sweep } from "./sweep.ts";
import { VERSION } from "./version.ts";

/**
 * The mailbox: everything that changes lives in its SQLite, and it answers the JMAP and CalDAV calls
 * and holds the push streams, so a change and its push are in one place. Only the Worker can call it,
 * after the sign-in (auth.ts).
 */
export class Mailbox extends DurableObject<Env> {
  #store: Store;
  #streams = new Streams();

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.#store = new Store(ctx.storage);
  }

  async fetch(req: Request): Promise<Response> {
    const isDav = new URL(req.url).pathname.startsWith("/dav");
    if (req.method === "GET" && !isDav) return this.#streams.open(req, this.#states());
    try {
      if (isDav) return await answerDav(req, this.#store, this.env.MAILBOX_ADDRESS);
      return await answer(req, this.#store, this.env, () => this.#arm());
    } finally {
      await this.#settle();
    }
  }

  async beginDelivery(delivery: Delivery): Promise<void> {
    this.#store.beginDelivery(delivery);
    await this.#settle();
  }

  async endDelivery(delivery: Delivery, message: Described): Promise<void> {
    this.#store.endDelivery(delivery, message);
    await this.#settle();
  }

  async beginUpload(blob: string, size: number): Promise<void> {
    this.#store.beginUpload(blob, size);
    await this.#settle();
  }

  async endUpload(blob: string): Promise<void> {
    this.#store.endUpload(blob);
  }

  async hasBlob(blob: string): Promise<boolean> {
    return this.#store.blobSize(blob) !== null;
  }

  /** The version of the code that has the store open. It can be older than the one of the Worker. */
  async version(): Promise<number> {
    return VERSION;
  }

  async size(): Promise<{ messages: number; bytes: number; events: number }> {
    return this.#store.size();
  }

  /** So many objects went in the removal of the mailbox. How many messages are left, by its own count. */
  async removed(objects: number): Promise<number> {
    return this.#store.removed(objects);
  }

  async dropCalendar(): Promise<void> {
    this.#store.dropCalendar();
  }

  async alarm(): Promise<void> {
    // Its work would write objects again, and send mail of a mailbox that goes.
    if (this.env.MAILBOX_REMOVAL) return;
    try {
      await sweep(this.#store, this.env);
    } finally {
      await this.#settle();
    }
  }

  /** After each change: the streams hear of it, and the alarm is set for the work it left. */
  async #settle(): Promise<void> {
    this.#streams.tell(this.#states());
    await this.#arm();
  }

  #states(): States {
    return { mail: stateOf(this.#store), calendar: calendarStateOf(this.#store) };
  }

  async #arm(): Promise<void> {
    const due = this.#store.nextDue();
    if (due === null) return;
    const set = await this.ctx.storage.getAlarm();
    if (set === null || set > due) await this.ctx.storage.setAlarm(due);
  }
}
