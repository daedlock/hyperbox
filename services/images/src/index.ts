// The image host behind r2.hyperbox.email: Hyperbox uploads the logos and link icons of
// signatures, so every mail program can show them. Images are public and never change: the name is
// the SHA-256 of the bytes. README.md has the API.

import { sniff } from "./image.ts";

export interface Env {
  IMAGES: R2Bucket;
  /** Uploads for each install key: 20 a minute. */
  KEY_LIMIT?: RateLimit;
  /** Uploads for each client address: 40 a minute. */
  IP_LIMIT?: RateLimit;
  PUBLIC_URL: string;
}

/** The largest upload: a logo or an icon for mail is far smaller. */
export const MAX_BYTES = 1024 * 1024;

// A key that the app makes on first use and keeps in the keyring: "hbi_" and 32 random bytes,
// base64url. It is not a secret from the person; it lets the host limit and find one install.
const KEY = /^hbi_[A-Za-z0-9_-]{43}$/;
const PATH = /^\/i\/([0-9a-f]{64})\.(png|jpg|gif)$/;

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    try {
      if (url.pathname === "/i" && req.method === "POST") return await upload(req, env);
      const m = PATH.exec(url.pathname);
      if (m && (req.method === "GET" || req.method === "HEAD")) return await serve(req, env, `i/${m[1]}.${m[2]}`);
      return error(404, "not_found");
    } catch (e) {
      console.error("images:", e instanceof Error ? e.message : String(e));
      return error(500, "failed");
    }
  },
};

async function upload(req: Request, env: Env): Promise<Response> {
  const key = (req.headers.get("authorization") ?? "").replace(/^Bearer /, "");
  if (!KEY.test(key)) return error(401, "bad_key");
  const keyHash = await sha256Hex(new TextEncoder().encode(key));
  if (env.KEY_LIMIT && !(await env.KEY_LIMIT.limit({ key: keyHash })).success) return error(429, "rate_limited");
  const ip = req.headers.get("cf-connecting-ip") ?? "unknown";
  if (env.IP_LIMIT && !(await env.IP_LIMIT.limit({ key: ip })).success) return error(429, "rate_limited");

  const declared = Number(req.headers.get("content-length") ?? "0");
  if (declared > MAX_BYTES) return error(413, "too_large");
  const bytes = new Uint8Array(await req.arrayBuffer());
  if (bytes.length === 0) return error(400, "empty");
  if (bytes.length > MAX_BYTES) return error(413, "too_large");
  const format = sniff(bytes);
  if (!format) return error(415, "bad_image");

  const name = `i/${await sha256Hex(bytes)}.${format.ext}`;
  // The same bytes give the same name: a second upload writes nothing.
  if (!(await env.IMAGES.head(name))) {
    await env.IMAGES.put(name, bytes, {
      httpMetadata: { contentType: format.type, cacheControl: "public, max-age=31536000, immutable" },
      // Which install uploaded it (a hash of its key), for a report of abuse.
      customMetadata: { by: keyHash.slice(0, 32) },
    });
  }
  return json(201, { url: `${env.PUBLIC_URL}/${name}`, width: format.width, height: format.height, bytes: bytes.length });
}

async function serve(req: Request, env: Env, name: string): Promise<Response> {
  const etag = `"${name.slice(2, 66)}"`;
  const headers = new Headers({
    "cache-control": "public, max-age=31536000, immutable",
    etag,
    "x-content-type-options": "nosniff",
    // An image opened on its own runs nothing and loads nothing.
    "content-security-policy": "default-src 'none'; sandbox",
    "cross-origin-resource-policy": "cross-origin",
  });
  if (req.headers.get("if-none-match") === etag) return new Response(null, { status: 304, headers });
  const obj = req.method === "HEAD" ? await env.IMAGES.head(name) : await env.IMAGES.get(name);
  if (!obj) return error(404, "not_found");
  headers.set("content-type", obj.httpMetadata?.contentType ?? "application/octet-stream");
  headers.set("content-length", String(obj.size));
  return new Response(req.method === "HEAD" ? null : (obj as R2ObjectBody).body, { status: 200, headers });
}

async function sha256Hex(b: Uint8Array): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", b));
  return Array.from(d, (x) => x.toString(16).padStart(2, "0")).join("");
}

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json", "cache-control": "no-store" } });
}

function error(status: number, code: string): Response {
  return json(status, { error: code });
}
