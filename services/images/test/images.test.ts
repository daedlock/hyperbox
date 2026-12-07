import { test } from "node:test";
import assert from "node:assert/strict";
import worker, { type Env, MAX_BYTES } from "../src/index.ts";
import { MAX_SIDE, sniff } from "../src/image.ts";

// A bucket in memory with the R2 calls the worker makes.
function bucket() {
  const store = new Map<string, { bytes: Uint8Array; type: string; meta: Record<string, string> }>();
  let puts = 0;
  return {
    store,
    puts: () => puts,
    async head(name: string) {
      const o = store.get(name);
      return o ? { size: o.bytes.length, httpMetadata: { contentType: o.type } } : null;
    },
    async get(name: string) {
      const o = store.get(name);
      return o ? { size: o.bytes.length, httpMetadata: { contentType: o.type }, body: new Blob([o.bytes]).stream() } : null;
    },
    async put(name: string, bytes: Uint8Array, opts: { httpMetadata: { contentType: string }; customMetadata: Record<string, string> }) {
      puts++;
      store.set(name, { bytes, type: opts.httpMetadata.contentType, meta: opts.customMetadata });
    },
  };
}

function limiter(max: number) {
  const seen = new Map<string, number>();
  return { async limit({ key }: { key: string }) { const n = (seen.get(key) ?? 0) + 1; seen.set(key, n); return { success: n <= max }; } };
}

function env(extra: Partial<Env> = {}) {
  const b = bucket();
  return { b, env: { IMAGES: b as unknown as R2Bucket, PUBLIC_URL: "https://r2.example.com", ...extra } as Env };
}

const KEY = "hbi_" + "A".repeat(43);

function png(w: number, h: number, extra = 0): Uint8Array {
  const b = new Uint8Array(33 + extra);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  new DataView(b.buffer).setUint32(16, w);
  new DataView(b.buffer).setUint32(20, h);
  return b;
}
const gif = (w: number, h: number) => new Uint8Array([0x47, 0x49, 0x46, 0x38, 0x39, 0x61, w & 255, w >> 8, h & 255, h >> 8, 0, 0, 0]);
// SOI, an APP0 segment of 16 bytes, then SOF0 (8-bit, height 30, width 40).
const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 16, ...new Array(14).fill(0), 0xff, 0xc0, 0, 17, 8, 0, 30, 0, 40, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

function post(body: Uint8Array, key = KEY, headers: Record<string, string> = {}) {
  return new Request("https://r2.example.com/i", { method: "POST", body, headers: { authorization: `Bearer ${key}`, "content-type": "image/png", ...headers } });
}

test("the format comes from the bytes: PNG, GIF and JPEG with their sizes", () => {
  assert.deepEqual(sniff(png(256, 128)), { ext: "png", type: "image/png", width: 256, height: 128 });
  assert.deepEqual(sniff(gif(16, 16)), { ext: "gif", type: "image/gif", width: 16, height: 16 });
  assert.deepEqual(sniff(jpeg), { ext: "jpg", type: "image/jpeg", width: 40, height: 30 });
});

test("other files, broken headers and huge images are refused", () => {
  assert.equal(sniff(new TextEncoder().encode("<svg xmlns='http://www.w3.org/2000/svg'/>")), null);
  assert.equal(sniff(new TextEncoder().encode("<html><script>alert(1)</script>")), null);
  assert.equal(sniff(png(0, 10)), null);
  assert.equal(sniff(png(MAX_SIDE + 1, 10)), null);
  assert.equal(sniff(png(10, 10).subarray(0, 20)), null);
  assert.equal(sniff(new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 1])), null, "a JPEG segment shorter than its own length field");
  assert.equal(sniff(new Uint8Array([0xff, 0xd8, 0xff])), null);
  // Random bytes never throw.
  for (let i = 0; i < 2000; i++) {
    const b = new Uint8Array(1 + (i % 64)).map(() => Math.floor(Math.random() * 256));
    if (i % 3 === 0) b.set([0xff, 0xd8, 0xff].slice(0, b.length));
    sniff(b);
  }
});

test("an upload is stored under the hash of its bytes, and the same bytes are stored once", async () => {
  const { b, env: e } = env();
  const r = await worker.fetch(post(png(64, 64)), e);
  assert.equal(r.status, 201);
  const body = await r.json() as { url: string; width: number; height: number };
  assert.match(body.url, /^https:\/\/r2\.example\.com\/i\/[0-9a-f]{64}\.png$/);
  assert.equal(body.width, 64);
  const again = await (await worker.fetch(post(png(64, 64)), e)).json() as { url: string };
  assert.equal(again.url, body.url);
  assert.equal(b.puts(), 1);
  const stored = [...b.store.values()][0];
  assert.equal(stored.type, "image/png");
  assert.equal(stored.meta.by.length, 32);
  assert.ok(!stored.meta.by.includes("AAAA"), "the key itself is never stored");
});

test("the type a client declares does not count: an SVG sent as image/png is refused", async () => {
  const { env: e } = env();
  const svg = new TextEncoder().encode("<svg xmlns='http://www.w3.org/2000/svg'><script>1</script></svg>");
  const r = await worker.fetch(post(svg), e);
  assert.equal(r.status, 415);
  assert.deepEqual(await r.json(), { error: "bad_image" });
});

test("uploads need a key of the right shape", async () => {
  const { env: e } = env();
  for (const k of ["", "hbi_short", "abc_" + "A".repeat(43), "hbi_" + "A".repeat(42) + "!"]) {
    assert.equal((await worker.fetch(post(png(8, 8), k), e)).status, 401, k);
  }
});

test("too large is refused, by the declared length and by the real one", async () => {
  const { env: e } = env();
  assert.equal((await worker.fetch(post(png(8, 8), KEY, { "content-length": String(MAX_BYTES + 1) }), e)).status, 413);
  assert.equal((await worker.fetch(post(png(8, 8, MAX_BYTES)), e)).status, 413);
  assert.equal((await worker.fetch(post(new Uint8Array(0)), e)).status, 400);
});

test("each install key and each client address is rate limited", async () => {
  const { env: e } = env({ KEY_LIMIT: limiter(2) as unknown as RateLimit, IP_LIMIT: limiter(100) as unknown as RateLimit });
  assert.equal((await worker.fetch(post(png(8, 8)), e)).status, 201);
  assert.equal((await worker.fetch(post(png(9, 9)), e)).status, 201);
  const r = await worker.fetch(post(png(10, 10)), e);
  assert.equal(r.status, 429);
  assert.deepEqual(await r.json(), { error: "rate_limited" });
  const other = "hbi_" + "B".repeat(43);
  assert.equal((await worker.fetch(post(png(10, 10), other), e)).status, 201, "another install is not limited");
});

test("an image is served with its type, immutable, sandboxed, and 304 for a known ETag", async () => {
  const { env: e } = env();
  const { url } = await (await worker.fetch(post(gif(4, 4)), e)).json() as { url: string };
  const r = await worker.fetch(new Request(url), e);
  assert.equal(r.status, 200);
  assert.equal(r.headers.get("content-type"), "image/gif");
  assert.match(r.headers.get("cache-control") ?? "", /immutable/);
  assert.equal(r.headers.get("x-content-type-options"), "nosniff");
  assert.match(r.headers.get("content-security-policy") ?? "", /sandbox/);
  assert.deepEqual(new Uint8Array(await r.arrayBuffer()), gif(4, 4));
  const etag = r.headers.get("etag") ?? "";
  assert.equal((await worker.fetch(new Request(url, { headers: { "if-none-match": etag } }), e)).status, 304);
  const head = await worker.fetch(new Request(url, { method: "HEAD" }), e);
  assert.equal(head.status, 200);
  assert.equal(head.headers.get("content-length"), "13");
});

test("only image paths exist", async () => {
  const { env: e } = env();
  for (const p of ["/", "/i", "/i/abc.png", `/i/${"0".repeat(64)}.svg`, `/i/${"0".repeat(64)}.png/../x`, "/../wrangler.jsonc"]) {
    assert.equal((await worker.fetch(new Request("https://r2.example.com" + p), e)).status, 404, p);
  }
  assert.equal((await worker.fetch(new Request(`https://r2.example.com/i/${"0".repeat(64)}.png`), e)).status, 404, "a name that was never uploaded");
  assert.equal((await worker.fetch(new Request("https://r2.example.com/i", { method: "PUT", body: "x" }), e)).status, 404);
});
