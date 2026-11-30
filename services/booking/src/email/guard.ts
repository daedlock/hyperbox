// The mail guard: every mail goes through send(). Anyone can make a host, so the service must not
// become a way to mail strangers: a stopped host sends nothing, a bounced or reported address gets
// nothing, each host and each address has a daily cap, and one action sends one mail.

import type { HostRow } from "../db.ts";
import type { Env } from "../env.ts";
import { sha256Hex } from "../ids.ts";
import { DAY } from "../time.ts";
import { deliver } from "./send.ts";
import { renderHostNotice } from "./templates.ts";
import type { Mail } from "./templates.ts";

/** Who reads the mail: an invitee (any address) or the host (the address of the host's account). */
export type Side = "invitee" | "host";

export interface Outgoing {
  template: string;
  side: Side;
  bookingId: string | null;
  /** One mail for each action: a second mail with the same key is not sent. Null: no such check. */
  dedupe: string | null;
}

/** Mail to invitees for each host and UTC day: new hosts get a smaller cap. */
export const INVITEE_CAP_NEW = 50;
export const INVITEE_CAP = 300;
export const NEW_HOST_DAYS = 14;
/** Mail to the host's own address for each UTC day. */
export const HOST_CAP = 100;
/** Mail to one address for each UTC day: from one host to its invitee, and from all other hosts. */
export const RECIPIENT_CAP_HOST = 5;
export const RECIPIENT_CAP_OTHERS = 20;

/** Mail that still goes to a stopped host: without it, the host cannot sign in or learn why. */
const TO_STOPPED_HOST = new Set(["recovery", "mail_suspended"]);

/** The host's invitee cap is full: the job waits until `at` (the next UTC day). */
export class MailLater extends Error {
  readonly at: number;
  constructor(at: number) {
    super("The host's daily mail cap is full.");
    this.at = at;
  }
}

export const addressHash = (to: string) => sha256Hex(to.trim().toLowerCase());

const dayStart = (now: number) => Math.floor(now / DAY) * DAY;

export function inviteeCap(host: HostRow, now: number): number {
  return now - host.created_at < NEW_HOST_DAYS * DAY ? INVITEE_CAP_NEW : INVITEE_CAP;
}

function log(env: Env, host: HostRow, o: Outgoing, toHash: string, result: string, now: number, dedupe: string | null = null): D1PreparedStatement {
  return env.DB.prepare("INSERT INTO mail_log (at, host_id, booking_id, template, side, to_hash, result, dedupe) VALUES (?, ?, ?, ?, ?, ?, ?, ?)").bind(
    now,
    host.id,
    o.bookingId,
    o.template,
    o.side,
    toHash,
    result,
    dedupe,
  );
}

interface Counts {
  invitee: number;
  host: number;
  toFromHost: number;
  toFromOthers: number;
}

/**
 * Sends `mail` unless a rule holds it back; a held-back mail gets a log row and no error, because
 * a retry would not change the answer. Throws MailLater when the host's invitee cap is full, and
 * the send's own error when the provider fails (the row is removed, so the retry can send).
 */
export async function send(env: Env, host: HostRow, mail: Mail, o: Outgoing, now: number): Promise<void> {
  const toHash = await addressHash(mail.to);
  if (host.mail_suspended_at !== null && !TO_STOPPED_HOST.has(o.template)) {
    await log(env, host, o, toHash, "host_suspended", now).run();
    return;
  }
  if (await env.DB.prepare("SELECT 1 FROM suppressed WHERE to_hash = ?").bind(toHash).first()) {
    await log(env, host, o, toHash, "suppressed", now).run();
    return;
  }

  const c = (await env.DB.prepare(
    `SELECT
       COALESCE(SUM(host_id = ?1 AND side = 'invitee'), 0) AS invitee,
       COALESCE(SUM(host_id = ?1 AND side = 'host'), 0) AS host,
       COALESCE(SUM(host_id = ?1 AND to_hash = ?2), 0) AS toFromHost,
       COALESCE(SUM(host_id <> ?1 AND to_hash = ?2), 0) AS toFromOthers
     FROM mail_log WHERE at >= ?3 AND result IN ('sending', 'sent', 'bounce', 'complaint') AND (host_id = ?1 OR to_hash = ?2)`,
  )
    .bind(host.id, toHash, dayStart(now))
    .first<Counts>()) as Counts;

  if (o.side === "invitee") {
    if (c.invitee >= inviteeCap(host, now)) {
      await capNotice(env, host, now);
      throw new MailLater(dayStart(now) + DAY);
    }
    if (c.toFromHost >= RECIPIENT_CAP_HOST || c.toFromOthers >= RECIPIENT_CAP_OTHERS) {
      await log(env, host, o, toHash, "recipient_cap", now).run();
      return;
    }
  } else if (c.host >= HOST_CAP || c.toFromOthers >= RECIPIENT_CAP_OTHERS) {
    await log(env, host, o, toHash, c.host >= HOST_CAP ? "host_cap" : "recipient_cap", now).run();
    return;
  }

  // The row is written before the send: a second mail with the same key stops at the unique index.
  let id: number;
  try {
    const row = await log(env, host, o, toHash, "sending", now, o.dedupe).run();
    id = row.meta.last_row_id;
  } catch (e) {
    if (String(e).includes("UNIQUE constraint failed")) return;
    throw e;
  }
  let providerId: string | null;
  try {
    providerId = await deliver(env, mail);
  } catch (e) {
    await env.DB.prepare("DELETE FROM mail_log WHERE id = ?").bind(id).run();
    throw e;
  }
  await env.DB.prepare("UPDATE mail_log SET result = 'sent', provider_id = ? WHERE id = ?").bind(providerId, id).run();
}

/** Tells the host once a day that invitee mail waits for the next day. */
async function capNotice(env: Env, host: HostRow, now: number): Promise<void> {
  const mail = renderHostNotice("mail_limit", host, { cap: inviteeCap(host, now) });
  await send(env, host, mail, { template: "mail_limit", side: "host", bookingId: null, dedupe: `mail_limit:${host.id}:${dayStart(now)}` }, now);
}
