import { test } from "node:test";
import assert from "node:assert/strict";
import type { HostRow, StoredBooking } from "../src/db.ts";
import { insertBooking } from "../src/db.ts";
import { addressHash, HOST_CAP, INVITEE_CAP_NEW, MailLater, RECIPIENT_CAP_HOST, RECIPIENT_CAP_OTHERS, send } from "../src/email/guard.ts";
import type { Outgoing } from "../src/email/guard.ts";
import type { Mail } from "../src/email/templates.ts";
import type { Env } from "../src/env.ts";
import { notifyJob } from "../src/jobs.ts";
import { DEFAULT_CONFIG } from "../src/model.ts";
import { DAY } from "../src/time.ts";
import { fakeD1 } from "./fakes/d1.ts";
import "./fakes/workers.ts";

const { runJobs } = await import("../src/cron.ts");

const NOW = Date.parse("2026-12-01T10:00:00Z");
const TOMORROW = Date.parse("2026-12-02T00:00:00Z");

function setup(fail = 0) {
  const sent: { to: string; subject: string }[] = [];
  let failures = fail;
  const env = {
    DB: fakeD1(),
    ENV: "production",
    MAIL_FROM: "book@notify.example.com",
    PUBLIC_URL: "https://book.example.com",
    SITE_URL: "",
    EMAIL: {
      async send(m: { to: string; subject: string }) {
        if (failures > 0) {
          failures--;
          throw new Error("provider down");
        }
        sent.push({ to: m.to, subject: m.subject });
        return { messageId: `msg-${sent.length}` };
      },
    },
  } as unknown as Env;
  return { env, sent };
}

async function addHost(env: Env, id: string, createdAt = NOW): Promise<HostRow> {
  const host: HostRow = {
    id, slug: id, name: `Host ${id}`, email: `${id}@example.com`, timezone: "UTC", welcome: "", avatar_url: null, brand_color: null,
    notify_email: 1, locale: "en", api_key_hash: `key-${id}`, created_at: createdAt, mail_suspended_at: null, mail_suspended_reason: null,
  };
  await env.DB.prepare("INSERT INTO hosts (id, slug, name, email, timezone, locale, api_key_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
    .bind(host.id, host.slug, host.name, host.email, host.timezone, host.locale, host.api_key_hash, host.created_at)
    .run();
  return host;
}

const mail = (to: string): Mail => ({ to, fromName: "Host via Hyperbox", replyTo: null, subject: "Hello", text: "Hello", html: "<p>Hello</p>", attachments: [] });
const invitee = (dedupe: string | null = null): Outgoing => ({ template: "confirmation", side: "invitee", bookingId: null, dedupe });
const toHost: Outgoing = { template: "new_booking", side: "host", bookingId: null, dedupe: null };

async function results(env: Env): Promise<string[]> {
  const { results } = await env.DB.prepare("SELECT result FROM mail_log ORDER BY id").all<{ result: string }>();
  return results.map((r) => r.result);
}

test("a new host sends 50 invitee mails a day; then mail waits for the next UTC day and the host gets one notice", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1");
  for (let i = 0; i < INVITEE_CAP_NEW; i++) await send(env, host, mail(`guest${i}@example.com`), invitee(), NOW);
  assert.equal(sent.length, INVITEE_CAP_NEW);
  for (let i = 0; i < 2; i++) {
    await assert.rejects(send(env, host, mail("late@example.com"), invitee(), NOW), (e) => e instanceof MailLater && e.at === TOMORROW);
  }
  assert.equal(sent.length, INVITEE_CAP_NEW + 1);
  assert.equal(sent.at(-1)?.to, "h1@example.com");
  assert.match(sent.at(-1)?.subject ?? "", /wait until tomorrow/);
  // The next day has a new count.
  await send(env, host, mail("late@example.com"), invitee(), TOMORROW + 1);
  assert.equal(sent.at(-1)?.to, "late@example.com");
});

test("a host older than 14 days gets the larger cap", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1", NOW - 15 * DAY);
  for (let i = 0; i <= INVITEE_CAP_NEW; i++) await send(env, host, mail(`guest${i}@example.com`), invitee(), NOW);
  assert.equal(sent.length, INVITEE_CAP_NEW + 1);
});

test("one address gets 5 mails a day from one host and 20 from all other hosts", async () => {
  const { env, sent } = setup();
  const a = await addHost(env, "a");
  for (let i = 0; i <= RECIPIENT_CAP_HOST; i++) await send(env, a, mail("Victim@Example.com"), invitee(), NOW);
  assert.equal(sent.length, RECIPIENT_CAP_HOST);
  assert.equal((await results(env)).at(-1), "recipient_cap");

  const { env: env2, sent: sent2 } = setup();
  for (let i = 0; i <= RECIPIENT_CAP_OTHERS; i++) {
    const h = await addHost(env2, `h${i}`);
    await send(env2, h, mail(i % 2 ? "victim@example.com" : " VICTIM@example.com"), invitee(), NOW);
  }
  assert.equal(sent2.length, RECIPIENT_CAP_OTHERS);
  // The same cap holds for many hosts that signed up with one person's address.
  const own = await addHost(env2, "own");
  await send(env2, own, mail("victim@example.com"), toHost, NOW);
  assert.equal(sent2.length, RECIPIENT_CAP_OTHERS);
});

test("mail to the host's own address stops at 100 a day", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1");
  for (let i = 0; i <= HOST_CAP; i++) await send(env, host, mail(host.email), toHost, NOW);
  assert.equal(sent.length, HOST_CAP);
  assert.equal((await results(env)).at(-1), "host_cap");
});

test("a stopped host sends nothing but its sign-in code; a suppressed address gets nothing", async () => {
  const { env, sent } = setup();
  const host = { ...(await addHost(env, "h1")), mail_suspended_at: NOW - 1000, mail_suspended_reason: "complaint" };
  await send(env, host, mail("guest@example.com"), invitee(), NOW);
  await send(env, host, mail(host.email), toHost, NOW);
  assert.equal(sent.length, 0);
  await send(env, host, mail(host.email), { template: "recovery", side: "host", bookingId: null, dedupe: null }, NOW);
  assert.equal(sent.length, 1);

  const other = await addHost(env, "h2");
  await env.DB.prepare("INSERT INTO suppressed (to_hash, at, reason) VALUES (?, ?, 'complaint')").bind(await addressHash("gone@example.com"), NOW).run();
  await send(env, other, mail("Gone@example.com"), invitee(), NOW);
  assert.equal(sent.length, 1);
  assert.deepEqual(await results(env), ["host_suspended", "host_suspended", "sent", "suppressed"]);
});

test("one action sends one mail; a failed send leaves no mark, so its retry sends", async () => {
  const { env, sent } = setup(1);
  const host = await addHost(env, "h1");
  await assert.rejects(send(env, host, mail("guest@example.com"), invitee("k1"), NOW), /provider down/);
  assert.deepEqual(await results(env), []);
  await send(env, host, mail("guest@example.com"), invitee("k1"), NOW);
  await send(env, host, mail("guest@example.com"), invitee("k1"), NOW);
  assert.equal(sent.length, 1);
  const row = await env.DB.prepare("SELECT result, provider_id FROM mail_log").first<{ result: string; provider_id: string }>();
  assert.deepEqual({ ...row }, { result: "sent", provider_id: "msg-1" });
});

async function bookingJob(env: Env, host: HostRow): Promise<StoredBooking> {
  const config = { ...structuredClone(DEFAULT_CONFIG), scheduleId: "s1", reminders: [] };
  await env.DB.prepare("INSERT INTO event_types (host_id, id, slug, title, description, secret, active, kind, config, position) VALUES (?, 'et1', 'intro', 'Intro', '', 0, 1, 'standard', ?, 0)")
    .bind(host.id, JSON.stringify(config))
    .run();
  const b: StoredBooking = {
    id: "b1", token: "tok_b1", hostId: host.id, eventTypeId: "et1", start: NOW + DAY, end: NOW + DAY + 1800_000, status: "confirmed", name: "Lina",
    email: "lina@example.com", guests: [], answers: {}, timezone: "UTC", location: null, place: "", noShow: false, hostNote: "", cancelReason: "",
    canceledBy: null, rescheduledFrom: null, createdAt: NOW, eventRef: null, icsUid: "b1@test",
  };
  await insertBooking(env.DB, b).run();
  return b;
}

test("the job runner: a job over the cap waits for the next day and keeps its tries; two jobs for one action send once", async () => {
  const { env, sent } = setup();
  const host = await addHost(env, "h1");
  const b = await bookingJob(env, host);
  for (let i = 0; i < INVITEE_CAP_NEW; i++) {
    await env.DB.prepare("INSERT INTO mail_log (at, host_id, template, side, to_hash, result) VALUES (?, 'h1', 'confirmation', 'invitee', ?, 'sent')").bind(NOW - 1000, `x${i}`).run();
  }
  await notifyJob(env.DB, host.id, b.id, { template: "confirmation", to: "invitee" }, NOW).run();
  await runJobs(env, NOW);
  const job = await env.DB.prepare("SELECT run_at, attempts, done_at FROM jobs").first<{ run_at: number; attempts: number; done_at: number | null }>();
  assert.deepEqual({ ...job }, { run_at: TOMORROW, attempts: 0, done_at: null });
  assert.deepEqual(sent.map((m) => m.to), ["h1@example.com"]);

  await notifyJob(env.DB, host.id, b.id, { template: "confirmation", to: "invitee" }, TOMORROW).run();
  await runJobs(env, TOMORROW);
  assert.deepEqual(sent.map((m) => m.to), ["h1@example.com", "lina@example.com"]);
});
