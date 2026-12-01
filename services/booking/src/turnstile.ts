// Cloudflare Turnstile on "Book": anyone can type any address into the public booking form, and a
// booking mails it. The check stops scripts that book in bulk; the per-IP limit stays as well.
// The check is on while TURNSTILE_SITE_KEY is set (production), and off in dev.

import type { Env } from "./env.ts";
import { isDev } from "./env.ts";
import { HttpError } from "./http.ts";

const SITEVERIFY = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

/** The site key the booking page renders the widget with; null while the check is off. */
export function turnstileSiteKey(env: Env): string | null {
  return isDev(env) || !env.TURNSTILE_SITE_KEY ? null : env.TURNSTILE_SITE_KEY;
}

const refused = () => new HttpError(400, "bot_check", "Hyperbox could not check this browser. Refresh the page and try again.");

export async function checkTurnstile(env: Env, token: unknown, ip: string): Promise<void> {
  if (!turnstileSiteKey(env)) return;
  if (!env.TURNSTILE_SECRET) throw new Error("TURNSTILE_SECRET is not set");
  if (typeof token !== "string" || token.length === 0 || token.length > 2048) throw refused();
  const body = new URLSearchParams({ secret: env.TURNSTILE_SECRET, response: token });
  if (ip !== "unknown") body.set("remoteip", ip);
  const res = await fetch(SITEVERIFY, { method: "POST", body });
  if (!res.ok) throw new Error(`Turnstile answered ${res.status}`);
  const out = (await res.json()) as { success?: boolean; action?: string };
  if (out.success !== true || out.action !== "book") throw refused();
}
