// The Sent copy. Email Sending gives each message a new Message-ID, and the answers to it name that
// one, so the stored copy gets it too. Nothing else in the copy changes.

import { newBlob, objectKey, put } from "./blobs.ts";
import type { Env } from "./env.ts";
import { describe } from "./message.ts";
import { rewritten, split } from "./mime/fields.ts";
import type { Copy, Store } from "./store.ts";

/** Writes the copy anew: an object never changes, so the new bytes are an upload until the Email has them. */
export async function rewriteCopy(store: Store, env: Env, copy: Copy): Promise<void> {
  const object = await env.MAIL.get(objectKey(copy.blob));
  if (!object) throw new Error("a Sent copy has no object in R2");
  const { head, body } = split(new Uint8Array(await object.arrayBuffer()));
  const parts = [rewritten(head, "Message-ID", copy.sentId), body];
  const { headers } = describe(parts[0]);
  const size = parts[0].length + body.length;
  const blob = newBlob();
  store.beginUpload(blob, size);
  const bytes = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const part of parts) if (part.length > 0) controller.enqueue(part);
      controller.close();
    },
  });
  await put(env, blob, bytes, size);
  store.replaceCopy(copy, blob, size, headers);
}
