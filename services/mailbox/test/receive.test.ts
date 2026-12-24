import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import { header, mail, World } from "./fakes/world.ts";

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const MB = 1024 * 1024;

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

/** Fires the alarm for as long as it is due. */
async function alarms(world: World): Promise<void> {
  for (let i = 0; i < 50 && (await world.runAlarm()); i++);
}

test("a delivered message is in the Inbox, unread, with its headers, preview and exact bytes", async () => {
  const world = new World();
  const text = mail("Lunch", { To: "Ada <ada@example.com>,\r\n Grace <grace@example.com>" }, "See you at 12.\r\n\r\nSam");
  await world.deliver(text);
  const [email] = await world.emails();
  assert.deepEqual(email.mailboxIds, { inbox: true });
  assert.deepEqual(email.keywords, {});
  assert.equal(email.receivedAt, new Date().toISOString().replace(".000Z", "Z"));
  assert.equal(email.size, text.length);
  assert.equal(email.preview, "See you at 12. Sam");
  assert.deepEqual(email.headers[1], { name: "To", value: " Ada <ada@example.com>,\r\n Grace <grace@example.com>" });
  assert.equal(await world.raw(email), text);
  world.checkObjects();
  assert.equal(world.storage.db.prepare("SELECT COUNT(*) AS n FROM deliveries").get()!.n, 0);
});

test("R2 fails: the sender tries again, nothing shows before, and the mail shows once", async () => {
  const world = new World();
  world.bucket.before = (op) => { if (op === "put") throw new Error("R2 is down"); };
  await assert.rejects(world.deliver(mail("Lunch")), /R2 is down/);
  assert.deepEqual(await world.subjects(), []);
  world.bucket.before = () => {};
  await world.deliver(mail("Lunch"));
  // The first try's record stays a day, in case its write is only slow; then it goes.
  mock.timers.tick(10 * MINUTE);
  await alarms(world);
  assert.equal(world.storage.db.prepare("SELECT COUNT(*) AS n FROM deliveries").get()!.n, 1);
  for (let i = 0; i < 8; i++) {
    mock.timers.tick(6 * 60 * MINUTE);
    await alarms(world);
  }
  assert.equal(world.storage.db.prepare("SELECT COUNT(*) AS n FROM deliveries").get()!.n, 0);
  assert.deepEqual(await world.subjects(), ["Lunch"]);
  world.checkObjects();
});

test("the Durable Object is down before the bytes: nothing is written, and the sender tries again", async () => {
  const world = new World();
  world.before = (method) => { if (method === "beginDelivery") throw new Error("overloaded"); };
  await assert.rejects(world.deliver(mail("Lunch")), /overloaded/);
  assert.equal(world.bucket.objects.size, 0);
});

test("the Durable Object fails after the bytes are stored: the alarm shows the mail, as received then", async () => {
  const world = new World();
  world.before = (method) => { if (method === "endDelivery") throw new Error("reset"); };
  const received = new Date().toISOString().replace(".000Z", "Z");
  await assert.rejects(world.deliver(mail("Lunch")), /reset/);
  world.before = () => {};
  world.restart();
  assert.deepEqual(await world.subjects(), []);
  world.checkObjects();
  mock.timers.tick(3 * MINUTE);
  await alarms(world);
  const [email] = await world.emails();
  assert.equal(header(email, "subject"), "Lunch");
  assert.equal(email.receivedAt, received);
  assert.equal(email.preview, "Text of Lunch.");
  // The sender's next try comes after it.
  await world.deliver(mail("Lunch"));
  mock.timers.tick(3 * MINUTE);
  await alarms(world);
  assert.deepEqual(await world.subjects(), ["Lunch"]);
  assert.equal(world.bucket.objects.size, 1);
  assert.equal(await world.raw((await world.emails())[0]), mail("Lunch"));
});

test("the sender's retry comes before the alarm: one mail, and only the second object goes", async () => {
  const world = new World();
  world.before = (method) => { if (method === "endDelivery") throw new Error("reset"); };
  await assert.rejects(world.deliver(mail("Lunch")));
  world.before = () => {};
  await world.deliver(mail("Lunch"));
  const [{ blobId }] = await world.emails();
  assert.equal(world.bucket.objects.size, 2);
  mock.timers.tick(3 * MINUTE);
  await alarms(world);
  assert.deepEqual([...world.bucket.objects.keys()], [`mail/${blobId}`]);
  assert.deepEqual(await world.subjects(), ["Lunch"]);
  world.checkObjects();
});

test("the mail is stored but the answer is lost: the retry adds nothing and deletes only its own object", async () => {
  const world = new World();
  world.after = (method) => { if (method === "endDelivery") throw new Error("connection lost"); };
  await assert.rejects(world.deliver(mail("Lunch")));
  world.after = () => {};
  const [{ blobId }] = await world.emails();
  await world.deliver(mail("Lunch"));
  await alarms(world);
  assert.deepEqual([...world.bucket.objects.keys()], [`mail/${blobId}`]);
  assert.deepEqual(await world.subjects(), ["Lunch"]);
});

test("a slow Worker ends after the alarm did its work: one mail, with its object", async () => {
  const world = new World();
  world.bucket.written = async () => {
    mock.timers.tick(3 * MINUTE);
    await alarms(world);
  };
  await world.deliver(mail("Slow"));
  await alarms(world);
  assert.deepEqual(await world.subjects(), ["Slow"]);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 1);
});

test("a recovery that fails is tried again until it works, however long R2 is down", async () => {
  const world = new World();
  world.before = (method) => { if (method === "endDelivery") throw new Error("reset"); };
  await assert.rejects(world.deliver(mail("Lunch")));
  world.before = () => {};
  world.bucket.before = () => { throw new Error("R2 is down"); };
  const logged = mock.method(console, "error", () => {});
  let tries = 0;
  for (let i = 0; i < 20; i++) {
    mock.timers.tick(DAY / 2);
    if (await world.runAlarm()) tries++;
    assert.equal(world.bucket.objects.size, 1);
  }
  assert.equal(tries, 20);
  assert.equal(logged.mock.callCount(), 20);
  logged.mock.restore();
  world.bucket.before = () => {};
  mock.timers.tick(DAY);
  await alarms(world);
  assert.deepEqual(await world.subjects(), ["Lunch"]);
});

test("two mails with one Message-ID both show", async () => {
  const world = new World();
  const id = { "Message-ID": "<always-the-same@example.com>" };
  await world.deliver(mail("Report", id, "Monday"));
  await world.deliver(mail("Report", id, "Tuesday"));
  await world.deliver(mail("Another report", id, "Tuesday"));
  assert.deepEqual(await world.subjects(), ["Another report", "Report", "Report"]);
});

test("a machine that writes one Message-ID and one text each night: each mail shows, and a retry does not", async () => {
  const world = new World();
  const night = (date: string) => mail("Backup report", { "Message-ID": "<backup@nas.example.com>", Date: date }, "Backup finished. 0 errors.");
  await world.deliver(night("Mon, 21 Dec 2026 02:00:00 +0000"));
  await world.deliver(night("Tue, 22 Dec 2026 02:00:00 +0000"));
  await world.deliver(night("Tue, 22 Dec 2026 02:00:00 +0000"));
  await alarms(world);
  assert.equal((await world.emails()).length, 2);
  assert.equal(world.bucket.objects.size, 2);
});

test("a forged copy that comes first does not hide the real mail", async () => {
  for (const forged of [{ "Content-Type": "application/octet-stream" }, { "Content-Transfer-Encoding": "base64" }, { "Content-Disposition": "attachment" }, { "Reply-To": "evil@evil.example.net" }, { "List-Unsubscribe": "<https://evil.example.net>" }]) {
    const world = new World();
    await world.deliver(mail("Notice", forged));
    await world.deliver(mail("Notice"));
    assert.equal((await world.emails()).length, 2, JSON.stringify(forged));
  }
});

test("the same mail a week after the first is a new one: no sender tries for so long", async () => {
  const world = new World();
  await world.deliver(mail("Same"));
  mock.timers.tick(6 * DAY);
  await world.deliver(mail("Same"));
  assert.equal((await world.emails()).length, 1);
  mock.timers.tick(2 * DAY);
  await world.deliver(mail("Same"));
  assert.equal((await world.emails()).length, 2);
  // A retry of the new one is found by the new one.
  await world.deliver(mail("Same"));
  assert.equal((await world.emails()).length, 2);
  await alarms(world);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 2);
});

test("a retry with other trace fields is the same mail; one for another recipient is not", async () => {
  const world = new World();
  await world.deliver(mail("Lunch", { Received: "from a.example.com by mx.example.com; 09:00" }));
  await world.deliver(mail("Lunch", { Received: "from b.example.com by mx.example.com; 09:01" }), { chunk: 1 });
  assert.equal((await world.emails()).length, 1);
  await world.deliver(mail("Lunch"), { to: "Ada@Example.com" });
  assert.equal((await world.emails()).length, 1);
  await world.deliver(mail("Lunch"), { to: "ada+other@example.com" });
  assert.equal((await world.emails()).length, 2);
});

test("with no Message-ID the Date tells mails apart; with neither each delivery shows", async () => {
  const world = new World();
  const at = (date: string | null) => mail("Backup done", { "Message-ID": null, Date: date }, "OK");
  const ago = (ms: number) => new Date(Date.now() - ms).toUTCString().replace("GMT", "+0000 (UTC)");
  await world.deliver(at(ago(2 * DAY)));
  await world.deliver(at(ago(2 * DAY)));
  assert.equal((await world.emails()).length, 1);
  await world.deliver(at(ago(DAY)));
  assert.equal((await world.emails()).length, 2);
  await world.deliver(at(null));
  await world.deliver(at(null));
  assert.equal((await world.emails()).length, 4);
  // A camera with no clock: each of its alarms has the same Date.
  for (const date of ["Thu, 01 Jan 1970 00:00:00 +0000", "Thu, 01 Jan 1970 00:00:00 +0000", "today", "today"]) await world.deliver(at(date));
  assert.equal((await world.emails()).length, 8);
});

test("the runtime stops the Durable Object while it reads one delivery: the next alarm begins with the others", async () => {
  const world = new World();
  world.before = (method) => { if (method === "endDelivery") throw new Error("reset"); };
  await assert.rejects(world.deliver(mail("Poison")));
  mock.timers.tick(1000);
  await assert.rejects(world.deliver(mail("Lunch")));
  world.before = () => {};
  mock.timers.tick(3 * MINUTE);
  const [poison] = world.bucket.objects.keys();
  // The read does not end, and nothing after it runs: no error to catch.
  let reads = 0;
  world.bucket.before = (op, key) => op === "get" && key === poison && ++reads > 0 ? new Promise(() => {}) : undefined;
  void world.runAlarm();
  while (reads === 0) await new Promise((r) => setImmediate(r));
  world.restart();
  // The runtime fires an alarm that did not end again.
  void world.box.alarm();
  for (let i = 0; i < 50; i++) await new Promise((r) => setImmediate(r));
  assert.deepEqual([reads, await world.subjects()], [1, ["Lunch"]]);
  world.bucket.before = () => {};
  mock.timers.tick(MINUTE);
  await alarms(world);
  assert.deepEqual((await world.subjects()).sort(), ["Lunch", "Poison"]);
});

test("two tries at the same time: one mail", async () => {
  const world = new World();
  await Promise.all([world.deliver(mail("Lunch")), world.deliver(mail("Lunch")), world.deliver(mail("Dinner"))]);
  await alarms(world);
  assert.deepEqual((await world.subjects()).sort(), ["Dinner", "Lunch"]);
  assert.equal(world.bucket.objects.size, 2);
});

test("a message that the person destroyed shows again when it is sent again", async () => {
  const world = new World();
  await world.deliver(mail("Lunch"));
  await world.call("Email/set", { destroy: [(await world.emails())[0].id] });
  await world.deliver(mail("Lunch"));
  assert.deepEqual(await world.subjects(), ["Lunch"]);
  await alarms(world);
  world.checkObjects();
});

test("Cloudflare's own check result is kept; one that came with the message is not", async () => {
  const world = new World();
  const stored = async (value: string | null) => {
    await world.deliver(mail(`Mail ${Math.random()}`, { "Authentication-Results": value }));
    return world.storage.db.prepare("SELECT authentication FROM emails ORDER BY num DESC LIMIT 1").get()!.authentication;
  };
  assert.equal(await stored("mx.cloudflare.net;\r\n dkim=pass header.d=example.com"), "mx.cloudflare.net; dkim=pass header.d=example.com");
  assert.equal(await stored("mx.example.com; dkim=pass"), null);
  assert.equal(await stored("mx.cloudflare.net.example.com; dkim=pass"), null);
  assert.equal(await stored(null), null);
  await world.deliver(`Authentication-Results: mx.example.com; spf=fail\r\n${mail("Forged", { "Authentication-Results": "mx.cloudflare.net; spf=pass" })}`);
  assert.equal(world.storage.db.prepare("SELECT authentication FROM emails ORDER BY num DESC LIMIT 1").get()!.authentication, null);
});

test("a 20 MB message streams through and its bytes are exact", async () => {
  const world = new World();
  const text = mail("Big", {}, "First line.\r\n" + "0123456789abcdef".repeat((20 << 20) / 16));
  await world.deliver(text);
  const [email] = await world.emails();
  assert.equal(email.size, text.length);
  assert.ok(Buffer.from(world.bucket.objects.get(`mail/${email.blobId}`)!).equals(Buffer.from(text)));
  assert.match(email.preview, /^First line\. 0123/);
});

test("a delivery holds no more than the start of its message in memory", async () => {
  setFlagsFromString("--expose-gc");
  const gc = runInNewContext("gc") as () => void;
  const held = () => (gc(), process.memoryUsage().arrayBuffers);
  const world = new World();
  const size = 24 * MB;
  const start = new TextEncoder().encode(mail("Big"));
  let [sent, stored, most] = [0, 0, 0];
  // Neither the sender nor the bucket keeps a byte, so what is held is the Worker's.
  world.bucket.put = async (_, value) => {
    for await (const chunk of value as ReadableStream<Uint8Array>) {
      if (Math.floor((stored + chunk.length) / MB) > Math.floor(stored / MB)) most = Math.max(most, held());
      stored += chunk.length;
    }
    return { size: stored };
  };
  const before = held();
  const raw = new ReadableStream<Uint8Array>({
    pull(controller) {
      if (sent >= size) return controller.close();
      const chunk = new Uint8Array(Math.min(64 * 1024, size - sent)).fill(120);
      if (sent === 0) chunk.set(start);
      sent += chunk.length;
      controller.enqueue(chunk);
    },
  });
  await world.email({ raw, rawSize: size });
  assert.equal(stored, size);
  assert.ok(most - before < 3 * MB, `${((most - before) / MB).toFixed(1)} MB`);
});

test("a header section past every limit: the mail shows with the fields that matter", async () => {
  const world = new World();
  const junk = Array.from({ length: 900 }, (_, i) => `X-Junk-${i}: ${"j".repeat(80)}`).join("\r\n");
  await world.deliver(`${junk}\r\n${mail("After the junk", { To: Array.from({ length: 3000 }, (_, i) => `person${i}@example.com`).join(",\r\n ") })}`);
  const [email] = await world.emails();
  assert.equal(header(email, "subject"), "After the junk");
  assert.equal(header(email, "message-id"), "<After%20the%20junk@example.com>");
  assert.match(header(email, "to")!, /^person0@example\.com,[^]*person\d+@example\.com$/);
  assert.equal(email.headers.length, 500);
  assert.ok(JSON.stringify(email.headers).length < 100_000);

  // Few fields, but each one long: a page of 200 such Emails must stay under what the app reads.
  await world.deliver(`${Array.from({ length: 20 }, (_, i) => `X-Long-${i}: ${"j".repeat(10_000)}`).join("\r\n")}\r\n${mail("Long fields")}`);
  const [long] = await world.emails();
  assert.equal(header(long, "subject"), "Long fields");
  assert.ok(JSON.stringify(long.headers).length < 70_000);

  // No end of the headers in 1 MB: it is kept, and never taken for a second try.
  const endless = "Subject: Endless\r\nMessage-ID: <endless@example.com>\r\n" + "X: y\r\n".repeat(200_000);
  await world.deliver(endless);
  await world.deliver(`${endless}Y: another mail\r\n`);
  assert.deepEqual((await world.subjects()).slice(0, 2), ["Endless", "Endless"]);
});

test("a message with no headers, or empty, is kept too", async () => {
  const world = new World();
  await world.deliver("\r\nOnly a body");
  await world.deliver("no header and no body");
  const emails = await world.emails();
  assert.equal(emails.length, 2);
  assert.deepEqual(emails.map((e) => e.headers), [[], []]);
  assert.equal(emails[1].preview, "Only a body");
});

test("replies share a thread, also when the reply comes first", async () => {
  const world = new World();
  await world.deliver(mail("Re: Plan", { "Message-ID": "<b@example.com>", "In-Reply-To": "<a@example.com>", References: "<a@example.com>" }));
  await world.deliver(mail("Plan", { "Message-ID": "<a@example.com>" }));
  await world.deliver(mail("Re: Plan", { "Message-ID": "<c@example.com>", References: "<a@example.com>\r\n <b@example.com>" }));
  await world.deliver(mail("Other"));
  const threads = (await world.emails()).map((e) => e.threadId);
  assert.equal(new Set(threads.slice(1)).size, 1);
  assert.notEqual(threads[0], threads[1]);
});
