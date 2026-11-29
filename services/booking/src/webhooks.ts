// Webhook delivery: the body signed with HMAC-SHA256 of the webhook's secret.

import { hmacSha256Hex, hostKey, unseal } from "./crypto.ts";
import type { Env } from "./env.ts";
import type { WebhookPayload } from "./jobs.ts";

export const webhookAad = (hostId: string, id: string) => `webhook:${hostId}:${id}`;

export async function webhookSecret(env: Env, hostId: string, id: string, sealed: string): Promise<string> {
  return unseal(await hostKey(env.MASTER_KEY, hostId), sealed, webhookAad(hostId, id));
}

/** Throws when the receiver does not take it, so the job is retried. */
export async function deliverWebhook(env: Env, hostId: string, p: WebhookPayload): Promise<void> {
  const row = await env.DB.prepare("SELECT url, secret FROM webhooks WHERE host_id = ? AND id = ?").bind(hostId, p.webhookId).first<{ url: string; secret: string }>();
  if (!row) return;
  const signature = await hmacSha256Hex(await webhookSecret(env, hostId, p.webhookId, row.secret), p.body);
  const res = await fetch(row.url, {
    method: "POST",
    body: p.body,
    redirect: "manual",
    signal: AbortSignal.timeout(10_000),
    headers: {
      "content-type": "application/json",
      "user-agent": "Hyperbox-Booking/1",
      "x-hyperbox-event": p.type,
      "x-hyperbox-signature": signature,
    },
  });
  await res.body?.cancel();
  if (res.status < 200 || res.status >= 300) throw new Error(`webhook answered ${res.status}`);
}
