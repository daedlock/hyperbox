import { test } from "node:test";
import assert from "node:assert/strict";
import type { HostRow } from "../src/db.ts";
import { hostById } from "../src/db.ts";
import { mailEvent } from "../src/email/events.ts";
import type { MailEvent } from "../src/email/events.ts";
import { send } from "../src/email/guard.ts";
import type { Env } from "../src/env.ts";
import { DAY } from "../src/time.ts";
import { addHost, mail, NOW, setup } from "./fakes/mail.ts";

const event = (kind: "bounced" | "complained", messageId: string, recipient: string, bounce: "hard" | "soft" = "hard"): MailEvent => ({
  type: `cf.email.sending.message.${kind}`,
  payload: { messageId, recipient, ...(kind === "bounced" ? { bounce: { type: bounce } } : {}) },
});

/** Sends `n` invitee mails from the host; returns their provider ids. */
async function mails(env: Env, host: HostRow, n: number, sent: { to: string }[]): Promise<string[]> {
  const ids: string[] = [];
  for (let i = 0; i < n; i++) {
    await send(env, host, mail(`${host.id}-guest${i}@example.com`), { template: "confirmation", side: "invitee", bookingId: null, dedupe: null }, NOW);
    ids.push(`msg-${sent.length}`);
  }
  return ids;
}

test("a complaint suppresses the address and stops the host; the owner and the host hear once", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1");
  const [id] = await mails(env, host, 1, sent);
  for (let i = 0; i < 2; i++) await mailEvent(env, event("complained", id, "h1-guest0@example.com"), NOW + 1000);

  const stopped = await hostById(env.DB, "h1");
  assert.equal(stopped?.mail_suspended_at, NOW + 1000);
  assert.match(stopped?.mail_suspended_reason ?? "", /reported a booking email as spam/);
  assert.deepEqual(sent.slice(1).map((m) => m.to), ["abuse@example.com", "h1@example.com"]);
  assert.match(sent[1].subject, /Booking mail stopped: h1/);

  // Nothing more goes out from the stopped host, and no host mails the reported address.
  await send(env, stopped as HostRow, mail("new@example.com"), { template: "confirmation", side: "invitee", bookingId: null, dedupe: null }, NOW + 2000);
  const other = await addHost(env, "h2");
  await send(env, other, mail("H1-Guest0@example.com"), { template: "confirmation", side: "invitee", bookingId: null, dedupe: null }, NOW + 2000);
  assert.equal(sent.length, 3);
});

test("bounces stop a host only above 10% of at least 10 mails in 7 days", async () => {
  const { env, sent } = setup();
  const few = await addHost(env, "few");
  const [a] = await mails(env, few, 5, sent);
  await mailEvent(env, event("bounced", a, "few-guest0@example.com"), NOW);
  assert.equal((await hostById(env.DB, "few"))?.mail_suspended_at, null, "1 bounce in 5 mails");

  const many = await addHost(env, "many");
  const ids = await mails(env, many, 12, sent);
  await mailEvent(env, event("bounced", ids[0], "many-guest0@example.com"), NOW);
  assert.equal((await hostById(env.DB, "many"))?.mail_suspended_at, null, "1 bounce in 12 mails");
  await mailEvent(env, event("bounced", ids[1], "many-guest1@example.com"), NOW);
  assert.match((await hostById(env.DB, "many"))?.mail_suspended_reason ?? "", /2 of 12 booking emails in 7 days bounced/);

  // Mail older than 7 days does not count.
  const old = await addHost(env, "old");
  const oldIds = await mails(env, old, 12, sent);
  await env.DB.prepare("UPDATE mail_log SET at = ? WHERE host_id = 'old'").bind(NOW - 8 * DAY).run();
  await mailEvent(env, event("bounced", oldIds[0], "old-guest0@example.com"), NOW);
  await mailEvent(env, event("bounced", oldIds[1], "old-guest1@example.com"), NOW);
  assert.equal((await hostById(env.DB, "old"))?.mail_suspended_at, null);
});

test("a soft bounce counts for the rate but does not suppress; an unknown mail only suppresses", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1");
  const [id] = await mails(env, host, 1, sent);
  await mailEvent(env, event("bounced", id, "h1-guest0@example.com", "soft"), NOW);
  assert.equal(await env.DB.prepare("SELECT COUNT(*) AS n FROM suppressed").first("n"), 0);
  assert.equal(await env.DB.prepare("SELECT result FROM mail_log WHERE provider_id = ?").bind(id).first("result"), "bounce");

  await mailEvent(env, event("complained", "msg-unknown", "someone@example.com"), NOW);
  assert.equal(await env.DB.prepare("SELECT COUNT(*) AS n FROM suppressed").first("n"), 1);
  assert.equal((await hostById(env.DB, "h1"))?.mail_suspended_at, null);
});

test("a failed report leaves the host running, so the retried event reports again", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1");
  const [id] = await mails(env, host, 1, sent);
  const email = env.EMAIL as unknown as { send: (m: unknown) => Promise<unknown> };
  const real = email.send;
  email.send = async () => {
    throw new Error("provider down");
  };
  await assert.rejects(mailEvent(env, event("complained", id, "h1-guest0@example.com"), NOW), /provider down/);
  assert.equal((await hostById(env.DB, "h1"))?.mail_suspended_at, null);
  email.send = real;
  await mailEvent(env, event("complained", id, "h1-guest0@example.com"), NOW);
  assert.deepEqual(sent.slice(1).map((m) => m.to), ["abuse@example.com", "h1@example.com"]);
});
