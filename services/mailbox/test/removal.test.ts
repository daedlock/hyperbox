import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { ADDRESS, basic, event, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

const HOUR = 3_600_000;

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

/** Hyperbox uploads the Worker for the removal: the same store and bucket, and one more binding. */
function removing(world: World): World {
  world.env.MAILBOX_REMOVAL = "yes";
  world.restart();
  return world;
}

async function remove(world: World): Promise<{ deleted: number; left: number }> {
  const answer = await world.fetch("/removal", { method: "POST" });
  assert.equal(answer.status, 200);
  return await answer.json() as { deleted: number; left: number };
}

function fill(world: World, objects: number): void {
  for (let i = 0; i < objects; i++) world.bucket.objects.set(`mail/${String(i).padStart(36, "0")}`, new Uint8Array(1));
}

test("a mailbox in use has no path that deletes it", async () => {
  const world = new World();
  await world.deliver(mail("Lunch"));
  for (const method of ["POST", "GET", "DELETE"]) assert.equal((await world.fetch("/removal", { method })).status, 404);
  assert.equal(world.bucket.objects.size, 1);
  assert.deepEqual(await world.subjects(), ["Lunch"]);
});

test("the size is the messages with their bytes, and the events", async () => {
  const world = new World();
  const size = async () => await (await world.fetch("/size")).json();
  assert.deepEqual(await size(), { messages: 0, bytes: 0, events: 0 });
  const mails = [mail("Lunch"), mail("Dinner")];
  for (const text of mails) await world.deliver(text);
  for (const uid of ["lunch", "dinner"]) await world.putEvent(`${uid}.ics`, event(uid));
  await world.putEvent("lunch.ics", event("lunch", "SUMMARY:Later"));
  await world.fetch("/dav/calendars/calendar/dinner.ics", { method: "DELETE" });
  assert.deepEqual(await size(), { messages: 2, bytes: mails.join("").length, events: 1 });
  assert.equal((await world.fetch("/size", { headers: { authorization: "" } })).status, 401);
  // The rows have the headers too: a large mailbox is not read whole for a number.
  const plan = world.storage.db.prepare("EXPLAIN QUERY PLAN SELECT COUNT(*), SUM(size) FROM emails").all();
  assert.match(JSON.stringify(plan), /COVERING INDEX emails_size/);
});

test("a mailbox that is removed takes no mail, answers no client, and deletes all its messages", async () => {
  const world = new World();
  await world.deliver(mail("Lunch"));
  await world.upload(mail("Draft"));
  await world.putEvent("lunch.ics", event("lunch"));
  world.bucket.objects.set("mail", new Uint8Array(1));
  world.bucket.objects.set("photos/file", new Uint8Array(1));
  world.bucket.objects.set("mail/archive-2019.mbox", new Uint8Array(1));
  removing(world);
  await assert.rejects(world.deliver(mail("Late")));
  const methodCalls = [["Mailbox/get", { accountId: "mailbox" }, "c0"]];
  const jmap = { method: "POST", body: JSON.stringify({ using: [], methodCalls }), headers: { "content-type": "application/json" } };
  for (const [path, init] of [["/.well-known/jmap", {}], ["/version", {}], ["/size", {}], ["/jmap/", jmap], ["/jmap/eventsource/", {}], ["/removal", {}],
    ["/.well-known/caldav", {}], ["/dav/", { method: "OPTIONS" }], ["/dav/calendars/calendar/", { method: "PROPFIND" }], ["/dav/calendars/calendar/lunch.ics", {}]] as [string, RequestInit][]) {
    assert.equal((await world.fetch(path, init)).status, 404, path);
  }
  assert.equal((await world.fetch("/removal", { method: "POST", headers: { authorization: basic(ADDRESS, "not-the-right-password") } })).status, 401);
  assert.equal(world.bucket.objects.size, 5);
  const events = () => world.storage.db.prepare("SELECT COUNT(*) AS n FROM events").get()!.n;
  assert.equal(events(), 1);
  assert.deepEqual(await remove(world), { deleted: 2, left: 0 });
  assert.equal(events(), 0);
  assert.deepEqual([...world.bucket.objects.keys()], ["mail", "photos/file", "mail/archive-2019.mbox"], "a file of the person stays");
  assert.deepEqual(await remove(world), { deleted: 0, left: 0 }, "a second one finds nothing");
});

test("the alarm of a mailbox that is removed does nothing", async () => {
  const world = new World();
  world.before = (method) => {
    if (method === "endDelivery") throw new Error("cut");
  };
  await assert.rejects(world.deliver(mail("Lunch")));
  world.before = () => {};
  const alarm = world.storage.alarm;
  removing(world);
  mock.timers.tick(48 * HOUR);
  assert.ok(alarm !== null && (await world.runAlarm()));
  assert.equal(world.storage.db.prepare("SELECT COUNT(*) AS n FROM emails").get()!.n, 0);
  assert.equal(world.storage.alarm, null, "and it is not set again");
});

test("a large mailbox goes in short calls that say how much is left", async () => {
  const world = new World();
  const messages = 23_500;
  fill(world, messages);
  await world.emails();
  world.storage.db.exec(`WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ${messages})
    INSERT INTO emails (num, blob, thread, received, size, headers, preview) SELECT i, i, i, 0, 1, '', '' FROM n`);
  removing(world);
  // Each list takes a second.
  world.bucket.before = (op) => void (op === "list" && mock.timers.tick(1000));
  assert.deepEqual(await remove(world), { deleted: 15_000, left: 8_500 });
  assert.deepEqual(await remove(world), { deleted: 8_500, left: 0 });
  assert.equal(world.bucket.objects.size, 0);
});

test("0 is only for an empty bucket, also when it has more than the messages", async () => {
  const world = removing(new World());
  fill(world, 20_000);
  world.bucket.before = (op) => void (op === "list" && mock.timers.tick(1000));
  assert.deepEqual(await remove(world), { deleted: 15_000, left: 1 });
  assert.deepEqual(await remove(world), { deleted: 5_000, left: 0 });
});

test("many files of the person beside the mail do not hold up the removal", async () => {
  const world = removing(new World());
  const files = 7_000;
  for (let i = 0; i < files; i++) world.bucket.objects.set(`mail/a${i}.eml`, new Uint8Array(1));
  world.bucket.objects.set(`mail/${"f".repeat(36)}`, new Uint8Array(1));
  assert.deepEqual(await remove(world), { deleted: 1, left: 0 });
  assert.equal(world.bucket.objects.size, files);
});

test("a call that is cut off is made again", async () => {
  const world = removing(new World());
  fill(world, 12_000);
  let deletions = 0;
  world.bucket.before = (op) => {
    if (op === "delete" && ++deletions === 7_000) throw new Error("the end of the invocation");
  };
  assert.equal((await world.fetch("/removal", { method: "POST" })).status, 500);
  const there = world.bucket.objects.size;
  assert.ok(there > 0 && there < 12_000);
  assert.equal((await remove(world)).left, 0);
  assert.equal(world.bucket.objects.size, 0);
});

test("a mailbox whose store does not work is removed too", async () => {
  const world = removing(new World());
  fill(world, 40_000);
  world.before = () => {
    throw new Error("the Durable Object does not start");
  };
  world.bucket.before = (op) => void (op === "list" && mock.timers.tick(1000));
  const answers: Json[] = [];
  do answers.push(await remove(world));
  while (answers.at(-1)!.left > 0);
  assert.deepEqual(answers.map((a) => a.left), [1, 1, 0]);
  assert.equal(world.bucket.objects.size, 0);
});
