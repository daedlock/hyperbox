import { test } from "node:test";
import assert from "node:assert/strict";
import { gzipSync } from "node:zlib";
import worker, { type Env, MAX_GZIP, releaseDownloads } from "../src/index.ts";
import { allowed, check } from "../src/schema.ts";
import schema from "../src/schema.json" with { type: "json" };

const ID = "0b6f0c8e-3c2d-4f1a-9e7b-2d4c6a8e0f12";
const NOW = Date.now();

function env(): Env {
  return { POSTHOG_KEY: "phc_test", POSTHOG_HOST: "eu.i.posthog.test" };
}

// Every fetch the worker makes, answered with `status`.
function capture(status = 200, answer: unknown = {}) {
  const calls: { url: string; body: any }[] = [];
  globalThis.fetch = (async (url: string, init: RequestInit) => {
    calls.push({ url, body: init.body ? JSON.parse(init.body as string) : undefined });
    return new Response(JSON.stringify(answer), { status });
  }) as typeof fetch;
  return calls;
}

function post(body: unknown, opts: { gzip?: boolean; country?: string; raw?: Uint8Array } = {}) {
  const json = new TextEncoder().encode(JSON.stringify(body));
  const bytes = opts.raw ?? (opts.gzip === false ? json : gzipSync(json));
  const req = new Request("https://t.example.com/batch", {
    method: "POST",
    body: bytes,
    headers: { "content-type": "application/json", ...(opts.gzip === false ? {} : { "content-encoding": "gzip" }), "cf-connecting-ip": "203.0.113.9" },
  });
  if (opts.country) Object.defineProperty(req, "cf", { value: { country: opts.country } });
  return req;
}

const good = {
  id: ID,
  common: { version: "0.3.1", os: "linux", os_version: "6.18", arch: "x86_64", install: "appimage" },
  events: [
    { event: "app_started", at: NOW - 1000, props: { first_run: true, start_ms: 420, desktop: "kde", session: "wayland", scale: 1.5, gpu: "nvidia" } },
    { event: "feature_used", at: NOW, props: { feature: "reply", count: 3, via: "key" } },
  ],
};

test("the team's own install keeps its internal mark", async () => {
  const calls = capture();
  const res = await worker.fetch(post({ ...good, common: { ...good.common, internal: true } }, { country: "DE" }), env());
  assert.equal(res.status, 204);
  assert.equal(calls[0].body.batch[0].properties.internal, true);
});

test("a batch goes to PostHog with the common properties, the country and no address", async () => {
  const calls = capture();
  const res = await worker.fetch(post(good, { country: "DE" }), env());
  assert.equal(res.status, 204);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "https://eu.i.posthog.test/batch/");
  const { api_key, batch } = calls[0].body;
  assert.equal(api_key, "phc_test");
  assert.equal(batch.length, 2);
  assert.equal(batch[0].distinct_id, ID);
  assert.equal(batch[0].event, "app_started");
  assert.deepEqual(batch[1].properties, {
    version: "0.3.1", os: "linux", os_version: "6.18", arch: "x86_64", install: "appimage",
    feature: "reply", count: 3, via: "key",
    source: "app", $geoip_country_code: "DE", $geoip_disable: true, $process_person_profile: false,
  });
  assert.ok(!JSON.stringify(calls[0].body).includes("203.0.113.9"));
});

test("an unknown event, an unknown property and a wrong value are dropped", () => {
  const out = check({
    id: ID,
    common: { version: "0.3.1", os: "windows", email: "a@example.com" },
    events: [
      { event: "secret", at: NOW, props: {} },
      { event: "feature_used", at: NOW, props: { feature: "reply", count: -1, via: "key", subject: "Hello", page: "nope" } },
      { event: "crash", at: NOW, props: { ran_s: 30, screen: "mail", panic_at: "/home/me/.cargo/registry/x.rs:4" } },
      { event: "crash", at: NOW, props: { panic_at: "crates/app/src/service.rs:120" } },
      { event: "qml_error", at: NOW, props: { file: "../../etc/passwd.qml", line: 3 } },
    ],
  }, NOW)!;
  assert.deepEqual(out.common, { version: "0.3.1" });
  assert.deepEqual(out.events.map((e) => e.event), ["feature_used", "crash", "crash", "qml_error"]);
  assert.deepEqual(out.events[0].props, { feature: "reply", via: "key" });
  assert.deepEqual(out.events[1].props, { ran_s: 30, screen: "mail" });
  assert.deepEqual(out.events[2].props, { panic_at: "crates/app/src/service.rs:120" });
  assert.deepEqual(out.events[3].props, { line: 3 });
});

test("events too old or from the future are dropped", () => {
  const out = check({ id: ID, events: [
    { event: "render_fallback", at: NOW - 9 * 86400e3, props: { count: 1 } },
    { event: "render_fallback", at: NOW + 2 * 3600e3, props: { count: 1 } },
    { event: "render_fallback", at: "yesterday", props: { count: 1 } },
    { event: "render_fallback", at: NOW - 7 * 86400e3, props: { count: 1 } },
  ] }, NOW)!;
  assert.equal(out.events.length, 1);
});

test("a body that is not a batch is refused and nothing goes on", async () => {
  const calls = capture();
  for (const body of [{ id: "not-a-uuid", events: [] }, { id: ID }, [1, 2], "x"]) {
    assert.equal((await worker.fetch(post(body), env())).status, 400);
  }
  assert.equal((await worker.fetch(post(null, { raw: new TextEncoder().encode("{oops") , gzip: false }), env())).status, 400);
  assert.equal(calls.length, 0);
});

test("a batch with no allowed event sends nothing", async () => {
  const calls = capture();
  const res = await worker.fetch(post({ id: ID, events: [{ event: "nope", at: NOW, props: {} }] }), env());
  assert.equal(res.status, 204);
  assert.equal(calls.length, 0);
});

test("a large body or a gzip bomb is refused", async () => {
  capture();
  const big = new Uint8Array(MAX_GZIP + 1);
  assert.equal((await worker.fetch(post(null, { raw: big, gzip: false }), env())).status, 413);
  // 4 MB of spaces packs into a few KB.
  const bomb = gzipSync(Buffer.alloc(4 << 20, 32));
  assert.ok(bomb.length < MAX_GZIP);
  assert.equal((await worker.fetch(post(null, { raw: bomb }), env())).status, 413);
});

test("a plain JSON body is read too", async () => {
  const calls = capture();
  assert.equal((await worker.fetch(post(good, { gzip: false }), env())).status, 204);
  assert.equal(calls.length, 1);
});

test("PostHog failing gives 503, so the app keeps the batch", async () => {
  capture(500);
  assert.equal((await worker.fetch(post(good), env())).status, 503);
});

test("the address limit gives 429", async () => {
  capture();
  const limited = { ...env(), IP_LIMIT: { limit: async () => ({ success: false }) } as unknown as RateLimit };
  assert.equal((await worker.fetch(post(good), limited)).status, 429);
});

test("other paths and methods are 404", async () => {
  capture();
  assert.equal((await worker.fetch(new Request("https://t.example.com/batch"), env())).status, 404);
  assert.equal((await worker.fetch(new Request("https://t.example.com/", { method: "POST" }), env())).status, 404);
});

test("the daily run sends each release file's download count", async () => {
  const calls: { url: string; body: any }[] = [];
  globalThis.fetch = (async (url: string, init: RequestInit) => {
    calls.push({ url, body: init.body ? JSON.parse(init.body as string) : undefined });
    if (url.includes("api.github.com")) {
      return new Response(JSON.stringify([
        { tag_name: "v0.3.1", assets: [{ name: "Hyperbox-0.3.1-linux-x86_64.AppImage", download_count: 120 }, { name: "Hyperbox-0.3.1-macos-arm64.dmg", download_count: 40 }] },
        { tag_name: "v0.4.0", draft: true, assets: [{ name: "x", download_count: 1 }] },
      ]));
    }
    return new Response("{}");
  }) as typeof fetch;
  await releaseDownloads(env());
  const sent = calls.filter((c) => c.url.includes("posthog")).flatMap((c) => c.body.batch);
  assert.deepEqual(sent.map((e: any) => [e.event, e.properties.file, e.properties.count]), [
    ["release_downloads", "Hyperbox-0.3.1-linux-x86_64.AppImage", 120],
    ["release_downloads", "Hyperbox-0.3.1-macos-arm64.dmg", 40],
  ]);
});

test("every kind in schema.json is known", () => {
  const rules = [...Object.values(schema.common), ...Object.values(schema.events).flatMap((e) => Object.values(e))];
  for (const rule of rules) assert.doesNotThrow(() => allowed(rule as string | string[], null));
});
