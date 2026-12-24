// A mailbox that an older version of the Worker made goes on with this one. `version1.json` is the
// storage and the bucket that version 1 left when it stopped: a mail that came, a sent message, one
// whose Sent copy could not be written, one with an unknown end, and one on its way. `version2.json`
// is what version 2 left: a mail, a sent message, and an invitation that still goes to two guests.

import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ADDRESS, event, header, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

const MINUTE = 60_000;
const LINA = "lina@example.com";
const [OLD, OLD2] = [1, 2].map((version) => JSON.parse(readFileSync(join(import.meta.dirname, `version${version}.json`), "utf8")) as Json);

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

function left(old: Json): World {
  const world = new World();
  const { db } = world.storage;
  for (const sql of old.schema) db.exec(sql);
  for (const [table, rows] of Object.entries(old.rows as Record<string, Json[]>)) {
    for (const row of rows) db.prepare(`INSERT INTO ${table} (${Object.keys(row).join()}) VALUES (${Object.keys(row).map(() => "?").join()})`).run(...Object.values(row));
  }
  for (const [key, text] of Object.entries(old.objects as Record<string, string>)) world.bucket.objects.set(key, new Uint8Array(Buffer.from(text, "latin1")));
  world.storage.alarm = old.alarm;
  return world;
}

async function wait(world: World, time: number): Promise<void> {
  const end = Date.now() + time;
  for (let i = 0; i < 1000 && world.storage.alarm !== null && world.storage.alarm <= end; i++) {
    mock.timers.tick(Math.max(world.storage.alarm - Date.now(), 0));
    await world.runAlarm();
  }
  mock.timers.tick(Math.max(end - Date.now(), 0));
}

const own = (subject: string, to = LINA) => mail(subject, { From: `Ada <${ADDRESS}>`, To: to });

test("an old store becomes the same as a new one, and its first entries never change", async () => {
  const fresh = new World();
  await fresh.emails();
  const schema = (world: World) => world.storage.db.prepare("SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name").all().map((r) => ({ ...r }));
  const versions = (world: World) => world.storage.db.prepare("SELECT version FROM migrations ORDER BY version").all().map((r) => r.version);
  assert.deepEqual(versions(fresh), [0, 1, 2, 3]);
  for (const [from, emails] of [[OLD, 5], [OLD2, 3]] as [Json, number][]) {
    const old = left(from);
    assert.equal((await old.emails()).length, emails);
    assert.deepEqual(schema(old), schema(fresh));
    assert.deepEqual(versions(old), versions(fresh));
    old.restart();
    assert.equal((await old.emails()).length, emails, "a second start changes nothing");
  }
});

test("the mail, the state and the sends of an old store go on with the first request", async () => {
  const world = left(OLD);
  const state = `${OLD.rows.state[0].epoch}-${OLD.rows.state[0].seq}`;
  assert.equal(await world.state(), state, "a client goes on from where it was");
  const bySubject = async () => Object.fromEntries((await world.emails()).map((e) => [header(e, "subject"), e]));
  const before = await bySubject();
  assert.deepEqual(Object.keys(before).sort(), ["Dinner", "Hello", "Lunch", "Unknown", "Way"]);

  // Sent already: nothing leaves again.
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { sent: before.Lunch.id });
  // It was on its way when the new version came.
  assert.equal(await world.send(own("Way"), [LINA]), "unconfirmed");
  assert.equal(world.outbox.left.length, 0);
  await wait(world, 2 * MINUTE);
  const dinner = OLD.rows.sends.find((s: Json) => s.message_id === "<Dinner@example.com>");
  assert.equal(header((await bySubject()).Dinner, "message-id"), dinner.sent_id, "the alarm wrote the Sent copy");
  // The person sends the two with no known end again.
  for (const subject of ["Way", "Unknown"]) assert.ok("sent" in (await world.send(own(subject), [LINA]) as Json));
  assert.equal(world.outbox.left.length, 2);

  const calendar = "Content-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR";
  assert.ok("sent" in (await world.send(own("Review").replace("\r\n\r\n", `\r\n${calendar}\r\n`), [LINA, "omar@example.com"]) as Json));
  await wait(world, 0);
  assert.equal(world.outbox.left.length, 4);
  await wait(world, 25 * 60 * MINUTE);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 6);
});

test("the work of version 2 goes on, and its mailbox has a calendar now", async () => {
  mock.timers.setTime(Date.parse("2026-12-22T09:00:00Z"));
  const world = left(OLD2);
  const state = `${OLD2.rows.state[0].epoch}-${OLD2.rows.state[0].seq}`;
  assert.equal(await world.state(), state);
  const made = await world.putEvent("lunch.ics", event("lunch"));
  assert.equal(made.status, 201);
  assert.equal(await world.state(), state, "the mail did not change");
  await wait(world, MINUTE);
  assert.deepEqual(world.outbox.left.map((l) => l.recipients.join()).sort(), ["omar@example.com", "sam@example.com"]);
  assert.equal((await world.emails()).length, 3);
  assert.equal(await (await world.fetch("/dav/calendars/calendar/lunch.ics")).text(), event("lunch"));
});

/** Hyperbox says that an update works only when the store runs the new code too. */
test("the version of the store is 0 when it does not open, or runs the code of version 1", async () => {
  const said = async (world: World) => await (await world.fetch("/version")).json();
  const world = left(OLD);
  assert.deepEqual(await said(world), { version: 3, store: 3 });
  const broken = new World();
  broken.storage.db.exec("CREATE TABLE emails (other TEXT)");
  assert.deepEqual(await said(broken), { version: 3, store: 0 });
  // Cloudflare lets the older object run on for some minutes, and it has no such call.
  Object.defineProperty(world.box, "version", { value: undefined });
  assert.deepEqual(await said(world), { version: 3, store: 0 });
});
