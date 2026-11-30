import type { Env } from "../env.ts";
import { isDev } from "../env.ts";
import type { Mail } from "./templates.ts";

/**
 * Sends through Cloudflare Email Service and returns its message id. In dev, and while no mail
 * domain is set up, the mail lands in the outbox table instead (no id). Only the guard calls it.
 */
export async function deliver(env: Env, m: Mail): Promise<string | null> {
  if (isDev(env) || !env.EMAIL) {
    await env.DB.prepare("INSERT INTO outbox (at, to_addr, from_name, reply_to, subject, text, html, attachments) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
      .bind(Date.now(), m.to, m.fromName, m.replyTo, m.subject, m.text, m.html, JSON.stringify(m.attachments))
      .run();
    return null;
  }
  const sent = await env.EMAIL.send({
    to: m.to,
    from: { email: env.MAIL_FROM, name: m.fromName },
    ...(m.replyTo ? { replyTo: m.replyTo } : {}),
    subject: m.subject,
    text: m.text,
    html: m.html,
    attachments: m.attachments.map((a) => ({ content: a.content, filename: a.filename, type: a.type, disposition: "attachment" as const })),
  });
  return sent.messageId;
}
