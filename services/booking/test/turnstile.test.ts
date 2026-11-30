import { test } from "node:test";
import assert from "node:assert/strict";
import type { Env } from "../src/env.ts";
import { HttpError } from "../src/http.ts";
import { checkTurnstile, turnstileSiteKey } from "../src/turnstile.ts";

const env = (over: Partial<Env> = {}) => ({ ENV: "production", TURNSTILE_SITE_KEY: "site-key", TURNSTILE_SECRET: "secret", ...over }) as Env;

/** Replaces fetch with Cloudflare's answer; returns the form bodies sent to siteverify. */
function siteverify(answer: unknown, status = 200): URLSearchParams[] {
  const sent: URLSearchParams[] = [];
  globalThis.fetch = (async (_url: string, init: RequestInit) => {
    sent.push(init.body as URLSearchParams);
    return new Response(JSON.stringify(answer), { status });
  }) as typeof fetch;
  return sent;
}

const refused = (e: unknown) => e instanceof HttpError && e.status === 400 && e.code === "bot_check";

test("a valid token for the book action passes; the secret and the client address go to Cloudflare", async () => {
  const sent = siteverify({ success: true, action: "book" });
  await checkTurnstile(env(), "token-1", "203.0.113.9");
  assert.equal(sent[0].get("secret"), "secret");
  assert.equal(sent[0].get("response"), "token-1");
  assert.equal(sent[0].get("remoteip"), "203.0.113.9");
});

test("a missing, refused or other-action token is refused", async () => {
  siteverify({ success: true, action: "book" });
  for (const token of [undefined, "", 42, "x".repeat(2049)]) await assert.rejects(checkTurnstile(env(), token, "203.0.113.9"), refused);
  siteverify({ success: false, "error-codes": ["invalid-input-response"] });
  await assert.rejects(checkTurnstile(env(), "token-1", "203.0.113.9"), refused);
  siteverify({ success: false, action: "book" });
  await assert.rejects(checkTurnstile(env(), "token-1", "203.0.113.9"), refused);
  siteverify({ success: true, action: "login" });
  await assert.rejects(checkTurnstile(env(), "token-1", "203.0.113.9"), refused);
});

test("dev and a missing site key turn the check off; a site key without its secret fails loudly", async () => {
  const sent = siteverify({ success: false });
  await checkTurnstile(env({ ENV: "dev" }), undefined, "unknown");
  await checkTurnstile(env({ TURNSTILE_SITE_KEY: undefined }), undefined, "unknown");
  assert.equal(sent.length, 0);
  assert.equal(turnstileSiteKey(env({ ENV: "dev" })), null);
  assert.equal(turnstileSiteKey(env()), "site-key");
  await assert.rejects(checkTurnstile(env({ TURNSTILE_SECRET: undefined }), "token-1", "unknown"), /TURNSTILE_SECRET/);
  siteverify({}, 500);
  await assert.rejects(checkTurnstile(env(), "token-1", "unknown"), /Turnstile answered 500/);
});
