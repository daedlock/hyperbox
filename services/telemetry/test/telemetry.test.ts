import { test } from "node:test";
import assert from "node:assert/strict";
import { gzipSync } from "node:zlib";
import worker, { type Env, MAX_GZIP, exception, releaseDownloads } from "../src/index.ts";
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
    { event: "app.started", at: NOW - 1000, props: { first_run: true, start_ms: 420, desktop: "kde", session: "wayland", scale: 1.5, gpu: "nvidia" } },
    { event: "app.mail.reply.started", at: NOW, props: { via: "shortcut" } },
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
  assert.equal(batch[0].event, "app.started");
  assert.equal(batch[1].event, "app.mail.reply.started");
  assert.deepEqual(batch[1].properties, {
    version: "0.3.1", os: "linux", os_version: "6.18", arch: "x86_64", install: "appimage",
    via: "shortcut",
    source: "app", $geoip_country_code: "DE", $geoip_disable: true, $process_person_profile: false,
  });
  assert.ok(!JSON.stringify(calls[0].body).includes("203.0.113.9"));
});

test("an event's run becomes its PostHog session; a run that is not a UUID v7 is dropped", async () => {
  const calls = capture();
  const run = "019b0a6e-2f4c-7a1b-9c3d-4e5f60718293";
  const body = {
    ...good,
    events: [
      { event: "app.quit", at: NOW, props: { ran_s: 300, screen: "mail" }, run },
      { event: "app.window.hidden", at: NOW, props: {}, run: ID },
      { event: "app.screen.viewed", at: NOW, props: { screen: "calendar" } },
    ],
  };
  const res = await worker.fetch(post(body), env());
  assert.equal(res.status, 204);
  const batch = calls[0].body.batch;
  assert.equal(batch[0].properties.$session_id, run);
  assert.equal(batch[0].properties.ran_s, 300);
  assert.ok(!("$session_id" in batch[1].properties), "a v4 ID is no session");
  assert.ok(!("$session_id" in batch[2].properties));
  assert.equal(batch[2].properties.screen, "calendar");
});

test("an unknown event, an unknown property and a wrong value are dropped", () => {
  const out = check({
    id: ID,
    common: { version: "0.3.1", os: "windows", email: "a@example.com" },
    events: [
      { event: "secret", at: NOW, props: {} },
      { event: "$identify", at: NOW, props: {} },
      { event: "app.mail.reply.started", at: NOW, props: { count: 2, via: "key", subject: "Hello", page: "nope" } },
      { event: "app.crashed", at: NOW, props: { ran_s: 30, screen: "mail", panic_at: "/home/me/.cargo/registry/x.rs:4" } },
      { event: "app.crashed", at: NOW, props: { panic_at: "crates/app/src/service.rs:120" } },
      { event: "app.ui.qml.failed", at: NOW, props: { file: "../../etc/passwd.qml", line: 3 } },
    ],
  }, NOW)!;
  assert.deepEqual(out.common, { version: "0.3.1" });
  assert.deepEqual(out.events.map((e) => e.event), ["app.mail.reply.started", "app.crashed", "app.crashed", "app.ui.qml.failed"]);
  assert.deepEqual(out.events[0].props, {});
  assert.deepEqual(out.events[1].props, { ran_s: 30, screen: "mail" });
  assert.deepEqual(out.events[2].props, { panic_at: "crates/app/src/service.rs:120" });
  assert.deepEqual(out.events[3].props, { line: 3 });
});

test("the events of 0.1.38 arrive under their current names", () => {
  const out = check({ id: ID, events: [
    { event: "app_started", at: NOW, props: { first_run: false, gpu: "amd" } },
    { event: "feature_used", at: NOW, props: { feature: "settings_page", via: "click", page: "general", count: 2 } },
    { event: "feature_used", at: NOW, props: { feature: "event_create", via: "click", count: 1 } },
    { event: "feature_used", at: NOW, props: { feature: "snooze", via: "click", count: 1 } },
    { event: "onboarding_step", at: NOW, props: { step: "signed_in", provider: "gmail" } },
    { event: "update", at: NOW, props: { step: "installed", to_version: "0.1.39" } },
    { event: "analytics_disabled", at: NOW, props: { where: "settings", days: 3 } },
  ] }, NOW)!;
  assert.deepEqual(out.events.map((e) => [e.event, e.props]), [
    ["app.started", { first_run: false, gpu: "amd" }],
    ["app.settings.page.opened", { via: "button", page: "general", count: 2 }],
    ["app.calendar.event.created", { via: "button", count: 1 }],
    ["app.onboarding.signed_in", { provider: "gmail" }],
    ["app.update.installed", { to_version: "0.1.39" }],
    ["app.settings.usage_data.disabled", { where: "settings", days: 3 }],
  ]);
});

test("settings go out as choices, switches and counts only", () => {
  const out = check({ id: ID, events: [
    { event: "app.settings.snapshot", at: NOW, props: { density: "comfortable", undo_send: 10, ai: false, my_domains: "example.com", theme: "custom:7" } },
    { event: "app.settings.changed", at: NOW, props: { setting: "density", density: "compact" } },
    { event: "app.settings.changed", at: NOW, props: { setting: "internal_domains", density: "nope" } },
  ] }, NOW)!;
  assert.deepEqual(out.events.map((e) => e.props), [
    { density: "comfortable", undo_send: 10, ai: false },
    { setting: "density", density: "compact" },
    {},
  ]);
});

test("every event name starts with app.", () => {
  for (const name of Object.keys(schema.events)) assert.match(name, /^app(\.[a-z_]+)+$/);
  for (const target of Object.values(schema.legacy).flatMap((l) => (typeof l === "string" ? [l] : Object.values(l.to)))) {
    assert.ok(Object.hasOwn(schema.events, target), `legacy points at ${target}, which schema.json does not list`);
  }
});

test("events too old or from the future are dropped", () => {
  const out = check({ id: ID, events: [
    { event: "app.mail.render.failed", at: NOW - 9 * 86400e3, props: { count: 1 } },
    { event: "app.mail.render.failed", at: NOW + 2 * 3600e3, props: { count: 1 } },
    { event: "app.mail.render.failed", at: "yesterday", props: { count: 1 } },
    { event: "app.mail.render.failed", at: NOW - 7 * 86400e3, props: { count: 1 } },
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

test("a crash, a hang and a QML error also reach PostHog's error tracking", async () => {
  const calls = capture();
  const res = await worker.fetch(post({ id: ID, common: good.common, events: [
    { event: "app.crashed", at: NOW, props: { ran_s: 30, screen: "mail", panic_at: "crates/app/src/service.rs:120" } },
    { event: "app.hung", at: NOW, props: { seconds: 6, screen: "calendar" } },
    { event: "app.ui.qml.failed", at: NOW, props: { file: "Main.qml", line: 40, count: 2 } },
    { event: "app.mail.reply.started", at: NOW, props: { via: "shortcut" } },
  ] }), env());
  assert.equal(res.status, 204);
  const batch = calls[0].body.batch;
  assert.deepEqual(batch.map((e: any) => e.event), [
    "app.crashed", "$exception", "app.hung", "$exception", "app.ui.qml.failed", "$exception", "app.mail.reply.started",
  ]);
  const crash = batch[1].properties;
  assert.equal(crash.$exception_list[0].type, "Panic");
  assert.equal(crash.$exception_list[0].mechanism.handled, false);
  assert.deepEqual(crash.$exception_list[0].stacktrace.frames[0].filename, "crates/app/src/service.rs");
  assert.equal(crash.$exception_list[0].stacktrace.frames[0].lineno, 120);
  assert.equal(crash.$exception_fingerprint, "crash:crates/app/src/service.rs:120");
  assert.equal(crash.distinct_id, undefined);
  assert.equal(batch[1].distinct_id, ID);
  assert.equal(batch[3].properties.$exception_list[0].type, "Hang");
  // A crash with no panic (a kill, a signal): its kind and the screen, no frame.
  const killed = exception("app.crashed", { ran_s: 60, screen: "calendar" })!;
  assert.equal((killed.$exception_list as any)[0].type, "Crash");
  assert.equal((killed.$exception_list as any)[0].stacktrace, undefined);
  assert.equal(killed.$exception_fingerprint, "crash:calendar");
  assert.equal(batch[5].properties.$exception_fingerprint, "qml:Main.qml:40");
  assert.equal(batch[5].properties.$exception_level, "error");
});

test("every kind in schema.json is known", () => {
  const rules = [
    ...Object.values(schema.common),
    ...Object.values(schema.settings),
    ...Object.values(schema.events).flatMap((e) => Object.entries(e).filter(([k]) => k !== "$settings").map(([, v]) => v)),
  ];
  for (const rule of rules) assert.doesNotThrow(() => allowed(rule as string | string[], null));
});

// A stack as crates/analytics/src/stack.rs sends it: the crash in the app binary, one frame in a
// library with its exported name, and the events before it.
const STACK = {
  kind: "signal",
  thread: "gui",
  signal: "SIGSEGV",
  frames: [
    { addr: "0x5581aa10", image: 0 },
    { addr: "0x7f10c2201234", image: 1, function: "QQuickItem::polish()" },
    { addr: "0x5581ab00", image: 0 },
  ],
  images: [
    { type: "elf", debug_id: "85095c9b-6092-9903-1a35-c0c2b8a8a7f9", code_id: "9b44085924603099ca8f2200b6c352c7af03505e", addr: "0x5581a000", size: 88432920, vmaddr: "0x0", file: "hyperbox" },
    { type: "elf", debug_id: "11111111-2222-3333-4444-555555555555", addr: "0x7f10c2000000", size: 4000000, vmaddr: "0x0", file: "libQt6Quick.so.6" },
  ],
  recent: [{ event: "app.mail.thread.opened", ago_s: 4 }],
};

test("a crash with a stack goes to error tracking as raw frames and debug images", async () => {
  const calls = capture();
  const res = await worker.fetch(post({ id: ID, common: good.common, events: [
    { event: "app.crashed", at: NOW, props: { ran_s: 30, screen: "mail", stack: { ...STACK, extra: "dropped" } } },
  ] }), env());
  assert.equal(res.status, 204);
  const [crash, issue] = calls[0].body.batch;
  assert.equal(crash.properties.stack, undefined, "the stack goes only with $exception");
  const p = issue.properties;
  const item = p.$exception_list[0];
  assert.equal(item.type, "SIGSEGV");
  assert.equal(item.mechanism.handled, false);
  assert.equal(item.stacktrace.type, "raw");
  // Outermost first, as PostHog reads them; the crash is the last frame.
  assert.deepEqual(item.stacktrace.frames.map((f: any) => f.instruction_addr), ["0x5581ab00", "0x7f10c2201234", "0x5581aa10"]);
  assert.equal(item.stacktrace.frames[2].in_app, true);
  assert.equal(item.stacktrace.frames[1].in_app, false);
  assert.equal(item.stacktrace.frames[1].function, "QQuickItem::polish()");
  assert.equal(item.stacktrace.frames[1].client_resolved, true);
  assert.equal(item.stacktrace.frames[2].image_addr, "0x5581a000");
  assert.equal(p.$debug_images[0].debug_id, STACK.images[0].debug_id);
  assert.equal(p.$debug_images[0].code_file, "hyperbox");
  assert.equal(p.$debug_images[0].arch, "x86_64");
  assert.equal(p.$exception_fingerprint, undefined, "PostHog groups by the frames");
  assert.equal(p.$exception_level, "fatal");
  assert.deepEqual(p.recent_events, STACK.recent);
  assert.equal(JSON.stringify(calls[0].body).includes("dropped"), false);
});

test("a hang, a worker panic and a logged error reach error tracking", () => {
  const hang = exception("app.hung", { seconds: 9, screen: "mail", stack: { ...STACK, kind: "hang", signal: undefined } })!;
  assert.equal((hang.$exception_list as any)[0].type, "Hang");
  assert.equal((hang.$exception_list as any)[0].mechanism.handled, true);
  const panic = exception("app.panicked", { stack: { ...STACK, kind: "panic", thread: "other", signal: undefined, message: "called `Option::unwrap()` on a `None` value" } })!;
  assert.equal((panic.$exception_list as any)[0].value, "called `Option::unwrap()` on a `None` value");
  assert.equal(panic.thread, "other");
  const logged = exception("app.error.logged", { place: "crates/sync/src/engine.rs:40", count: 3 })!;
  assert.equal(logged.$exception_fingerprint, "log:crates/sync/src/engine.rs:40");
  assert.equal((logged.$exception_list as any)[0].stacktrace.frames[0].lineno, 40);
});

test("a stack with a path, a long text or a bad address is dropped whole", () => {
  const bad = [
    { ...STACK, images: [{ ...STACK.images[0], file: "/home/someone/hyperbox" }] },
    { ...STACK, message: "x".repeat(201) },
    { ...STACK, message: "line\nbreak" },
    { ...STACK, frames: [{ addr: "1234" }] },
    { ...STACK, frames: [{ addr: "0x1", image: 5 }] },
    { ...STACK, frames: [] },
    { ...STACK, frames: Array(65).fill({ addr: "0x1" }) },
    { ...STACK, recent: [{ event: "someone@example.com", ago_s: 1 }] },
    { ...STACK, signal: "SIGKILL" },
    { ...STACK, kind: "other" },
  ];
  for (const stack of bad) {
    const out = check({ id: ID, common: good.common, events: [{ event: "app.panicked", at: NOW, props: { stack } }] }, NOW)!;
    assert.equal(out.events[0].props.stack, undefined, JSON.stringify(stack).slice(0, 80));
  }
});
