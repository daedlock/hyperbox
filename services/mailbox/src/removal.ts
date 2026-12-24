// The removal of the mailbox for good. Only Hyperbox's own upload for a removal has the binding
// MAILBOX_REMOVAL, with a password that is new too. The Worker then takes no mail and answers no
// JMAP: it only deletes the calendar and the messages of its own bucket. Hyperbox does not do that
// over Cloudflare's API, where a large mailbox would meet the limit on calls.
//
// Hyperbox calls until nothing is left. Each call works for a short time, and one that is cut off is
// made again: a deleted object is not in the next list.

import { isObjectKey, objectKey } from "./blobs.ts";
import type { Env } from "./env.ts";
import { mailbox } from "./env.ts";

/** No round begins after this: a client does not wait long for an answer. */
const WORK = 15_000;
/** The most keys that R2 lists, and deletes, in one call. */
const KEYS = 1000;
/** Deletions at the same time: a Worker has at most six open connections. */
const DELETIONS = 5;

/** What this call deleted, and how many are left. 0 is only for a bucket without any message. */
export async function removeMail(env: Env): Promise<{ deleted: number; left: number }> {
  const stop = Date.now() + WORK;
  await dropCalendar(env);
  let deleted = 0;
  let more = true;
  // Each round goes on where the last one ended: a file of the person stays in the list.
  let cursor: string | undefined;
  while (more && Date.now() < stop) {
    const pages: string[][] = [];
    do {
      const page = await env.MAIL.list({ prefix: objectKey(""), limit: KEYS, cursor });
      const keys = page.objects.map((object) => object.key).filter(isObjectKey);
      if (keys.length > 0) pages.push(keys);
      cursor = page.truncated ? page.cursor : undefined;
    } while (cursor !== undefined && pages.length < DELETIONS && Date.now() < stop);
    more = cursor !== undefined;
    await Promise.all(pages.map((keys) => env.MAIL.delete(keys)));
    deleted += pages.flat().length;
  }
  return { deleted, left: more ? Math.max(await left(env, deleted), 1) : 0 };
}

/** What this leaves goes with the Worker, whose removal deletes the Durable Object. */
async function dropCalendar(env: Env): Promise<void> {
  try {
    await mailbox(env).dropCalendar();
  } catch (e) {
    console.error("mailbox: the calendar was not deleted:", e instanceof Error ? e.message : String(e));
  }
}

/** Only a number to show. A mailbox whose store does not work any more is removed too. */
async function left(env: Env, deleted: number): Promise<number> {
  try {
    return await mailbox(env).removed(deleted);
  } catch (e) {
    console.error("mailbox: the messages that are left were not counted:", e instanceof Error ? e.message : String(e));
    return 1;
  }
}
