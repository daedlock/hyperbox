// A service env for mail tests: D1 in memory and an Email binding that records what it sends.

import type { HostRow } from "../../src/db.ts";
import type { Mail } from "../../src/email/templates.ts";
import type { Env } from "../../src/env.ts";
import { fakeD1 } from "./d1.ts";

export const NOW = Date.parse("2026-12-01T10:00:00Z");

export function setup(fail = 0) {
  const sent: { to: string; subject: string }[] = [];
  let failures = fail;
  const env = {
    DB: fakeD1(),
    ENV: "production",
    MAIL_FROM: "book@notify.example.com",
    PUBLIC_URL: "https://book.example.com",
    SITE_URL: "",
    ABUSE_ADDRESS: "abuse@example.com",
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

export async function addHost(env: Env, id: string, createdAt = NOW): Promise<HostRow> {
  const host: HostRow = {
    id, slug: id, name: `Host ${id}`, email: `${id}@example.com`, timezone: "UTC", welcome: "", avatar_url: null, brand_color: null,
    notify_email: 1, locale: "en", api_key_hash: `key-${id}`, created_at: createdAt, mail_suspended_at: null, mail_suspended_reason: null,
  };
  await env.DB.prepare("INSERT INTO hosts (id, slug, name, email, timezone, locale, api_key_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
    .bind(host.id, host.slug, host.name, host.email, host.timezone, host.locale, host.api_key_hash, host.created_at)
    .run();
  return host;
}

export const mail = (to: string): Mail => ({ to, fromName: "Host via Hyperbox", replyTo: null, subject: "Hello", text: "Hello", html: "<p>Hello</p>", attachments: [] });
