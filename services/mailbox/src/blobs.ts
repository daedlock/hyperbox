// Raw messages as JMAP blobs (RFC 8620 §6): the upload, the download, and their objects in R2.
// The bytes stream between the client and R2; the Durable Object only keeps which blobs there are.
//
// Every object in R2 has a row in the Durable Object from before its first byte (store.ts): an
// Email, a delivery on its way, an upload, or garbage to delete. So nothing is lost or forgotten
// when a step fails between the two.

import type { Env } from "./env.ts";
import { mailbox } from "./env.ts";
import { json, mediaType, notFound, problem } from "./http.ts";
import { ACCOUNT, MAX_UPLOAD } from "./jmap/session.ts";

export function newBlob(): string {
  return crypto.randomUUID();
}

export function objectKey(blob: string): string {
  return `mail/${blob}`;
}

/** The key of a raw message, by its form: a file that the person put beside them has another one. */
export function isObjectKey(key: string): boolean {
  return /^mail\/[0-9a-f-]{36}$/.test(key);
}

/** Writes `size` bytes to R2, which refuses a stream whose length it does not know. */
export async function put(env: Env, blob: string, bytes: ReadableStream<Uint8Array>, size: number): Promise<void> {
  const sized = new FixedLengthStream(size);
  await Promise.all([bytes.pipeTo(sized.writable), env.MAIL.put(objectKey(blob), sized.readable)]);
}

export async function upload(req: Request, env: Env): Promise<Response> {
  const declared = req.headers.get("content-length");
  if (declared === null || !/^\d+$/.test(declared)) return problem(411, "notRequest", "An upload needs a Content-Length.");
  const size = Number(declared);
  if (size > MAX_UPLOAD) return problem(413, "limit", "The upload is too large.", { limit: "maxSizeUpload" });
  if (size === 0 || !req.body) return problem(400, "notRequest", "The upload is empty.");
  const blob = newBlob();
  const box = mailbox(env);
  await box.beginUpload(blob, size);
  await put(env, blob, req.body, size);
  await box.endUpload(blob);
  return json(201, { accountId: ACCOUNT, blobId: blob, type: safeType(req.headers.get("content-type")), size });
}

/** `name` and `type` come from the link: they never decide what a browser does with the bytes. */
export async function download(env: Env, blob: string, name: string, type: string | null): Promise<Response> {
  if (!(await mailbox(env).hasBlob(blob))) return notFound();
  const object = await env.MAIL.get(objectKey(blob));
  if (!object) {
    console.error("mailbox: a blob has no object in R2");
    return notFound();
  }
  return new Response(object.body, {
    headers: {
      "content-type": safeType(type),
      "content-length": String(object.size),
      "content-disposition": `attachment; filename*=UTF-8''${encodeURIComponent(name.toWellFormed()).replace(/['()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`)}`,
      "x-content-type-options": "nosniff",
      "content-security-policy": "default-src 'none'; sandbox",
      // A blob never changes; only the person's own client may keep it.
      "cache-control": "private, max-age=31536000, immutable",
    },
  });
}

/** Mail can hold HTML and scripts: it is a message or plain bytes, never a type that a browser opens. */
function safeType(type: string | null): string {
  return mediaType(type) === "message/rfc822" ? "message/rfc822" : "application/octet-stream";
}
