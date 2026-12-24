// One mailbox on the person's own domain, in the person's own Cloudflare account: it receives mail
// from Email Routing and serves it over JMAP, and has a calendar over CalDAV. README.md has the
// paths and the storage.

import { refuse } from "./auth.ts";
import { download, upload } from "./blobs.ts";
import type { Env } from "./env.ts";
import { mailbox } from "./env.ts";
import { json, notFound } from "./http.ts";
import { ACCOUNT, session } from "./jmap/session.ts";
import { receive } from "./receive.ts";
import { removeMail } from "./removal.ts";
import { VERSION } from "./version.ts";

export { Mailbox } from "./mailbox.ts";

const DOWNLOAD = /^\/jmap\/download\/([^/]+)\/([A-Za-z0-9_-]{1,255})\/([^/]*)$/;

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    try {
      return (await refuse(req, env)) ?? (await (env.MAILBOX_REMOVAL ? removal(req, env) : route(req, env)));
    } catch (e) {
      // No address, id or subject is in these errors: they come from the runtime.
      console.error("mailbox:", e instanceof Error ? e.message : String(e));
      return json(500, { detail: "The mailbox could not answer." });
    }
  },

  async email(message: ForwardableEmailMessage, env: Env): Promise<void> {
    // The sender tries again, and then tells the person who wrote: the mail is not lost in silence.
    if (env.MAILBOX_REMOVAL) throw new Error("this mailbox is being removed");
    await receive(message, env);
  },
};

/** While the mailbox is removed, this is its only path. */
async function removal(req: Request, env: Env): Promise<Response> {
  const wanted = req.method === "POST" && new URL(req.url).pathname === "/removal";
  return wanted ? json(200, await removeMail(env)) : notFound();
}

async function route(req: Request, env: Env): Promise<Response> {
  const url = new URL(req.url);
  // Each method: a calendar app starts with a PROPFIND here (RFC 6764 §5).
  if (url.pathname === "/.well-known/caldav") return new Response(null, { status: 301, headers: { location: "/dav/" } });
  if (/^\/dav(\/|$)/.test(url.pathname)) return mailbox(env).fetch(req);
  switch (`${req.method} ${url.pathname}`) {
    case "GET /version":
      return json(200, { version: VERSION, store: await storeVersion(env) });
    case "GET /size":
      return json(200, await mailbox(env).size());
    case "GET /.well-known/jmap":
      return json(200, session(url.origin, env.MAILBOX_ADDRESS));
    case "POST /jmap/":
    case "GET /jmap/eventsource/":
      return mailbox(env).fetch(req);
    case `POST /jmap/upload/${ACCOUNT}/`:
      return upload(req, env);
  }
  const file = req.method === "GET" ? DOWNLOAD.exec(url.pathname) : null;
  if (file && file[1] === ACCOUNT) return download(env, file[2], decoded(file[3]), url.searchParams.get("type"));
  return notFound();
}

/**
 * The version of the Durable Object, or 0 when it does not open its store. After an update Cloudflare
 * can let it run the older code for some minutes, and version 1 does not have this call.
 */
async function storeVersion(env: Env): Promise<number> {
  try {
    return await mailbox(env).version();
  } catch (e) {
    console.error("mailbox: the store did not say its version:", e instanceof Error ? e.message : String(e));
    return 0;
  }
}

function decoded(name: string): string {
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
}
