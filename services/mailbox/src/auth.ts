// The sign-in: HTTP Basic with the mailbox address and its password, on every path.
//
// The right password always opens the mailbox. A limit that also refused it would let an attacker
// behind the owner's own network (a shared address) lock the owner out: no isolate knows for sure
// that the owner was there before. So the limit on wrong ones, for each client address and in this
// isolate's memory, only tells a client to stop: it does not make a weak password safe, and a
// short one opens nothing.
//
// A browser keeps the password after the sign-in and sends it with each request, also with one that
// a page of another site makes. Such a request is refused before anything else.

import type { Env } from "./env.ts";
import { json } from "./http.ts";

/** Nobody finds a random password of this length by guesses, however many they make. */
const MIN_PASSWORD = 16;
const MAX_FAILURES = 10;
const WINDOW = 10 * 60_000;
/** The client addresses remembered; past it the oldest goes. */
const MAX_CLIENTS = 10_000;

interface Client {
  failures: number;
  /** When the count starts again. */
  until: number;
}

const clients = new Map<string, Client>();

/** Null when the request may go on, else the answer that refuses it. */
export async function refuse(req: Request, env: Env): Promise<Response | null> {
  if (isForeign(req)) return json(403, { detail: "Another web site cannot use this mailbox." });
  if (!env.MAILBOX_ADDRESS || (env.MAILBOX_PASSWORD ?? "").length < MIN_PASSWORD) {
    console.error(`mailbox: MAILBOX_ADDRESS is not set, or MAILBOX_PASSWORD has less than ${MIN_PASSWORD} characters`);
    return json(503, { detail: "This mailbox is not set up yet." });
  }
  const given = credentials(req.headers.get("authorization"));
  // Both are always compared: the time does not say which one was wrong.
  const user = await same(given?.user.toLowerCase() ?? "", env.MAILBOX_ADDRESS.toLowerCase());
  const password = await same(given?.password ?? "", env.MAILBOX_PASSWORD);
  if (given && user && password) return null;

  const signIn = json(401, { detail: "Sign in with the mailbox address and its password." }, { "www-authenticate": 'Basic realm="Hyperbox mailbox", charset="UTF-8"' });
  // A client that asks how to sign in, not a guess.
  if (!given) return signIn;
  const now = Date.now();
  const key = clientKey(req.headers.get("cf-connecting-ip") ?? "");
  let client = clients.get(key);
  if (!client || client.until <= now) client = { failures: 0, until: now + WINDOW };
  if (client.failures >= MAX_FAILURES) {
    return json(429, { detail: "Too many wrong passwords from this address." }, { "retry-after": String(Math.ceil((client.until - now) / 1000)) });
  }
  remember(key, { ...client, failures: client.failures + 1 });
  return signIn;
}

/** A browser says where a request comes from; no other client sends these. */
function isForeign(req: Request): boolean {
  const site = req.headers.get("sec-fetch-site");
  if (site !== null && site !== "same-origin" && site !== "none") return true;
  const origin = req.headers.get("origin");
  return origin !== null && origin !== new URL(req.url).origin;
}

function remember(key: string, client: Client): void {
  clients.delete(key);
  clients.set(key, client);
  if (clients.size > MAX_CLIENTS) clients.delete(clients.keys().next().value as string);
}

/** One client: an IPv4 address, or the /64 of an IPv6 address, which one client has whole. */
function clientKey(ip: string): string {
  if (!ip.includes(":")) return ip;
  const [head, tail] = ip.split("::");
  const groups = head.split(":").filter(Boolean);
  if (tail !== undefined) {
    const rest = tail.split(":").filter(Boolean);
    while (groups.length + rest.length < 8) groups.push("0");
    groups.push(...rest);
  }
  return groups.slice(0, 4).map((g) => g.replace(/^0+(?=.)/, "")).join(":");
}

function credentials(header: string | null): { user: string; password: string } | null {
  const m = /^Basic +([A-Za-z0-9+/=_-]+) *$/i.exec(header ?? "");
  if (!m) return null;
  let text: string;
  try {
    text = new TextDecoder().decode(Uint8Array.from(atob(m[1]), (c) => c.charCodeAt(0)));
  } catch {
    return null;
  }
  const colon = text.indexOf(":");
  return colon < 0 ? null : { user: text.slice(0, colon), password: text.slice(colon + 1) };
}

/** Constant time: the digests have one length, and every byte of them is compared. */
async function same(a: string, b: string): Promise<boolean> {
  const encoder = new TextEncoder();
  const [x, y] = await Promise.all([a, b].map(async (s) => new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(s)))));
  let diff = 0;
  for (let i = 0; i < x.length; i++) diff |= x[i] ^ y[i];
  return diff === 0;
}
