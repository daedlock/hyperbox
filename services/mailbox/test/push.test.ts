import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { event, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

mock.timers.enable({ apis: ["Date", "setInterval"], now: Date.parse("2026-12-22T09:00:00Z") });

const URL_OF = (query = "types=Email%2CMailbox&closeafter=no&ping=30") => `/jmap/eventsource/?${query}`;

/** An open stream, read event by event. */
class Client {
  #reader: ReadableStreamDefaultReader<Uint8Array>;
  constructor(answer: Response) {
    assert.equal(answer.status, 200);
    assert.equal(answer.headers.get("content-type"), "text/event-stream");
    this.#reader = answer.body!.getReader();
  }
  /** The next event's name and data; null at the end of the stream. */
  async next(): Promise<[string, Json] | null> {
    for (;;) {
      const { value, done } = await this.#reader.read();
      if (done) return null;
      const lines = new TextDecoder().decode(value).split("\n");
      const field = (name: string) => lines.find((l) => l.startsWith(`${name}: `))?.slice(name.length + 2);
      if (field("event")) return [field("event")!, JSON.parse(field("data")!)];
    }
  }
  cancel() {
    return this.#reader.cancel();
  }
}

const open = async (world: World, query?: string, headers: Record<string, string> = {}) => new Client(await world.fetch(URL_OF(query), { headers }));

test("a stream hears of a delivery, a change and a destroy, each with the new state", async () => {
  const world = new World();
  const client = await open(world);
  await world.deliver(mail("One"));
  assert.deepEqual(await client.next(), ["state", { "@type": "StateChange", changed: { mailbox: { Email: await world.state(), Mailbox: await world.state() } } }]);
  await world.call("Email/set", { update: { m1: { "keywords/$seen": true } } });
  assert.equal((await client.next())![1].changed.mailbox.Email, await world.state());
  await world.call("Email/set", { destroy: ["m1"] });
  assert.equal((await client.next())![1].changed.mailbox.Email, await world.state());
});

test("a change is not lost when it comes after the opening and before the client has the answer", async () => {
  const world = new World();
  world.after = async (method) => {
    if (method !== "fetch") return;
    world.after = () => {};
    await world.deliver(mail("One"));
  };
  const client = await open(world);
  assert.equal((await client.next())![1].changed.mailbox.Email, await world.state());
});

test("reading mail says nothing, and a call that changes nothing says nothing", async () => {
  const world = new World();
  await world.deliver(mail("One"));
  const client = await open(world);
  await world.emails();
  await world.call("Email/set", { update: { m1: { "mailboxIds/inbox": true } } });
  mock.timers.tick(30_000);
  assert.deepEqual(await client.next(), ["ping", { interval: 30 }]);
});

test("pings come as asked", async () => {
  const world = new World();
  const client = await open(world);
  for (let i = 0; i < 20; i++) {
    mock.timers.tick(30_000);
    assert.deepEqual(await client.next(), ["ping", { interval: 30 }]);
  }
  assert.equal((await world.fetch(URL_OF("types=*&closeafter=no&ping=x"))).status, 400);
});

test("each device has its own stream, and only the types it asked for", async () => {
  const world = new World();
  const [a, b, calendar] = [await open(world), await open(world, "types=Email&closeafter=no&ping=0"), await open(world, "types=CalendarEvent&closeafter=no&ping=30")];
  await world.deliver(mail("One"));
  assert.deepEqual(Object.keys((await a.next())![1].changed.mailbox), ["Email", "Mailbox"]);
  assert.deepEqual(Object.keys((await b.next())![1].changed.mailbox), ["Email"]);
  mock.timers.tick(30_000);
  assert.equal((await calendar.next())![0], "ping", "mail is no change of the calendar");
  await world.putEvent("lunch.ics", event("lunch"));
  const [, { changed }] = (await calendar.next())!;
  assert.deepEqual(Object.keys(changed.mailbox), ["CalendarEvent"]);
  mock.timers.tick(30_000);
  assert.equal((await a.next())![0], "ping", "an event is no change of the mail");
  // The app has one stream for both.
  const both = await open(world, "types=Email,Mailbox,CalendarEvent&closeafter=no&ping=0");
  await world.fetch("/dav/calendars/calendar/lunch.ics", { method: "DELETE" });
  assert.deepEqual(Object.keys((await both.next())![1].changed.mailbox), ["CalendarEvent"]);
  await world.deliver(mail("Two"));
  assert.deepEqual(Object.keys((await both.next())![1].changed.mailbox), ["Email", "Mailbox"]);
});

test("closeafter=state ends after one event", async () => {
  const world = new World();
  const client = await open(world, "types=*&closeafter=state&ping=0");
  await world.deliver(mail("One"));
  assert.equal((await client.next())![0], "state");
  assert.equal(await client.next(), null);
});

test("a client that comes back with the last state it heard gets the new one at once", async () => {
  const world = new World();
  const types = "types=Email,CalendarEvent&closeafter=no&ping=30";
  const answer = await world.fetch(URL_OF(types));
  await world.deliver(mail("One"));
  const reader = answer.body!.getReader();
  let text = "";
  while (!text.includes("id: ")) text += new TextDecoder().decode((await reader.read()).value);
  const id = /^id: (.*)$/m.exec(text)![1];
  const same = await open(world, types, { "last-event-id": id });
  mock.timers.tick(30_000);
  assert.equal((await same.next())![0], "ping", "nothing changed since");
  await world.deliver(mail("Two"));
  const changed = async (last: string) => (await (await open(world, types, { "last-event-id": last })).next())![1].changed.mailbox;
  assert.deepEqual(await changed(id), { Email: await world.state() });
  await world.putEvent("lunch.ics", event("lunch"));
  assert.deepEqual(Object.keys(await changed(id)), ["Email", "CalendarEvent"]);
  // An id of version 2 has no calendar.
  assert.deepEqual(Object.keys(await changed(await world.state())), ["CalendarEvent"]);
});

test("a slow client gets the last state, however many it missed", async () => {
  const world = new World();
  const client = await open(world);
  for (let i = 0; i < 40; i++) await world.deliver(mail(`Mail ${i}`));
  const last = await world.state();
  let events = 0;
  for (;;) {
    const [, data] = (await client.next())!;
    events++;
    if (data.changed.mailbox.Email === last) break;
  }
  assert.ok(events < 12, `${events} events waited`);
});

test("dead streams are dropped: one that closed, one that reads nothing, and the oldest of too many", async () => {
  const world = new World();
  const { Streams } = await import("../src/push.ts");
  const streams = new Streams();
  const connect = () => streams.open(new Request(`https://mail.example.com${URL_OF()}`), { mail: "s-1", calendar: "s-0" });
  const closed = new Client(connect());
  assert.equal(streams.size, 1);
  await closed.cancel();
  assert.equal(streams.size, 0);
  const silent = connect();
  for (let i = 0; i < 8; i++) mock.timers.tick(30_000);
  assert.equal(streams.size, 1);
  mock.timers.tick(30_000);
  mock.timers.tick(30_000);
  assert.equal(streams.size, 0);
  assert.ok(silent.body);
  const first = new Client(connect());
  for (let i = 0; i < 32; i++) connect();
  assert.equal(streams.size, 32);
  assert.equal(await first.next(), null);
  assert.ok(world);
});
