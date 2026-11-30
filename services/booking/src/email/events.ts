// Bounces and spam complaints from Email Sending (a Queues event subscription on the sending
// domain). The address never gets mail again, and a host whose mail people report, or whose mail
// bounces too often, stops sending until the owner lifts the stop by hand (README.md).

import type { HostRow } from "../db.ts";
import { hostById } from "../db.ts";
import type { Env } from "../env.ts";
import { DAY } from "../time.ts";
import { addressHash, send } from "./guard.ts";
import { deliver } from "./send.ts";
import { renderAbuseReport, renderHostNotice } from "./templates.ts";

/** The fields this service reads; the rest of the event is not stored. */
export interface MailEvent {
  type: string;
  payload: { messageId: string; recipient: string; bounce?: { type?: string } };
}

/** A host stops when its bounce rate is above this, over at least BOUNCE_MIN mails in a week. */
export const BOUNCE_RATE = 0.1;
export const BOUNCE_MIN = 10;

/**
 * Handles one event. Queues can send an event twice: each step is safe to repeat, and the
 * owner and the host get mail only when the stop is new.
 */
export async function mailEvent(env: Env, e: MailEvent, now: number): Promise<void> {
  const complaint = e.type === "cf.email.sending.message.complained";
  const bounce = e.type === "cf.email.sending.message.bounced";
  if (!complaint && !bounce) return;
  const reason = complaint ? "complaint" : "bounce";
  // A soft bounce that ran out of retries is also a bounce for the rate, but the address may work later.
  if (complaint || e.payload.bounce?.type !== "soft") {
    await env.DB.prepare("INSERT INTO suppressed (to_hash, at, reason) VALUES (?, ?, ?) ON CONFLICT (to_hash) DO NOTHING")
      .bind(await addressHash(e.payload.recipient), now, reason)
      .run();
  }
  const row = await env.DB.prepare("SELECT host_id FROM mail_log WHERE provider_id = ?").bind(e.payload.messageId).first<{ host_id: string }>();
  if (!row) return;
  await env.DB.prepare("UPDATE mail_log SET result = ? WHERE provider_id = ? AND result <> 'complaint'").bind(reason, e.payload.messageId).run();
  const host = await hostById(env.DB, row.host_id);
  if (!host || host.mail_suspended_at !== null) return;

  let why: string | null = complaint ? "A recipient reported a booking email as spam." : null;
  if (!why) {
    const r = (await env.DB.prepare(
      "SELECT COUNT(*) AS sent, COALESCE(SUM(result = 'bounce'), 0) AS bounced FROM mail_log WHERE host_id = ? AND at >= ? AND provider_id IS NOT NULL",
    )
      .bind(host.id, now - 7 * DAY)
      .first<{ sent: number; bounced: number }>()) ?? { sent: 0, bounced: 0 };
    if (r.sent >= BOUNCE_MIN && r.bounced / r.sent > BOUNCE_RATE) why = `${r.bounced} of ${r.sent} booking emails in 7 days bounced.`;
  }
  if (why) await suspend(env, host, why, now);
}

async function suspend(env: Env, host: HostRow, why: string, now: number): Promise<void> {
  // The report goes first: when it fails, the event comes again and the host is not stopped yet.
  await deliver(env, renderAbuseReport(env.ABUSE_ADDRESS, host, why));
  const set = await env.DB.prepare("UPDATE hosts SET mail_suspended_at = ?, mail_suspended_reason = ? WHERE id = ? AND mail_suspended_at IS NULL")
    .bind(now, why, host.id)
    .run();
  if (set.meta.changes !== 1) return;
  const stopped = { ...host, mail_suspended_at: now, mail_suspended_reason: why };
  await send(env, stopped, renderHostNotice("mail_suspended", host, {}), { template: "mail_suspended", side: "host", bookingId: null, dedupe: `mail_suspended:${host.id}:${now}` }, now);
}

/** The queue consumer: each event alone, so one bad event does not hold back the others. */
export async function mailEvents(env: Env, batch: MessageBatch<MailEvent>): Promise<void> {
  for (const m of batch.messages) {
    try {
      await mailEvent(env, m.body, Date.now());
      m.ack();
    } catch (e) {
      console.error("mail event", e instanceof Error ? e.message : e);
      m.retry();
    }
  }
}
