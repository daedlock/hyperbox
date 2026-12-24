// The mailbox on a local HTTP server, for a client that is not in this folder: the Rust tests of
// `crates/jmap` (tests/cloudflare.rs) and `crates/conformance` (tests/cloudflare_*.rs). It is the real
// fetch handler over the fakes, with nothing on disk and no Cloudflare account.
//
//   eval "$(node services/mailbox/test/serve.ts up)"   # starts it, and sets the environment of the tests
//   kill "$HYPERBOX_MAILBOX_PID"
//
// Without `up` it stays in the foreground. It listens on 127.0.0.1 only, and stops by itself after
// half an hour.
//
// `POST /test/deliver` (a raw message as the body) is a delivery by Email Routing, now or `?days=`
// ago. `GET /test/left` is what Email Sending got. A word in the subject makes a send go wrong:
// - `[before <code>]`, `[after <code>]`: Email Sending fails with that code, before or after the
//   message left; `[before <code> <address>]` only for that recipient;
// - `[slow]`: it takes a second;
// - `[cut]`: the message leaves, and the connection ends with no answer to the client.
//
// A path under `/box/<name>/` is of another mailbox, which is new when it is first used: a test of the
// calendar has one of its own. `POST /test/expire` makes the calendar forget what changed until now, as
// it does after many deletions.

import { AsyncLocalStorage } from "node:async_hooks";
import { spawn } from "node:child_process";
import type { IncomingMessage, ServerResponse } from "node:http";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { failure } from "./fakes/email.ts";
import { ADDRESS, ORIGIN, PASSWORD, World } from "./fakes/world.ts";

const LIFE = 30 * 60_000;
/** The HTTP request that a send belongs to. */
const current = new AsyncLocalStorage<{ cut: boolean }>();

if (process.argv[2] === "up") {
  const child = spawn(process.execPath, [import.meta.filename], { detached: true, stdio: ["ignore", "pipe", "inherit"] });
  child.once("exit", (code) => process.exit(code ?? 1));
  child.stdout.once("data", (text) => {
    process.stdout.write(text);
    process.exit(0);
  });
} else {
  serve();
}

/** The mailboxes, by name. */
const worlds = new Map<string, World>();

function worldOf(name: string): World {
  let world = worlds.get(name);
  if (!world) worlds.set(name, (world = opened()));
  return world;
}

function opened(): World {
  const world = new World();
  for (const when of ["before", "after"] as const) {
    world.outbox[when] = async (message) => {
      const text = "raw" in message ? String(message.raw) : message.subject;
      if (when === "before" && text.includes("[slow]")) await new Promise((done) => setTimeout(done, 1000));
      const request = current.getStore();
      if (when === "after" && request && text.includes("[cut]")) request.cut = true;
      const [, code, address] = new RegExp(`\\[${when} (\\w+)(?: ([^\\]]+))?\\]`).exec(text) ?? [];
      if (code && (!address || ("raw" in message && message.to === address))) throw failure(code);
    };
  }
  return world;
}

function serve(): void {
  const server = createServer((req, res) => {
    const [, name = "", path] = /^(?:\/box\/(\w+))?(.*)$/s.exec(req.url ?? "/")!;
    answer(worldOf(name), path, req, res).catch((e) => {
      console.error(e);
      res.destroy();
    });
  });
  server.listen(0, "127.0.0.1", () => {
    const env = {
      HYPERBOX_MAILBOX_SERVER: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
      HYPERBOX_MAILBOX_SESSION: `${ORIGIN}/.well-known/jmap`,
      HYPERBOX_MAILBOX_USER: ADDRESS,
      HYPERBOX_MAILBOX_PASSWORD: PASSWORD,
      HYPERBOX_MAILBOX_PID: String(process.pid),
    };
    process.stdout.write(Object.entries(env).map(([name, value]) => `export ${name}='${value}'\n`).join(""));
  });
  setInterval(() => worlds.forEach((world) => void world.runAlarm()), 1000);
  setTimeout(() => process.exit(0), LIFE);
}

/** The Worker sees the address that the session names: a client checks it, and sends the request here. */
async function answer(world: World, path: string, req: IncomingMessage, res: ServerResponse): Promise<void> {
  const chunks: Buffer[] = [];
  for await (const chunk of req) chunks.push(chunk);
  const body = Buffer.concat(chunks);
  const url = new URL(path, ORIGIN);
  if (url.pathname === "/test/deliver") {
    await deliver(world, new Uint8Array(body), Number(url.searchParams.get("days")));
    res.writeHead(204).end();
    return;
  }
  if (url.pathname === "/test/expire") {
    world.storage.db.exec("UPDATE calendar SET seq = seq + 1, forgotten = seq + 1");
    res.writeHead(204).end();
    return;
  }
  if (url.pathname === "/test/left") {
    // The bytes of a file as a list of numbers.
    const left = JSON.stringify(world.outbox.left, (_, value) => (value instanceof Uint8Array ? [...value] : value));
    res.writeHead(200, { "content-type": "application/json" }).end(left);
    return;
  }
  // `World.fetch` signs in for a test that names no credentials: a client here has to do it.
  const headers = new Headers({ authorization: "" });
  for (const [name, value] of Object.entries(req.headers)) headers.set(name, String(value));
  // Each connection is a client address of its own: the wrong passwords of one test, or of an earlier
  // run, do not count for the others.
  const port = req.socket.remotePort ?? 0;
  headers.set("cf-connecting-ip", `10.0.${port >> 8}.${port & 255}`);
  const request = { cut: false };
  const out = await current.run(request, () => world.fetch(path, { method: req.method, headers, ...(body.length > 0 ? { body } : {}) }));
  if (request.cut) {
    res.destroy();
    return;
  }
  res.writeHead(out.status, Object.fromEntries(out.headers));
  if (!out.body) {
    res.end();
    return;
  }
  // A client that goes away in the middle ends the stream, and no more.
  await pipeline(Readable.fromWeb(out.body as Parameters<typeof Readable.fromWeb>[0]), res).catch(() => {});
}

/** The Worker reads the time of a delivery first, before it waits for anything. */
function deliver(world: World, raw: Uint8Array, daysAgo: number): Promise<void> {
  const now = Date.now;
  Date.now = () => now() - daysAgo * 24 * 3_600_000;
  try {
    return world.deliver(raw);
  } finally {
    Date.now = now;
  }
}
