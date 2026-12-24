// The mailbox in the Durable Object's SQLite: everything that changes. All of it is synchronous,
// and each change is one transaction.
//
// - **The change sequence.** Each change of one Email takes the next number, so no two changes
//   share one and a page of `Email/changes` can end after any of them. An Email's id is the number
//   of its creation; its last update and its destruction are kept beside it. An earlier update says
//   nothing that the last one does not, so there is no log to grow.
// - **Objects in R2.** An object is deleted only through `garbage`, and a blob gets there only in
//   the transaction that takes its last use away. An Email is made only from a blob that is not
//   there. So nothing that an Email needs is ever deleted. A message that still goes to some of its
//   recipients (`fanouts`) keeps its blob in the same way.

import type { Described } from "./message.ts";
import type { Delivery } from "./receive.ts";

const SCHEMA = [
  `CREATE TABLE state (epoch TEXT NOT NULL, seq INTEGER NOT NULL);

   CREATE TABLE mailboxes (id TEXT PRIMARY KEY, name TEXT NOT NULL, role TEXT, place INTEGER NOT NULL) WITHOUT ROWID;

   -- num: the sequence number of its creation. updated: of its last update.
   CREATE TABLE emails (
     num INTEGER PRIMARY KEY,
     updated INTEGER,
     blob TEXT NOT NULL,
     thread INTEGER NOT NULL,
     received INTEGER NOT NULL,
     size INTEGER NOT NULL,
     headers TEXT NOT NULL,
     preview TEXT NOT NULL,
     sender TEXT,
     recipient TEXT,
     authentication TEXT,
     delivery_key TEXT,
     -- The Message-ID of a draft that a client imported: a try to send it that ended early left it.
     draft_id TEXT
   );
   CREATE INDEX emails_updated ON emails (updated) WHERE updated IS NOT NULL;
   CREATE INDEX emails_received ON emails (received, num);
   CREATE INDEX emails_blob ON emails (blob);
   CREATE INDEX emails_thread ON emails (thread);
   CREATE UNIQUE INDEX emails_delivery ON emails (delivery_key) WHERE delivery_key IS NOT NULL;
   CREATE INDEX emails_draft ON emails (draft_id) WHERE draft_id IS NOT NULL;

   -- received is the Email's, so a folder is read in its order.
   CREATE TABLE email_mailboxes (mailbox TEXT NOT NULL, received INTEGER NOT NULL, num INTEGER NOT NULL, PRIMARY KEY (mailbox, received, num)) WITHOUT ROWID;
   CREATE INDEX email_mailboxes_num ON email_mailboxes (num);
   CREATE TABLE email_keywords (num INTEGER NOT NULL, keyword TEXT NOT NULL, PRIMARY KEY (num, keyword)) WITHOUT ROWID;

   -- seq: the number of the destruction. num: of the creation.
   CREATE TABLE tombstones (seq INTEGER PRIMARY KEY, num INTEGER NOT NULL);

   CREATE TABLE thread_ids (message_id TEXT NOT NULL, thread INTEGER NOT NULL, PRIMARY KEY (message_id, thread)) WITHOUT ROWID;
   CREATE INDEX thread_ids_thread ON thread_ids (thread);

   -- Blobs that are no Email yet, and objects to delete. due: Unix ms, when the alarm looks at it.
   CREATE TABLE deliveries (blob TEXT PRIMARY KEY, sender TEXT NOT NULL, recipient TEXT NOT NULL, size INTEGER NOT NULL, received INTEGER NOT NULL, tries INTEGER NOT NULL, due INTEGER NOT NULL) WITHOUT ROWID;
   CREATE TABLE uploads (blob TEXT PRIMARY KEY, size INTEGER NOT NULL, whole INTEGER NOT NULL, due INTEGER NOT NULL) WITHOUT ROWID;
   CREATE TABLE garbage (blob TEXT PRIMARY KEY, tries INTEGER NOT NULL, due INTEGER NOT NULL) WITHOUT ROWID;

   INSERT INTO mailboxes (id, name, role, place) VALUES
     ('inbox', 'Inbox', 'inbox', 1), ('drafts', 'Drafts', 'drafts', 2), ('sent', 'Sent', 'sent', 3),
     ('archive', 'Archive', 'archive', 4), ('junk', 'Spam', 'junk', 5), ('trash', 'Trash', 'trash', 6);`,

  `-- One row for each message that was given to Email Sending, by the Message-ID that the client wrote.
   -- state: 'sending' from before the call, then 'sent', or 'unknown' when the answer does not say.
   -- started: Unix ms. sent_id: the Message-ID it left with. copy_due: when the alarm gives the
   -- stored copy that id; null when there is nothing left to do.
   CREATE TABLE sends (message_id TEXT PRIMARY KEY, email INTEGER NOT NULL, state TEXT NOT NULL, started INTEGER NOT NULL, sent_id TEXT, copy_tries INTEGER NOT NULL, copy_due INTEGER) WITHOUT ROWID;
   CREATE INDEX sends_email ON sends (email);
   CREATE INDEX sends_copy ON sends (copy_due) WHERE copy_due IS NOT NULL;`,

  `-- A message that goes as one send for each recipient (fanout.ts), from before its first send until
   -- each recipient has an end and the person knows of the bad ones. message_id: as in sends. The
   -- alarm sends only when sends says 'sent': the first copy left, so the mailbox has the rest to do.
   -- blob: its bytes, which stay also when the Sent copy goes. subject: as text, for the notice.
   -- until: Unix ms, when the tries end.
   CREATE TABLE fanouts (message_id TEXT PRIMARY KEY, blob TEXT NOT NULL, subject TEXT NOT NULL, until INTEGER NOT NULL, tries INTEGER NOT NULL, due INTEGER NOT NULL) WITHOUT ROWID;
   -- state: 'waiting'; 'sending' from before the call, with its time in started (Unix ms); then 'sent',
   -- 'refused', 'late' (still waiting at the end of the tries), or 'unknown' when nobody knows.
   -- When the whole message has no known end, the ones that had a try stay without their fanout: a new
   -- try by the person begins with the others.
   CREATE TABLE recipients (message_id TEXT NOT NULL, place INTEGER NOT NULL, address TEXT NOT NULL, state TEXT NOT NULL, started INTEGER, PRIMARY KEY (message_id, place)) WITHOUT ROWID;

   -- The size of a mailbox is read from this, and not from the rows with their headers.
   CREATE INDEX emails_size ON emails (size);
   -- The objects that a removal of the mailbox deleted: a row for each of its calls (removal.ts).
   CREATE TABLE removal (objects INTEGER NOT NULL);`,

  `-- The calendar (dav/). It has its own change sequence, so mail clients do not hear of its changes.
   -- A state of it that is older than forgotten is refused. events, bytes: how much there is.
   CREATE TABLE calendar (seq INTEGER NOT NULL, forgotten INTEGER NOT NULL, events INTEGER NOT NULL, bytes INTEGER NOT NULL);
   INSERT INTO calendar (seq, forgotten, events, bytes) VALUES (0, 0, 0, 0);

   -- One row for each name. An event that was deleted keeps its row, without uid and data, so that
   -- the other clients hear of it. changed: the number of its last change. first, last: Unix
   -- seconds, a time in which all its dates are (dav/ical.ts). data: the text as it came.
   CREATE TABLE events (name TEXT PRIMARY KEY, uid TEXT UNIQUE, changed INTEGER NOT NULL, size INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL, data TEXT);
   -- Each list of events is read from this, and not from the rows with their data.
   CREATE INDEX events_list ON events (changed, first, last, size, name, uid);
   CREATE INDEX events_gone ON events (changed) WHERE uid IS NULL;`,
];

/** When the alarm looks at a delivery that did not end: a slow one is done by then. */
const DELIVERY_GRACE = 2 * 60_000;
/**
 * Seconds between two deliveries that can be tries of one: a sender gives up after about five days
 * (RFC 5321 §4.5.4.1). Later the same mail is a new one.
 */
const RETRY_TIME = 7 * 24 * 3600;
/**
 * A send with no end is on its way for this long: longer than the client waits for an answer. After
 * it the Durable Object stopped in the middle, and nobody knows whether the message left.
 */
const SEND_GRACE = 2 * 60_000;
/** The submission rewrites the copy itself; the alarm looks after it. */
const COPY_GRACE = 60_000;
/** How long an upload waits for its import (RFC 8620 §6: at least an hour). */
const UPLOAD_LIFE = 24 * 3_600_000;
/** How long the alarm tries to send a message to the rest of its recipients. */
const FANOUT_LIFE = 24 * 3_600_000;
/** Of the calendar: a list of so many events, or a change of all, fits in the Durable Object's memory. */
export const MAX_EVENTS = 50_000;
/** A Durable Object holds 10 GB, and the mail needs its part: a full one would take no mail. */
const MAX_CALENDAR = 1024 * 1024 * 1024;
/** The deleted events that the calendar remembers. */
const MAX_GONE = 10_000;

/** Unix seconds: later than each date that iCalendar can write, and with a minus before each one. */
export const ALWAYS = 1e12;

type Row = Record<string, SqlStorageValue>;
type Tried = { address: string; started: number };

export interface Folder {
  id: string;
  name: string;
  role: string | null;
  place: number;
}

export interface Email {
  num: number;
  blob: string;
  thread: number;
  received: number;
  size: number;
  /** Only when the read asked for them, else empty. */
  headers: string;
  preview: string;
  mailboxes: string[];
  keywords: string[];
}

export interface NewEmail {
  blob: string;
  size: number;
  received: number;
  headers: string;
  preview: string;
  threadIds: string[];
  mailboxes: Iterable<string>;
  keywords: Iterable<string>;
  /** The Message-ID of a draft. */
  draftId: string | null;
}

export interface Filter {
  mailbox?: string;
  /** Unix seconds: received at or after, and before. */
  after?: number;
  before?: number;
}

export interface Changes {
  created: number[];
  updated: number[];
  destroyed: number[];
  seq: number;
  more: boolean;
}

export interface Waiting {
  blob: string;
  tries: number;
}

/** What is known of a message that was given to Email Sending. */
export interface Send {
  messageId: string;
  /** Its Email, which can be gone. */
  email: number;
  state: "sending" | "unknown" | "sent";
}

/** A Sent copy that does not have the Message-ID that the message left with. */
export interface Copy {
  messageId: string;
  email: number;
  sentId: string;
  blob: string;
  tries: number;
}

/** A message that goes as one send for each recipient. */
export interface NewFanout {
  blob: string;
  subject: string;
  recipients: string[];
}

export interface Fanout {
  messageId: string;
  blob: string;
  subject: string;
  /** Unix ms: the alarm does not try after it. */
  until: number;
  tries: number;
  /** The Message-ID of the first copy that left. */
  sentId: string | null;
  /** The client heard that the message was sent, so the rest is the mailbox's to do. */
  accepted: boolean;
}

/** An earlier message that still has to go to a recipient. */
export interface Earlier {
  messageId: string;
  blob: string;
  /** As that message has it: upper and lower case can be different. */
  address: string;
  /** False while a send of it is on its way. */
  ready: boolean;
}

export interface Recipient {
  address: string;
  state: "waiting" | "sending" | "sent" | "refused" | "late" | "unknown";
}

/** An event in a list. One that was deleted has no uid. */
export interface Listed {
  name: string;
  uid: string | null;
  changed: number;
  size: number;
}

export interface NewEvent {
  uid: string;
  data: string;
  size: number;
  /** Unix seconds: no date of the event is before `first`, or ends after `last`. */
  first: number;
  last: number;
}

/** The change that an event had last, and null when there is no such event: may it change now? */
export type Condition = (changed: number | null) => boolean;

export type Put = { changed: number; made: boolean } | "condition" | "full" | { sameUid: string };

export class Store {
  #storage: DurableObjectStorage;
  #inTransaction = false;
  /** Imports of a request that still runs, whose bytes and header no client has read. */
  #fresh = new Set<number>();
  /** New for each store: a state of a mailbox that was deleted and made again means nothing here. */
  readonly epoch: string;

  constructor(storage: DurableObjectStorage) {
    this.#storage = storage;
    this.#migrate();
    this.epoch = this.#one<{ epoch: string }>("SELECT epoch FROM state")!.epoch;
  }

  #migrate(): void {
    this.transaction(() => {
      this.#run("CREATE TABLE IF NOT EXISTS migrations (version INTEGER PRIMARY KEY)");
      const done = this.#one<{ n: number }>("SELECT COUNT(*) AS n FROM migrations")!.n;
      for (let version = done; version < SCHEMA.length; version++) {
        this.#run(SCHEMA[version]);
        this.#run("INSERT INTO migrations (version) VALUES (?)", version);
        if (version === 0) this.#run("INSERT INTO state (epoch, seq) VALUES (?, 0)", crypto.randomUUID().slice(0, 8));
      }
    });
  }

  /** All of `work`'s changes, or none. The store's own transactions in it are part of it. */
  transaction<T>(work: () => T): T {
    if (this.#inTransaction) return work();
    this.#inTransaction = true;
    try {
      return this.#storage.transactionSync(work);
    } finally {
      this.#inTransaction = false;
    }
  }

  /** Every change up to now is on disk after this. */
  saved(): Promise<void> {
    return this.#storage.sync();
  }

  #run(sql: string, ...args: SqlStorageValue[]): void {
    this.#storage.sql.exec(sql, ...args);
  }

  #all<T>(sql: string, ...args: SqlStorageValue[]): T[] {
    return this.#storage.sql.exec<Row>(sql, ...args).toArray() as T[];
  }

  #one<T>(sql: string, ...args: SqlStorageValue[]): T | undefined {
    return this.#all<T>(sql, ...args)[0];
  }

  /** The number of the last change. */
  seq(): number {
    return this.#one<{ seq: number }>("SELECT seq FROM state")!.seq;
  }

  #next(): number {
    return this.#one<{ seq: number }>("UPDATE state SET seq = seq + 1 RETURNING seq")!.seq;
  }

  // --- Folders -------------------------------------------------------------------------------

  folders(): Folder[] {
    return this.#all("SELECT id, name, role, place FROM mailboxes ORDER BY place, id");
  }

  /** The Emails and threads of a folder, and how many of them have an unread Email. */
  counts(mailbox: string): { emails: number; unread: number; threads: number; unreadThreads: number } {
    return this.#one(
      `SELECT COUNT(*) AS emails, COUNT(unread) AS unread, COUNT(DISTINCT thread) AS threads,
              COUNT(DISTINCT CASE WHEN unread THEN thread END) AS unreadThreads
       FROM (SELECT e.thread, CASE WHEN k.num IS NULL THEN 1 END AS unread
             FROM email_mailboxes m CROSS JOIN emails e ON e.num = m.num
             LEFT JOIN email_keywords k ON k.num = m.num AND k.keyword = '$seen'
             WHERE m.mailbox = ?)`,
      mailbox,
    )!;
  }

  /** The messages and their bytes, and the events of the calendar. */
  size(): { messages: number; bytes: number; events: number } {
    return this.#one("SELECT COUNT(*) AS messages, COALESCE(SUM(size), 0) AS bytes, (SELECT events FROM calendar) AS events FROM emails")!;
  }

  /** Counts objects that a removal deleted, and says how many of the messages are left. */
  removed(objects: number): number {
    this.#run("INSERT INTO removal (objects) VALUES (?)", objects);
    const { gone } = this.#one<{ gone: number }>("SELECT SUM(objects) AS gone FROM removal")!;
    return Math.max(this.size().messages - gone, 0);
  }

  // --- Emails --------------------------------------------------------------------------------

  /** The Emails with these numbers, in this order; one that is gone is left out. */
  emails(nums: number[], text: boolean): Email[] {
    const ids = JSON.stringify(nums);
    const rows = this.#all<Email>(
      `SELECT e.num, e.blob, e.thread, e.received, e.size, ${text ? "e.headers, e.preview" : "'' AS headers, '' AS preview"}
       FROM json_each(?) j CROSS JOIN emails e ON e.num = j.value ORDER BY j.key`,
      ids,
    );
    const lists = (sql: string) => {
      const of = new Map<number, string[]>();
      for (const { num, value } of this.#all<{ num: number; value: string }>(sql, ids)) of.set(num, [...(of.get(num) ?? []), value]);
      return of;
    };
    const mailboxes = lists("SELECT m.num, m.mailbox AS value FROM json_each(?) j CROSS JOIN email_mailboxes m ON m.num = j.value");
    const keywords = lists("SELECT k.num, k.keyword AS value FROM json_each(?) j CROSS JOIN email_keywords k ON k.num = j.value");
    return rows.map((row) => ({ ...row, mailboxes: mailboxes.get(row.num) ?? [], keywords: keywords.get(row.num) ?? [] }));
  }

  /**
   * A page of numbers, newest first (then the last one stored first). After `anchor` the page
   * starts at that Email's own place in the order, not at a count of the ones before it: mail that
   * comes or goes meanwhile moves nothing. Null when the anchor is not in the results.
   */
  page(filter: Filter, start: { position: number } | { anchor: number; offset: number }, limit: number): number[] | null {
    const { from, where, args } = conditions(filter);
    const page = (more: string, moreArgs: SqlStorageValue[], skip: number) =>
      this.#all<{ num: number }>(`SELECT num FROM ${from} WHERE ${where}${more} ORDER BY received DESC, num DESC LIMIT ? OFFSET ?`, ...args, ...moreArgs, limit, skip).map((r) => r.num);
    if ("position" in start) return page("", [], start.position);
    const at = this.#one<{ received: number }>(`SELECT received FROM ${from} WHERE ${where} AND num = ?`, ...args, start.anchor);
    if (!at) return null;
    return page(` AND (received, num) ${start.offset === 0 ? "<=" : "<"} (?, ?)`, [at.received, start.anchor], Math.max(start.offset - 1, 0));
  }

  total(filter: Filter): number {
    const { from, where, args } = conditions(filter);
    return this.#one<{ n: number }>(`SELECT COUNT(*) AS n FROM ${from} WHERE ${where}`, ...args)!.n;
  }

  /**
   * The next changes after `since`, at most `max`, in the order they were made. An Email that was
   * made after `since` is only created, whatever came later; one that is gone too is left out.
   */
  changes(since: number, max: number): Changes {
    const rows = this.#all<{ seq: number; num: number; kind: "created" | "updated" | "destroyed" }>(
      `SELECT num AS seq, num, 'created' AS kind FROM emails WHERE num > ?1
       UNION ALL SELECT updated, num, 'updated' FROM emails WHERE updated > ?1
       UNION ALL SELECT seq, num, 'destroyed' FROM tombstones WHERE seq > ?1
       ORDER BY seq LIMIT ?2`,
      since,
      max + 1,
    );
    const more = rows.length > max;
    const page = more ? rows.slice(0, max) : rows;
    const out: Changes = { created: [], updated: [], destroyed: [], seq: more ? page[max - 1].seq : this.seq(), more };
    for (const { num, kind } of page) if (kind === "created" || num <= since) out[kind].push(num);
    return out;
  }

  /** Makes an Email from an upload or from another Email's blob; null when there is no such blob. */
  import(email: Omit<NewEmail, "size">): number | null {
    return this.transaction(() => {
      const size = this.blobSize(email.blob);
      if (size === null) return null;
      this.#run("DELETE FROM uploads WHERE blob = ?", email.blob);
      const num = this.#insert({ ...email, size });
      this.#fresh.add(num);
      return num;
    });
  }

  /** A client has the blob, the size or the header of these Emails now, and keeps them (RFC 8621 §4.1). */
  told(nums: Iterable<number>): void {
    for (const num of nums) this.#fresh.delete(num);
  }

  #insert(email: NewEmail): number {
    const num = this.#next();
    const thread = this.#thread(email.threadIds) ?? num;
    this.#run(
      "INSERT INTO emails (num, blob, thread, received, size, headers, preview, draft_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
      num, email.blob, thread, email.received, email.size, email.headers, email.preview, email.draftId,
    );
    for (const mailbox of email.mailboxes) this.#run("INSERT INTO email_mailboxes (mailbox, received, num) VALUES (?, ?, ?)", mailbox, email.received, num);
    for (const keyword of email.keywords) this.#run("INSERT INTO email_keywords (num, keyword) VALUES (?, ?)", num, keyword);
    this.#run("INSERT OR IGNORE INTO thread_ids (message_id, thread) SELECT value, ? FROM json_each(?)", thread, JSON.stringify(email.threadIds));
    return num;
  }

  /** The oldest thread that names one of these messages. An Email never changes its thread (RFC 8621 §4.1.1). */
  #thread(ids: string[]): number | null {
    return this.#one<{ thread: number | null }>("SELECT MIN(thread) AS thread FROM thread_ids WHERE message_id IN (SELECT value FROM json_each(?))", JSON.stringify(ids))!.thread;
  }

  /** Sets the whole mailboxes and keywords of an Email. One that has them already did not change. */
  update(num: number, mailboxes: Set<string>, keywords: Set<string>): void {
    this.transaction(() => {
      const [email] = this.emails([num], false);
      if (!email || (equal(email.mailboxes, mailboxes) && equal(email.keywords, keywords))) return;
      this.#run("DELETE FROM email_mailboxes WHERE num = ?", num);
      this.#run("DELETE FROM email_keywords WHERE num = ?", num);
      for (const mailbox of mailboxes) this.#run("INSERT INTO email_mailboxes (mailbox, received, num) VALUES (?, ?, ?)", mailbox, email.received, num);
      for (const keyword of keywords) this.#run("INSERT INTO email_keywords (num, keyword) VALUES (?, ?)", num, keyword);
      this.#run("UPDATE emails SET updated = ? WHERE num = ?", this.#next(), num);
    });
  }

  /** False when there is no such Email. Its object goes later, when no other Email has the same one. */
  destroy(num: number): boolean {
    return this.transaction(() => {
      const [email] = this.emails([num], false);
      if (!email) return false;
      this.#run("DELETE FROM emails WHERE num = ?", num);
      this.#run("DELETE FROM email_mailboxes WHERE num = ?", num);
      this.#run("DELETE FROM email_keywords WHERE num = ?", num);
      this.#run("INSERT INTO tombstones (seq, num) VALUES (?, ?)", this.#next(), num);
      this.#run("DELETE FROM thread_ids WHERE thread = ?1 AND NOT EXISTS (SELECT 1 FROM emails WHERE thread = ?1)", email.thread);
      this.#release(email.blob);
      return true;
    });
  }

  // --- Blobs ---------------------------------------------------------------------------------

  /** The size of a blob that a client can read; null when there is none. */
  blobSize(blob: string): number | null {
    return this.#one<{ size: number }>("SELECT size FROM emails WHERE blob = ?1 UNION ALL SELECT size FROM uploads WHERE blob = ?1 AND whole = 1 LIMIT 1", blob)?.size ?? null;
  }

  beginUpload(blob: string, size: number): void {
    this.#run("INSERT INTO uploads (blob, size, whole, due) VALUES (?, ?, 0, ?)", blob, size, Date.now() + UPLOAD_LIFE);
  }

  endUpload(blob: string): void {
    this.#run("UPDATE uploads SET whole = 1 WHERE blob = ?", blob);
  }

  /** One use of the blob went: its object goes too when there is no other. */
  #release(blob: string): void {
    if (this.blobSize(blob) === null && !this.#one("SELECT 1 FROM fanouts WHERE blob = ?", blob)) this.#discard(blob);
  }

  #discard(blob: string): void {
    this.#run("INSERT OR IGNORE INTO garbage (blob, tries, due) VALUES (?, 0, ?)", blob, Date.now());
  }

  // --- Deliveries (receive.ts) ---------------------------------------------------------------

  beginDelivery(d: Delivery): void {
    this.#run(
      "INSERT INTO deliveries (blob, sender, recipient, size, received, tries, due) VALUES (?, ?, ?, ?, ?, 0, ?)",
      d.blob, d.sender, d.recipient, d.size, d.received, Date.now() + DELIVERY_GRACE,
    );
  }

  /**
   * Stores a delivered message in the Inbox. The Worker and the alarm can both come here with one
   * delivery, and each try of the sender is a delivery of its own: the message shows once. The
   * first to end a delivery takes its record away, so a second one does nothing. Only the object
   * of this delivery can go, never the one that an Email has.
   */
  endDelivery(d: Delivery, message: Described): void {
    this.transaction(() => {
      if (!this.#one("DELETE FROM deliveries WHERE blob = ? RETURNING blob", d.blob)) return;
      if (message.deliveryKey !== null) {
        // Another delivery's try or the alarm can end first, so the one that is there can be the later one.
        this.#run("UPDATE emails SET delivery_key = NULL WHERE delivery_key = ? AND ABS(received - ?) > ?", message.deliveryKey, d.received, RETRY_TIME);
        if (this.#one("SELECT 1 FROM emails WHERE delivery_key = ?", message.deliveryKey)) {
          this.#discard(d.blob);
          return;
        }
      }
      const num = this.#insert({ ...d, ...message, mailboxes: ["inbox"], keywords: [], draftId: null });
      this.#run(
        "UPDATE emails SET sender = ?, recipient = ?, authentication = ?, delivery_key = ? WHERE num = ?",
        d.sender, d.recipient, message.authentication, message.deliveryKey, num,
      );
    });
  }

  // --- Sending (jmap/submission.ts) ----------------------------------------------------------

  /** The send of an Email, whatever Message-ID its copy has by now. */
  sendOf(num: number): Send | null {
    return this.#send("email = ?", num);
  }

  /** The send of the message with this Message-ID of the client. */
  sendBy(messageId: string): Send | null {
    return this.#send("message_id = ?", messageId);
  }

  #send(where: string, value: SqlStorageValue): Send | null {
    const row = this.#one<Send & { started: number }>(`SELECT message_id AS messageId, email, state, started FROM sends WHERE ${where}`, value);
    if (!row) return null;
    const { started, ...send } = row;
    return send.state === "sending" && Date.now() - started >= SEND_GRACE ? { ...send, state: "unknown" } : send;
  }

  /**
   * Records that the Email goes to Email Sending now. No record when the message was sent or is on
   * its way (`known`), or when the Email was destroyed since the submission began (`gone`). The
   * drafts that earlier tries left go: the Email is the same message. A new try after an unknown end
   * is for everybody it names, as nobody is known to have the message.
   */
  beginSend(messageId: string, num: number, started: number, fanout: NewFanout | null): "begun" | "known" | "gone" {
    return this.transaction(() => {
      const before = this.sendBy(messageId);
      if (before && before.state !== "unknown") return "known";
      if (this.emails([num], false).length === 0) return "gone";
      for (const draft of this.#all<{ num: number }>("SELECT num FROM emails WHERE draft_id = ? AND num <> ?", messageId, num)) this.dropDraft(draft.num);
      this.#run("INSERT OR REPLACE INTO sends (message_id, email, state, started, copy_tries) VALUES (?, ?, 'sending', ?, 0)", messageId, num, started);
      const tried = this.#all<Tried>("SELECT address, started FROM recipients WHERE message_id = ? AND started IS NOT NULL", messageId);
      this.endFanout(messageId, null);
      if (fanout) this.#beginFanout(messageId, started, fanout, tried);
      return "begun";
    });
  }

  /** The message left as `sentId` (null: Email Sending did not say), and the Email is its copy. An answer to a mail that has that id is in its thread. */
  sent(messageId: string, num: number, sentId: string | null): void {
    this.transaction(() => {
      this.#run("UPDATE sends SET state = 'sent', email = ?, sent_id = ?, copy_due = ? WHERE message_id = ?", num, sentId, sentId && Date.now() + COPY_GRACE, messageId);
      if (sentId) this.#run("INSERT OR IGNORE INTO thread_ids (message_id, thread) SELECT ?, thread FROM emails WHERE num = ?", sentId, num);
    });
  }

  /** Another Email takes the place of the copy of a sent message, which is gone. */
  adoptCopy(messageId: string, num: number): void {
    const { sentId } = this.#one<{ sentId: string | null }>("SELECT sent_id AS sentId FROM sends WHERE message_id = ?", messageId)!;
    this.sent(messageId, num, sentId);
  }

  /** The try that started at `started` ended with no word on whether the message left. */
  sendUnknown(messageId: string, started: number): void {
    this.#run("UPDATE sends SET state = 'unknown' WHERE message_id = ? AND state = 'sending' AND started = ?", messageId, started);
  }

  /** Email Sending refused that try: nothing left. */
  sendRefused(messageId: string, started: number): void {
    this.transaction(() => {
      if (this.#one("DELETE FROM sends WHERE message_id = ? AND state = 'sending' AND started = ? RETURNING email", messageId, started)) this.dropFanout(messageId);
    });
  }

  /** Destroys an Email that is still a draft. */
  dropDraft(num: number): void {
    if (this.#one("SELECT 1 FROM email_keywords WHERE num = ? AND keyword = '$draft'", num)) this.destroy(num);
  }

  /** The copy of a sent message, when it still needs its new Message-ID. */
  copyOf(messageId: string): Copy | null {
    return this.#copies("s.message_id = ?", messageId, 1)[0] ?? null;
  }

  dueCopies(limit: number): Copy[] {
    // A copy that was destroyed needs nothing.
    this.#run("UPDATE sends SET copy_due = NULL WHERE copy_due <= ? AND NOT EXISTS (SELECT 1 FROM emails WHERE num = email)", Date.now());
    return this.#copies("s.copy_due <= ?", Date.now(), limit);
  }

  #copies(where: string, value: SqlStorageValue, limit: number): Copy[] {
    return this.#all(
      `SELECT s.message_id AS messageId, s.email, s.sent_id AS sentId, s.copy_tries AS tries, e.blob
       FROM sends s JOIN emails e ON e.num = s.email WHERE s.copy_due IS NOT NULL AND ${where} ORDER BY s.copy_due LIMIT ?`,
      value, limit,
    );
  }

  /**
   * Gives the copy its new bytes, an upload until now. When the Email is gone or has new ones
   * already, they are garbage. The bytes and the header of an Email never change for a client
   * (RFC 8621 §4.1), and it does not ask for them twice: when one can have the old ones, the copy
   * is a new Email in the place of the old one.
   */
  replaceCopy(copy: Copy, blob: string, size: number, headers: string): void {
    this.transaction(() => {
      this.#run("DELETE FROM uploads WHERE blob = ?", blob);
      if (!this.#one("UPDATE emails SET blob = ?, size = ?, headers = ? WHERE num = ? AND blob = ? RETURNING num", blob, size, headers, copy.email, copy.blob)) {
        this.#discard(blob);
        return;
      }
      if (this.#fresh.has(copy.email)) this.#run("UPDATE emails SET updated = ? WHERE num = ?", this.#next(), copy.email);
      else this.#renumber(copy.email);
      this.#run("UPDATE sends SET copy_due = NULL WHERE message_id = ?", copy.messageId);
      this.#release(copy.blob);
    });
  }

  /** The Email with a new number, so with a new id: for a client the old one is destroyed. */
  #renumber(old: number): void {
    const num = this.#next();
    this.#run("UPDATE emails SET num = ?, updated = NULL WHERE num = ?", num, old);
    for (const table of ["email_mailboxes", "email_keywords"]) this.#run(`UPDATE ${table} SET num = ? WHERE num = ?`, num, old);
    this.#run("UPDATE sends SET email = ? WHERE email = ?", num, old);
    this.#run("INSERT INTO tombstones (seq, num) VALUES (?, ?)", this.#next(), old);
  }

  postponeCopy(messageId: string, wait: number): void {
    this.#run("UPDATE sends SET copy_tries = copy_tries + 1, copy_due = ? WHERE message_id = ? AND copy_due IS NOT NULL", Date.now() + wait, messageId);
  }

  // --- One send for each recipient (fanout.ts) -----------------------------------------------

  /**
   * The alarm looks at it when the first send must have ended: a crash after that send does not hold
   * up the rest. The recipients that an earlier try was for (`tried`) are the last ones, the latest
   * at the end: so one that never has a known end does not keep the message from the others.
   */
  #beginFanout(messageId: string, started: number, { blob, subject, recipients }: NewFanout, tried: Tried[]): void {
    const times = new Map(tried.map((t) => [t.address.toLowerCase(), t.started]));
    const rows = recipients.map((address) => ({ address, started: times.get(address.toLowerCase()) ?? null }));
    rows.sort((a, b) => (a.started ?? 0) - (b.started ?? 0));
    this.#run("INSERT INTO fanouts (message_id, blob, subject, until, tries, due) VALUES (?, ?, ?, ?, 0, ?)", messageId, blob, subject, started + FANOUT_LIFE, started + SEND_GRACE);
    this.#run(
      "INSERT INTO recipients (message_id, place, address, state, started) SELECT ?, key, json_extract(value, '$.address'), 'waiting', json_extract(value, '$.started') FROM json_each(?)",
      messageId, JSON.stringify(rows),
    );
  }

  /** True while the try that started at `started` is the last one, and has no end. */
  isTrying(messageId: string, started: number): boolean {
    return this.#one("SELECT 1 FROM sends WHERE message_id = ? AND state = 'sending' AND started = ?", messageId, started) !== undefined;
  }

  /** The recipient is on its way now. False when it did not wait: another try has it. */
  claim(messageId: string, address: string, started: number): boolean {
    return this.#one("UPDATE recipients SET state = 'sending', started = ? WHERE message_id = ? AND address = ? AND state = 'waiting' RETURNING place", started, messageId, address) !== undefined;
  }

  /** That try of the recipient ended, and no copy is known to have left. */
  endTry(messageId: string, address: string, started: number, state: "waiting" | "refused" | "unknown"): void {
    this.#run("UPDATE recipients SET state = ? WHERE message_id = ? AND address = ? AND state = 'sending' AND started = ?", state, messageId, address, started);
  }

  /** A copy left to the recipient as `sentId`: an answer to it is in the thread. The Sent copy gets the first id. */
  sentTo(messageId: string, address: string, sentId: string | null): void {
    this.transaction(() => {
      this.#run("UPDATE recipients SET state = 'sent' WHERE message_id = ? AND address = ?", messageId, address);
      if (sentId === null) return;
      const thread = this.#thread([messageId]);
      if (thread !== null) this.#run("INSERT OR IGNORE INTO thread_ids (message_id, thread) VALUES (?, ?)", sentId, thread);
      this.#run("UPDATE sends SET sent_id = ?, copy_due = ? WHERE message_id = ? AND state = 'sent' AND sent_id IS NULL", sentId, Date.now(), messageId);
    });
  }

  /** The message counts as sent (`sent`), with its first copy to `recipient`, if any: the rest is the alarm's from now on. */
  takeOver(messageId: string, recipient: string | null, sentId: string | null): void {
    if (recipient !== null) this.sentTo(messageId, recipient, sentId);
    this.#run("UPDATE fanouts SET due = ? WHERE message_id = ?", Date.now(), messageId);
  }

  dueFanout(): Fanout | null {
    const row = this.#one<Omit<Fanout, "accepted"> & { state: string }>(
      `SELECT f.message_id AS messageId, f.blob, f.subject, f.until, f.tries, s.sent_id AS sentId, s.state
       FROM fanouts f JOIN sends s ON s.message_id = f.message_id WHERE f.due <= ? ORDER BY f.due LIMIT 1`,
      Date.now(),
    );
    if (!row) return null;
    const { state, ...fanout } = row;
    return { ...fanout, accepted: state === "sent" };
  }

  postponeFanout(messageId: string, tries: number, due: number): void {
    this.#run("UPDATE fanouts SET tries = ?, due = ? WHERE message_id = ?", tries, due, messageId);
  }

  /**
   * The first of the messages that began before this one and still go to this recipient. One with an
   * unknown end goes to nobody by itself, so it is none.
   */
  earlier(messageId: string, address: string): Earlier | null {
    const row = this.#one<Omit<Earlier, "ready"> & { ready: number }>(
      `SELECT f.message_id AS messageId, f.blob, r.address, s.state = 'sent' AND r.state = 'waiting' AS ready
       FROM fanouts f JOIN sends s ON s.message_id = f.message_id JOIN recipients r ON r.message_id = f.message_id
       WHERE r.address = ?1 COLLATE NOCASE AND s.started < (SELECT started FROM sends WHERE message_id = ?2)
         AND (s.state = 'sent' OR s.state = 'sending' AND s.started > ?3)
         AND (r.state = 'waiting' OR r.state = 'sending' AND r.started > ?3)
       ORDER BY s.started LIMIT 1`,
      address, messageId, Date.now() - SEND_GRACE,
    );
    return row ? { ...row, ready: row.ready === 1 } : null;
  }

  /** The recipients in their order. One whose send had no end for too long is `unknown`: the Durable Object stopped in the middle. */
  recipients(messageId: string): Recipient[] {
    this.#run("UPDATE recipients SET state = 'unknown' WHERE message_id = ? AND state = 'sending' AND started <= ?", messageId, Date.now() - SEND_GRACE);
    return this.#all("SELECT address, state FROM recipients WHERE message_id = ? ORDER BY place", messageId);
  }

  /** The recipients that still wait get no other try. */
  giveUp(messageId: string): void {
    this.#run("UPDATE recipients SET state = 'late' WHERE message_id = ? AND state = 'waiting'", messageId);
  }

  /** The message goes to nobody by itself: only the recipients whose send has no known end stay, for the next try by the person. */
  dropFanout(messageId: string): boolean {
    return this.transaction(() => {
      this.#run("DELETE FROM recipients WHERE message_id = ? AND (started IS NULL OR state = 'refused')", messageId);
      const dropped = this.#one<{ blob: string }>("DELETE FROM fanouts WHERE message_id = ? RETURNING blob", messageId);
      if (dropped) this.#release(dropped.blob);
      return dropped !== undefined;
    });
  }

  /** Forgets the recipients. In the same moment the notice, an upload until now, is in the Inbox: so there is never a second one. */
  endFanout(messageId: string, notice: NewEmail | null): void {
    this.transaction(() => {
      const ended = this.dropFanout(messageId);
      this.#run("DELETE FROM recipients WHERE message_id = ?", messageId);
      if (!ended || !notice) return;
      this.#run("DELETE FROM uploads WHERE blob = ?", notice.blob);
      this.#insert(notice);
    });
  }

  // --- The calendar (dav/) -------------------------------------------------------------------

  /** The number of the last change, and the oldest one from which each change is still known. */
  calendar(): { seq: number; forgotten: number } {
    return this.#one("SELECT seq, forgotten FROM calendar")!;
  }

  /** The events that have a date after `after` and before `before` (Unix seconds), or all. */
  events(after = -Infinity, before = Infinity): Listed[] {
    return this.#all("SELECT name, uid, changed, size FROM events WHERE uid IS NOT NULL AND last > ? AND first < ? ORDER BY changed", Math.max(after, -ALWAYS), Math.min(before, ALWAYS));
  }

  /** The events that changed after `since`, with the deleted ones. */
  changedEvents(since: number): Listed[] {
    return this.#all("SELECT name, uid, changed, size FROM events WHERE changed > ? ORDER BY changed", since);
  }

  event(name: string): (Listed & { data: string }) | null {
    return this.#one<Listed & { data: string }>("SELECT name, uid, changed, size, data FROM events WHERE name = ? AND uid IS NOT NULL", name) ?? null;
  }

  /** Makes or replaces the event with this name. A uid has one name, and a name keeps its uid (RFC 4791 §5.3.2.1). */
  putEvent(name: string, event: NewEvent, condition: Condition): Put {
    return this.transaction(() => {
      const before = this.#listed(name);
      if (!condition(before?.changed ?? null)) return "condition";
      const sameUid = before && before.uid !== event.uid ? name : this.#one<{ name: string }>("SELECT name FROM events WHERE uid = ? AND name <> ?", event.uid, name)?.name;
      if (sameUid !== undefined) return { sameUid };
      const { events, bytes } = this.#one<{ events: number; bytes: number }>("SELECT events, bytes FROM calendar")!;
      const more = event.size - (before?.size ?? 0);
      // The events of a full calendar can still change.
      if ((!before && events >= MAX_EVENTS) || bytes + more > MAX_CALENDAR) return "full";
      const changed = this.#calendarChanged(before ? 0 : 1, more);
      this.#run(
        `INSERT INTO events (name, uid, changed, size, first, last, data) VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (name) DO UPDATE SET uid = excluded.uid, changed = excluded.changed, size = excluded.size, first = excluded.first, last = excluded.last, data = excluded.data`,
        name, event.uid, changed, event.size, event.first, event.last, event.data,
      );
      return { changed, made: !before };
    });
  }

  deleteEvent(name: string, condition: Condition): "deleted" | "condition" | "gone" {
    return this.transaction(() => {
      const before = this.#listed(name);
      if (!condition(before?.changed ?? null)) return "condition";
      if (!before) return "gone";
      const changed = this.#calendarChanged(-1, -before.size);
      this.#run("UPDATE events SET uid = NULL, changed = ?, size = 0, first = 0, last = 0, data = NULL WHERE name = ?", changed, name);
      const oldest = this.#one<{ changed: number }>("SELECT changed FROM events INDEXED BY events_gone WHERE uid IS NULL ORDER BY changed DESC LIMIT 1 OFFSET ?", MAX_GONE);
      if (oldest) {
        this.#run("DELETE FROM events INDEXED BY events_gone WHERE uid IS NULL AND changed <= ?", oldest.changed);
        this.#run("UPDATE calendar SET forgotten = ?", oldest.changed);
      }
      return "deleted";
    });
  }

  /** The removal of the mailbox takes its calendar too. */
  dropCalendar(): void {
    this.transaction(() => {
      this.#run("DELETE FROM events");
      this.#run("UPDATE calendar SET events = 0, bytes = 0");
    });
  }

  #listed(name: string): Listed | undefined {
    return this.#one("SELECT name, uid, changed, size FROM events WHERE name = ? AND uid IS NOT NULL", name);
  }

  #calendarChanged(events: number, bytes: number): number {
    return this.#one<{ seq: number }>("UPDATE calendar SET seq = seq + 1, events = events + ?, bytes = bytes + ? RETURNING seq", events, bytes)!.seq;
  }

  // --- The alarm's work (sweep.ts) -----------------------------------------------------------

  /** When the next work is due (Unix ms), or null when there is none. */
  nextDue(): number | null {
    return this.#one<{ due: number | null }>("SELECT MIN(due) AS due FROM (SELECT due FROM deliveries UNION ALL SELECT due FROM uploads UNION ALL SELECT due FROM garbage UNION ALL SELECT copy_due FROM sends UNION ALL SELECT due FROM fanouts)")!.due;
  }

  dueDeliveries(limit: number): (Delivery & Waiting)[] {
    return this.#all("SELECT blob, sender, recipient, size, received, tries FROM deliveries WHERE due <= ? ORDER BY due LIMIT ?", Date.now(), limit);
  }

  postponeDelivery(blob: string, wait: number): void {
    this.#run("UPDATE deliveries SET tries = tries + 1, due = ? WHERE blob = ?", Date.now() + wait, blob);
  }

  /** Forgets a delivery whose bytes never came to R2. */
  dropDelivery(blob: string): void {
    this.#run("DELETE FROM deliveries WHERE blob = ?", blob);
  }

  /** Uploads that nothing imported in their time become garbage. */
  expireUploads(): void {
    this.transaction(() => {
      this.#run("INSERT OR IGNORE INTO garbage (blob, tries, due) SELECT blob, 0, due FROM uploads WHERE due <= ?", Date.now());
      this.#run("DELETE FROM uploads WHERE due <= ?", Date.now());
    });
  }

  dueGarbage(limit: number): Waiting[] {
    return this.#all("SELECT blob, tries FROM garbage WHERE due <= ? ORDER BY due LIMIT ?", Date.now(), limit);
  }

  postponeGarbage(blob: string, wait: number): void {
    this.#run("UPDATE garbage SET tries = tries + 1, due = ? WHERE blob = ?", Date.now() + wait, blob);
  }

  dropGarbage(blobs: string[]): void {
    this.#run("DELETE FROM garbage WHERE blob IN (SELECT value FROM json_each(?))", JSON.stringify(blobs));
  }
}

function conditions(filter: Filter): { from: string; where: string; args: SqlStorageValue[] } {
  const where = ["1"];
  const args: SqlStorageValue[] = [];
  const add = (sql: string, value: SqlStorageValue | undefined) => {
    if (value === undefined) return;
    where.push(sql);
    args.push(value);
  };
  add("mailbox = ?", filter.mailbox);
  add("received >= ?", filter.after);
  add("received < ?", filter.before);
  return { from: filter.mailbox === undefined ? "emails" : "email_mailboxes", where: where.join(" AND "), args };
}

function equal(list: string[], set: Set<string>): boolean {
  return list.length === set.size && list.every((x) => set.has(x));
}
