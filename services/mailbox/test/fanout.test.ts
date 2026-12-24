import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { failure } from "./fakes/email.ts";
import { ADDRESS, header, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const [LINA, OMAR, ZOE] = ["lina@example.com", "omar@example.com", "zoe@example.com"];
const GUESTS = [LINA, OMAR, ZOE];
const CALENDAR = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nEND:VCALENDAR";

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

function multipart(type: string, ...parts: string[]): string {
  return `Content-Type: multipart/${type}; boundary="=_${type}"\r\n\r\n${parts.map((p) => `--=_${type}\r\n${p}\r\n`).join("")}--=_${type}--\r\n`;
}
const PLAIN = "Content-Type: text/plain; charset=utf-8\r\n\r\nInvitation: Grüße";
const HTML = "Content-Type: text/html; charset=utf-8\r\n\r\n<p>Review</p>";
const EVENT = `Content-Type: text/calendar; charset="UTF-8"; method="REQUEST"\r\n\r\n${CALENDAR}`;
const FILE = `Content-Type: application/ics; name="invite.ics"\r\nContent-Disposition: attachment; filename="invite.ics"\r\n\r\n${CALENDAR}`;
/** As crates/mime/src/build.rs writes it. */
const APP = multipart("mixed", multipart("alternative", PLAIN, EVENT), FILE);

/** A message of this mailbox with this content. */
function invitation(subject = "Review", content = APP, more: Record<string, string | null> = {}): string {
  const text = mail(subject, { From: `Ada <${ADDRESS}>`, To: GUESTS.join(", "), "MIME-Version": "1.0", ...more }, "");
  return text.replace("\r\n\r\n", `\r\n${content}`);
}

const recipients = (world: World) => world.outbox.left.map((l) => l.recipients.join());
const rows = (world: World, table: string) => world.storage.db.prepare(`SELECT * FROM ${table}`).all().length;
const to = (message: object) => ("raw" in message ? (message as { to: string }).to : "");
const inbox = (world: World) => world.emails({ inMailbox: "inbox" });
const never = () => new Promise<void>(() => {});

async function alarms(world: World): Promise<void> {
  for (let i = 0; i < 100 && (await world.runAlarm()); i++);
}

/** The time goes on, and each alarm comes when it is due. */
async function wait(world: World, time: number): Promise<void> {
  const end = Date.now() + time;
  await alarms(world);
  while (world.storage.alarm !== null && world.storage.alarm <= end) {
    mock.timers.tick(Math.max(world.storage.alarm - Date.now(), 0));
    await alarms(world);
  }
  mock.timers.tick(Math.max(end - Date.now(), 0));
}

async function settled(done: () => boolean): Promise<void> {
  for (let i = 0; i < 500 && !done(); i++) await new Promise((r) => setImmediate(r));
  assert.ok(done());
}

/** Nothing of a message is left to do, and nothing is kept for it. */
async function finished(world: World, objects: number): Promise<void> {
  assert.deepEqual([rows(world, "fanouts"), rows(world, "recipients")], [0, 0]);
  await wait(world, 2 * DAY);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, objects);
  assert.equal(world.storage.alarm, null);
}

/** The text of a notice. */
async function text(world: World, email: Json): Promise<string> {
  const raw = Buffer.from(await world.raw(email), "latin1").toString();
  return raw.slice(raw.indexOf("\r\n\r\n") + 4);
}

test("an invitation leaves as it is, once for each guest, and the answer does not wait for all of them", async () => {
  const world = new World();
  const raw = invitation("Review", APP, { Cc: OMAR, To: LINA, Bcc: `${ZOE},\r\n eve@example.com` });
  const sent = await world.send(raw, GUESTS) as Json;
  assert.ok(sent.sent);
  assert.deepEqual(recipients(world), [LINA]);
  assert.equal(world.storage.alarm, Date.now(), "the alarm goes on at once");
  await alarms(world);
  assert.deepEqual(recipients(world), GUESTS);
  for (const left of world.outbox.left) {
    assert.equal(left.raw!.slice(left.raw!.indexOf("\r\n\r\n")), Buffer.from(raw).toString("latin1").slice(raw.indexOf("\r\n\r\n")));
    assert.ok(left.raw!.includes(`To: ${LINA}\r\n`) && left.raw!.includes(`Cc: ${OMAR}\r\n`));
    assert.ok(!/bcc|zoe|eve/i.test(left.raw!));
  }
  const [copy, ...others] = await world.emails();
  assert.deepEqual([others, copy.id, copy.mailboxIds], [[], sent.sent, { sent: true }]);
  assert.equal(header(copy, "message-id"), world.outbox.left[0].id);
  await finished(world, 1);
});

test("the answer of each guest is in the thread, also after the Sent copy was deleted", async () => {
  const world = new World();
  const { sent } = await world.send(invitation(), GUESTS) as Json;
  await alarms(world);
  const answer = (n: number) => world.deliver(mail(`Accepted ${n}`, { "In-Reply-To": world.outbox.left[n].id }));
  await answer(2);
  await world.call("Email/set", { destroy: [sent] });
  await answer(1);
  await answer(0);
  assert.equal(new Set((await world.emails()).map((e) => e.threadId)).size, 1);
});

test("each form of an invitation goes, and no other message without a form for several people", async () => {
  const leaves = async (content: string) => {
    const world = new World();
    await world.send(invitation("Review", content), GUESTS);
    await alarms(world);
    return recipients(world);
  };
  for (const content of [
    multipart("alternative", PLAIN, HTML, EVENT),
    multipart("alternative", PLAIN, multipart("mixed", HTML, EVENT)),
    multipart("mixed", PLAIN, EVENT),
    multipart("mixed", PLAIN, EVENT.replace("method=", "name=\"i.ics\"; METHOD=")),
    `${EVENT}\r\n`,
  ]) assert.deepEqual(await leaves(content), GUESTS, content);
  const signature = "Content-Type: application/pgp-signature\r\n\r\nx";
  for (const content of [
    multipart("signed", multipart("alternative", PLAIN, EVENT), signature),
    multipart("signed", PLAIN, signature),
    multipart("alternative", PLAIN, EVENT.replace("; method=\"REQUEST\"", "")),
    multipart("alternative", PLAIN, EVENT.replace("REQUEST", "")),
    multipart("encrypted", signature, FILE),
  ]) assert.deepEqual(await leaves(content), [], content);
  // A calendar that is a file is a file as each other one: one message for all.
  const attached = EVENT.replace("\r\n\r\n", "\r\nContent-Disposition: attachment; filename=\"i.ics\"\r\n\r\n");
  assert.deepEqual(await leaves(multipart("mixed", PLAIN, attached)), [GUESTS.join()]);
});

test("an invitation that is not UTF-8 leaves with its own bytes to each guest", async () => {
  const world = new World();
  const raw = Buffer.from(invitation("Old", multipart("alternative", PLAIN.replace("Grüße", "Gr\u00fc\u00dfe"), EVENT)), "latin1");
  await world.send(raw, GUESTS);
  await alarms(world);
  assert.equal(world.outbox.left.length, 3);
  for (const { raw } of world.outbox.left) assert.ok(raw!.includes("Invitation: Gr\u00fc\u00dfe\r\n"));
});

test("the same message again sends nothing, while the rest waits and after it, also with a new copy", async () => {
  const world = new World();
  world.outbox.before = (m) => { if (to(m) !== LINA) throw failure("E_RATE_LIMIT_EXCEEDED"); };
  const { sent } = await world.send(invitation(), GUESTS) as Json;
  await alarms(world);
  assert.deepEqual(await world.send(invitation(), GUESTS), { sent });
  await world.call("Email/set", { destroy: [sent] });
  const again = await world.send(invitation(), GUESTS) as Json;
  assert.ok(again.sent !== sent);
  assert.deepEqual(recipients(world), [LINA]);
  world.outbox.before = () => {};
  await wait(world, 10 * MINUTE);
  assert.ok("sent" in (await world.send(invitation(), GUESTS) as Json));
  assert.deepEqual(recipients(world), GUESTS);
  assert.deepEqual((await world.emails()).map((e) => [e.id, e.mailboxIds]), [[(await world.emails({ inMailbox: "sent" }))[0].id, { sent: true }]]);
  await finished(world, 1);
});

test("the person deletes the Sent copy: the rest still goes, once, and then the bytes go too", async () => {
  const world = new World();
  world.outbox.before = (m) => { if (to(m) !== LINA) throw failure("E_EMAIL_SENDING_NOT_READY"); };
  const { sent } = await world.send(invitation(), GUESTS) as Json;
  await world.call("Email/set", { destroy: [sent] });
  await wait(world, 10 * MINUTE);
  world.checkObjects();
  world.restart();
  world.outbox.before = () => {};
  await wait(world, 60 * MINUTE);
  assert.deepEqual(recipients(world), GUESTS);
  assert.deepEqual(await world.emails(), []);
  await finished(world, 0);
});

test("a limit: the rest waits longer each time, and at once goes on when Cloudflare takes some again", async () => {
  const world = new World();
  const guests = Array.from({ length: 50 }, (_, i) => `p${i}@example.com`);
  const start = Date.now();
  const tries: number[] = [];
  let room = 1;
  world.outbox.before = () => {
    if (room-- > 0) return;
    tries.push((Date.now() - start) / MINUTE);
    throw failure("E_RATE_LIMIT_EXCEEDED");
  };
  assert.ok("sent" in (await world.send(invitation(), guests) as Json));
  await wait(world, 40 * MINUTE);
  assert.deepEqual(tries, [0, 1, 3, 7, 15, 31]);
  assert.equal(world.outbox.left.length, 1);
  // Ten each minute from here.
  room = 10;
  await wait(world, 16 * MINUTE);
  assert.equal(world.outbox.left.length, 11);
  for (let i = 0; i < 4; i++) {
    room = 10;
    await wait(world, MINUTE);
  }
  assert.deepEqual(recipients(world), guests);
  assert.deepEqual(await inbox(world), []);
  await finished(world, 1);
});

test("a limit that stays: the tries end after a day, and the person hears it once", async () => {
  const world = new World();
  let last = 0;
  world.outbox.before = (m) => {
    if (to(m) === LINA) return;
    last = Date.now();
    throw failure("E_DAILY_LIMIT_EXCEEDED");
  };
  const start = Date.now();
  await world.send(invitation(), GUESTS);
  await wait(world, DAY - 1);
  assert.deepEqual(await inbox(world), []);
  await wait(world, 10 * DAY);
  assert.equal(last - start, DAY);
  const [told, ...others] = await inbox(world);
  assert.deepEqual(others, []);
  const said = await text(world, told);
  assert.match(said, new RegExp(`did not take it for them for a day[^]*- ${OMAR}\r\n- ${ZOE}\r\n`));
  assert.ok(!said.includes(LINA));
  await finished(world, 2);
});

test("the person hears in one notice who did not get it and of whom nobody knows, and nobody gets it twice", async () => {
  const world = new World();
  const guests = [...GUESTS, "ivy@example.com", "max@example.com"];
  world.outbox.before = (m) => { if (to(m) === OMAR) throw failure("E_RECIPIENT_SUPPRESSED"); };
  world.outbox.after = (m) => { if (to(m) === ZOE) throw failure("E_INTERNAL_SERVER_ERROR"); };
  const { sent } = await world.send(invitation(), guests) as Json;
  await wait(world, 3 * DAY);
  assert.deepEqual(recipients(world), [LINA, ZOE, "ivy@example.com", "max@example.com"]);
  const [told, ...others] = await inbox(world);
  assert.deepEqual(others, []);
  assert.equal(await text(world, told), [
    'Your message "Review" may not have reached everyone.', "",
    "These people did not get it, because Cloudflare refused to send it to them. Check the addresses, or tell these people in another way:", `- ${OMAR}`, "",
    "Nobody knows if these people got it, because Cloudflare gave no clear answer. Ask them before you send it to them again:", `- ${ZOE}`, "",
    "It was sent to everyone else.", "",
    "Hyperbox does not send it to these people again by itself.", "",
  ].join("\r\n"));
  assert.equal(header(told, "from"), `"Hyperbox mailbox" <${ADDRESS}>`);
  assert.equal(header(told, "to"), `<${ADDRESS}>`);
  assert.equal(header(told, "auto-submitted"), "auto-generated");
  assert.equal(header(told, "in-reply-to"), world.outbox.left[0].id);
  assert.match(header(told, "message-id")!, /^<[0-9a-f-]{36}@example\.com>$/);
  assert.match(told.preview, /^Your message "Review" may not have reached everyone\./);
  assert.deepEqual(told.keywords, {});
  const [copy] = await world.emails({ inMailbox: "sent" });
  assert.deepEqual([copy.id, copy.threadId], [sent, told.threadId]);
  assert.ok("sent" in (await world.send(invitation(), guests) as Json));
  assert.equal(world.outbox.left.length, 4);
  await finished(world, 2);
});

test("a hostile subject stays inside the header of the notice", async () => {
  const world = new World();
  world.outbox.before = (m) => { if (to(m) !== LINA) throw failure("E_RECIPIENT_SUPPRESSED"); };
  const hostile = "a\r\nBcc: eve@example.com\r\n\r\n<b>\u{1f600}\u0000 ?= \"";
  const encoded = `=?utf-8?B?${Buffer.from(hostile + "\u{1f600}".repeat(300)).toString("base64")}?=`;
  await world.send(invitation("Review", APP, { Subject: encoded, "Message-ID": "<\u00fc@example.com>" }), GUESTS);
  await alarms(world);
  const [told] = await inbox(world);
  assert.deepEqual(told.headers.map((h: Json) => h.name), ["From", "To", "Subject", "Date", "Message-ID", "In-Reply-To", "References", "Auto-Submitted", "MIME-Version", "Content-Type", "Content-Transfer-Encoding"]);
  const raw = Buffer.from(await world.raw(told), "latin1").toString();
  const head = raw.slice(0, raw.indexOf("\r\n\r\n"));
  assert.ok(head.split("\r\n").every((line) => line.length <= 90), head);
  const words = [.../=\?utf-8\?B\?([^?]*)\?=/g[Symbol.matchAll](head)].map((m) => Buffer.from(m[1], "base64").toString()).join("");
  assert.ok(words.startsWith("Your message may not have reached everyone: a Bcc: eve@example.com <b>\u{1f600}  ?= \"\u{1f600}"), words);
  assert.ok(!words.includes("\ufffd"));
  const said = await text(world, told);
  assert.match(said, /^Your message "a Bcc: eve@example\.com <b>/);
  assert.equal([...said.slice(14, said.indexOf('" may not'))].length, 200);
});

test("a first guest that Cloudflare refuses does not stop the others, and the Sent copy has the id of the first copy", async () => {
  for (const code of ["E_RECIPIENT_SUPPRESSED", "E_RECIPIENT_NOT_ALLOWED", "E_VALIDATION_ERROR"]) {
    const world = new World();
    world.outbox.before = (m) => { if (to(m) === LINA) throw failure(code); };
    assert.ok("sent" in (await world.send(invitation(), GUESTS) as Json), code);
    await alarms(world);
    assert.deepEqual(recipients(world), [OMAR, ZOE]);
    assert.equal(header((await world.emails({ inMailbox: "sent" }))[0], "message-id"), world.outbox.left[0].id);
    assert.match(await text(world, (await inbox(world))[0]), new RegExp(`refused[^]*- ${LINA}\r\n\r\nIt was sent`));
    await finished(world, 2);
  }
});

test("nobody took it: the message is refused, with no record, and a later try sends it", async () => {
  const cases: [string, string, number][] = [
    ["E_RECIPIENT_SUPPRESSED", "invalidRecipients", 3],
    // The others would get the same end.
    ["E_SENDER_DOMAIN_NOT_CONFIGURED", "forbiddenToSend", 1],
    ["E_RATE_LIMIT_EXCEEDED", "rateLimit", 1],
  ];
  for (const [code, refused, calls] of cases) {
    const world = new World();
    let made = 0;
    world.outbox.before = () => { made++; throw failure(code); };
    assert.deepEqual(await world.send(invitation(), GUESTS), { refused }, code);
    await wait(world, MINUTE);
    assert.deepEqual([made, rows(world, "sends"), rows(world, "fanouts"), rows(world, "recipients"), await world.emails()], [calls, 0, 0, 0, []]);
    world.checkObjects();
    world.outbox.before = () => {};
    assert.ok("sent" in (await world.send(invitation(), GUESTS) as Json));
    await alarms(world);
    assert.deepEqual(recipients(world), GUESTS);
    await finished(world, 1);
  }
});

test("the first end is not known: nobody else gets it by itself, and the person's own try goes to everybody, to that one last", async () => {
  for (const time of [0, 3 * DAY]) {
    const world = new World();
    world.outbox.after = () => { throw failure("E_DELIVERY_FAILED"); };
    assert.equal(await world.send(invitation(), GUESTS), "unconfirmed");
    world.outbox.after = () => {};
    await wait(world, time);
    assert.deepEqual([recipients(world), await inbox(world)], [[LINA], []]);
    // Now with one guest less.
    assert.ok("sent" in (await world.send(invitation("Review", APP, { To: `${LINA}, ${OMAR}` }), [LINA, OMAR]) as Json));
    await alarms(world);
    assert.deepEqual(recipients(world), [LINA, OMAR, LINA]);
    assert.deepEqual((await world.emails()).map((e) => e.mailboxIds), [{ sent: true }]);
    await finished(world, 1);
  }
});

test("a try with no known end that the person sends again to one guest leaves nothing behind", async () => {
  const world = new World();
  world.outbox.after = () => { throw failure("E_DELIVERY_FAILED"); };
  await world.send(invitation(), GUESTS);
  world.outbox.after = () => {};
  assert.ok("sent" in (await world.send(invitation("Review", APP, { To: LINA }), [LINA]) as Json));
  await wait(world, 0);
  assert.deepEqual(recipients(world), [LINA, LINA]);
  await finished(world, 1);
});

test("the first send ends after two minutes with success: the rest goes, with and without another try meanwhile", async () => {
  for (const again of [false, true]) {
    const world = new World();
    const gate = Promise.withResolvers<void>();
    world.outbox.after = () => gate.promise;
    const first = world.send(invitation(), GUESTS);
    await settled(() => world.outbox.left.length === 1);
    await wait(world, 2 * MINUTE);
    assert.deepEqual(recipients(world), [LINA], "nobody knows yet that it left");
    world.outbox.after = () => {};
    if (again) {
      // The second try meets a limit, but the first one had success.
      world.outbox.before = async () => {
        gate.resolve();
        await first;
        throw failure("E_RATE_LIMIT_EXCEEDED");
      };
      assert.ok("sent" in (await world.send(invitation(), GUESTS) as Json));
      world.outbox.before = () => {};
    }
    gate.resolve();
    assert.ok("sent" in (await first as Json));
    await wait(world, 10 * MINUTE);
    assert.deepEqual(recipients(world).sort(), GUESTS);
    assert.deepEqual((await world.emails()).map((e) => e.mailboxIds), [{ sent: true }]);
    await finished(world, 1);
  }
});

test("a try that hung while the person began another one does not go on to the next guest", async () => {
  const world = new World();
  await world.emails();
  const gate = Promise.withResolvers<void>();
  world.outbox.before = async (m) => {
    world.outbox.before = () => {};
    await gate.promise;
    if (to(m) === LINA) throw failure("E_RECIPIENT_SUPPRESSED");
  };
  const first = world.send(invitation(), GUESTS);
  await settled(() => rows(world, "recipients") === 3);
  mock.timers.tick(2 * MINUTE);
  const second = Promise.withResolvers<void>();
  world.outbox.before = () => { world.outbox.before = () => {}; return second.promise; };
  const again = world.send(invitation(), GUESTS);
  await settled(() => rows(world, "emails") === 1 && world.storage.db.prepare("SELECT started FROM sends").get()!.started === Date.now());
  gate.resolve();
  assert.deepEqual(await first, { refused: "invalidRecipients" });
  assert.deepEqual(recipients(world), []);
  second.resolve();
  assert.ok("sent" in (await again as Json));
  await alarms(world);
  assert.deepEqual(recipients(world), [OMAR, ZOE, LINA]);
  await finished(world, 1);
});

test("50 guests that are refused slowly: the client has its answer after 20 seconds, and the person hears the end", async () => {
  const world = new World();
  const guests = Array.from({ length: 50 }, (_, i) => `p${i}@example.com`);
  let took = guests.length;
  world.outbox.before = () => {
    mock.timers.tick(1000);
    if (took-- > 1) throw failure("E_RECIPIENT_SUPPRESSED");
  };
  const start = Date.now();
  assert.ok("sent" in (await world.send(invitation(), guests) as Json));
  assert.equal(Date.now() - start, 20_000);
  assert.equal(world.outbox.left.length, 0);
  await wait(world, 0);
  assert.deepEqual(recipients(world), ["p49@example.com"]);
  // The copy gets the id of the first message that left, also when that was later.
  const [copy] = await world.emails({ inMailbox: "sent" });
  assert.equal(header(copy, "message-id"), world.outbox.left[0].id);
  const [told] = await inbox(world);
  assert.equal((await text(world, told)).match(/^- /gm)!.length, 49);
  assert.equal(told.threadId, copy.threadId);
  await finished(world, 2);
});

test("an alarm stops after five minutes of slow sends, and the next one goes on at once", async () => {
  const world = new World();
  const guests = Array.from({ length: 50 }, (_, i) => `p${i}@example.com`);
  world.outbox.before = () => mock.timers.tick(30_000);
  await world.send(invitation(), guests);
  assert.ok(await world.runAlarm());
  assert.equal(world.outbox.left.length, 11);
  assert.ok(world.storage.alarm! <= Date.now());
  await alarms(world);
  assert.deepEqual(recipients(world), guests);
  await finished(world, 1);
});

test("a send of the alarm that hangs is unknown after a minute, and the others go", async (t) => {
  const world = new World();
  await world.send(invitation(), GUESTS);
  world.outbox.before = (m) => (to(m) === OMAR ? never() : undefined);
  t.mock.method(globalThis, "setTimeout", (work: () => void, ms: number) => {
    assert.equal(ms, MINUTE);
    if (world.outbox.left.length === 1) setImmediate(work);
  });
  await wait(world, 10 * MINUTE);
  assert.deepEqual(recipients(world), [LINA, ZOE]);
  assert.match(await text(world, (await inbox(world))[0]), new RegExp(`Nobody knows[^]*- ${OMAR}\r\n\r\nIt was`));
});

test("R2 does not answer the alarm: the rest goes later, and the notice too", async () => {
  const world = new World();
  await world.send(invitation(), GUESTS);
  world.outbox.before = (m) => { if (to(m) === ZOE) throw failure("E_RECIPIENT_SUPPRESSED"); };
  world.bucket.before = () => { throw new Error("R2 is down"); };
  await wait(world, 5 * MINUTE);
  assert.deepEqual(recipients(world), [LINA]);
  world.bucket.before = (op) => { if (op === "put") throw new Error("R2 is down"); };
  await wait(world, 5 * MINUTE);
  assert.deepEqual([recipients(world), await inbox(world)], [[LINA, OMAR], []]);
  world.bucket.before = () => {};
  await wait(world, 60 * MINUTE);
  assert.equal((await inbox(world)).length, 1);
  assert.deepEqual(recipients(world), [LINA, OMAR]);
  await finished(world, 2);
});

test("the record of the first copy cannot be written: unconfirmed, as nobody would send to the rest", async () => {
  const world = new World();
  const { exec } = world.storage.sql;
  world.outbox.after = () => {
    world.storage.sql.exec = (query, ...args) => {
      if (query.includes("state = 'sent'")) throw new Error("the disk is full");
      return exec(query, ...args);
    };
  };
  assert.equal(await world.send(invitation(), GUESTS), "unconfirmed");
  assert.deepEqual(recipients(world), [LINA]);
});

test("each recipient is on disk as on its way before its send", async () => {
  const world = new World();
  const states = () => world.storage.db.prepare("SELECT state FROM recipients ORDER BY place").all().map((r) => r.state);
  let synced: unknown;
  world.storage.synced = () => { synced = states(); };
  const seen: unknown[] = [];
  world.outbox.before = () => void seen.push(synced);
  await world.send(invitation(), GUESTS);
  await alarms(world);
  assert.deepEqual(seen, [["sending", "waiting", "waiting"], ["sent", "sending", "waiting"], ["sent", "sent", "sending"]]);
});

test("the Durable Object stops after the first copy left: the alarm goes on, with no request", async (t) => {
  t.mock.method(globalThis, "setTimeout", () => {});
  // While the Sent copy is written the alarm is there already.
  const world = new World();
  let written = false;
  world.outbox.after = () => { world.bucket.written = () => { written = true; return never(); }; };
  void world.send(invitation(), GUESTS);
  await settled(() => written);
  world.restart();
  world.outbox.after = () => {};
  world.bucket.written = () => {};
  await wait(world, 0);
  assert.deepEqual(recipients(world), GUESTS);

  // It stops after the record and before the alarm: the one from before the send is there.
  const other = new World();
  const { storage } = other;
  const setAlarm = storage.setAlarm.bind(storage);
  let stopped = false;
  other.outbox.after = () => { storage.setAlarm = () => { stopped = true; return never(); }; };
  void other.send(invitation(), GUESTS);
  await settled(() => stopped);
  other.restart();
  other.outbox.after = () => {};
  storage.setAlarm = setAlarm;
  await wait(other, 2 * MINUTE);
  assert.deepEqual(recipients(other), GUESTS);
});

test("two alarms at the same time send to nobody twice, and one leaves the send of the other alone", async () => {
  const world = new World();
  await world.send(invitation(), GUESTS);
  const gate = Promise.withResolvers<void>();
  let waits = false;
  world.outbox.before = (m) => {
    if (to(m) !== OMAR) return undefined;
    waits = true;
    return gate.promise;
  };
  const first = world.box.alarm();
  await settled(() => waits);
  mock.timers.tick(MINUTE);
  await world.box.alarm();
  assert.deepEqual([recipients(world), await inbox(world)], [[LINA, ZOE], []]);
  gate.resolve();
  await first;
  assert.deepEqual(recipients(world), [LINA, ZOE, OMAR]);
  assert.deepEqual(await inbox(world), []);
  await finished(world, 1);
});

test("nobody can be reached in a time: the notice does not say that others got it", async () => {
  const world = new World();
  world.outbox.before = () => {
    mock.timers.tick(15_000);
    throw failure("E_RECIPIENT_SUPPRESSED");
  };
  assert.ok("sent" in (await world.send(invitation(), GUESTS) as Json));
  await alarms(world);
  const [told] = await inbox(world);
  const said = await text(world, told);
  assert.equal(said.match(/^- /gm)!.length, 3);
  assert.ok(!said.includes("everyone else"), said);
  assert.equal(header(told, "in-reply-to"), "<Review@example.com>");
  await finished(world, 2);
});

test("R2 does not answer for days: the tries end, the alarm does not run all the time, and the person hears it", async () => {
  const world = new World();
  await world.send(invitation(), GUESTS);
  let gets = 0;
  world.bucket.before = (op) => {
    if (op === "get") gets++;
    throw new Error("R2 is down");
  };
  await wait(world, 3 * DAY);
  assert.ok(gets > 5 && gets < 80, String(gets));
  world.bucket.before = () => {};
  await wait(world, DAY);
  assert.deepEqual(recipients(world), [LINA]);
  const told = await inbox(world);
  assert.equal(told.length, 1);
  assert.match(await text(world, told[0]), new RegExp(`for a day[^]*- ${OMAR}\r\n- ${ZOE}\r\n`));
  await finished(world, 2);
});

test("a guest whose server refuses the mail holds up nobody", async () => {
  const world = new World();
  const guests = [LINA, ...Array.from({ length: 13 }, (_, i) => `p${i}@bad.example.com`), OMAR, ZOE];
  world.outbox.before = (m) => { if (to(m).endsWith("@bad.example.com")) throw failure("E_DELIVERY_FAILED"); };
  await world.send(invitation(), guests);
  await wait(world, 0);
  assert.deepEqual(recipients(world), GUESTS);
  const [told] = await inbox(world);
  assert.match(await text(world, told), /^Your message[^]*\r\nNobody knows[^]*\r\n(- p\d+@bad\.example\.com\r\n){13}\r\nIt was sent to everyone else\./);
  await finished(world, 2);
});

test("a failure of Cloudflare stops a try, but each guest gets one in the day", async () => {
  const world = new World();
  const guests = [LINA, ...Array.from({ length: 48 }, (_, i) => `p${i}@bad.example.com`), OMAR];
  const start = Date.now();
  let made = 0;
  world.outbox.before = (m) => {
    if (!to(m).endsWith("@bad.example.com")) return;
    made++;
    throw failure("E_INTERNAL_SERVER_ERROR");
  };
  await world.send(invitation(), guests);
  await wait(world, 60 * MINUTE);
  assert.ok(made > 5 && made < 8, String(made));
  await wait(world, start + DAY - Date.now());
  assert.deepEqual(recipients(world), [LINA, OMAR]);
  assert.ok(!(await text(world, (await inbox(world))[0])).includes("for a day"));
  await finished(world, 2);
});

test("a first guest that never has a known end does not keep the invitation from the others", async () => {
  const world = new World();
  const tried: string[] = [];
  world.outbox.before = (m) => {
    tried.push(to(m));
    if (to(m) === LINA) throw failure("E_DELIVERY_FAILED");
  };
  assert.equal(await world.send(invitation(), GUESTS), "unconfirmed");
  await wait(world, 3 * DAY);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 1, "the bytes to send do not stay, only the draft");
  // A limit refuses the next try: the one after it still begins with the others.
  world.outbox.before = () => { throw failure("E_RATE_LIMIT_EXCEEDED"); };
  assert.deepEqual(await world.send(invitation(), GUESTS), { refused: "rateLimit" });
  world.outbox.before = (m) => {
    tried.push(to(m));
    if (to(m) === LINA) throw failure("E_DELIVERY_FAILED");
  };
  assert.ok("sent" in (await world.send(invitation(), [LINA.toUpperCase(), OMAR, ZOE]) as Json));
  assert.deepEqual(tried, [LINA, OMAR]);
  world.outbox.before = (m) => { if (to(m) === LINA.toUpperCase()) throw failure("E_DELIVERY_FAILED"); };
  await alarms(world);
  assert.deepEqual(recipients(world), [OMAR, ZOE]);
  assert.match(await text(world, (await inbox(world))[0]), /Nobody knows[^]*- LINA@EXAMPLE\.COM\r\n\r\nIt was/);
  await finished(world, 2);
});

test("each new try of the person begins with a guest that had none", async () => {
  const world = new World();
  const tried: string[] = [];
  world.outbox.before = (m) => {
    tried.push(to(m));
    throw failure("E_INTERNAL_SERVER_ERROR");
  };
  for (let i = 0; i < 5; i++) {
    assert.equal(await world.send(invitation(), GUESTS), "unconfirmed");
    mock.timers.tick(MINUTE);
  }
  assert.deepEqual(tried, [...GUESTS, LINA, OMAR]);
});

const cancellation = (more: Record<string, string | null> = {}) => invitation("Cancelled", APP.replaceAll("REQUEST", "CANCEL"), more);
const isReview = (message: object) => String((message as { raw?: unknown }).raw).includes("Subject: Review");
/** Who got what, in order. */
const got = (world: World) => world.outbox.left.map((l) => `${/^Subject: (.*)\r$/m.exec(l.raw!)![1]} ${l.recipients.join()}`);

test("a cancellation goes to nobody before the invitation that still waits for them", async () => {
  // The next try is that of the cancellation, or that of the invitation.
  for (const limited of [0, 15.5 * MINUTE]) {
    const world = new World();
    world.outbox.before = (m) => { if (isReview(m) && to(m) !== LINA) throw failure("E_DAILY_LIMIT_EXCEEDED"); };
    await world.send(invitation(), GUESTS);
    await wait(world, 40 * MINUTE);
    // Lina has the invitation, so she gets the cancellation.
    assert.ok("sent" in (await world.send(cancellation(), GUESTS) as Json));
    await wait(world, limited);
    assert.deepEqual(got(world), [`Review ${LINA}`, `Cancelled ${LINA}`]);
    world.outbox.before = () => {};
    await wait(world, 25 * MINUTE);
    for (const guest of GUESTS) assert.deepEqual(got(world).filter((g) => g.endsWith(guest)), [`Review ${guest}`, `Cancelled ${guest}`]);
    assert.equal(world.outbox.left.length, 6);
    assert.deepEqual(await inbox(world), []);
    await finished(world, 2);
  }
});

test("the first guest of a cancellation still waits for the invitation: it is refused for now", async () => {
  for (const [code, refused] of [["E_RATE_LIMIT_EXCEEDED", "rateLimit"], ["E_INTERNAL_SERVER_ERROR", "serverFail"]]) {
    const world = new World();
    await world.send(invitation(), GUESTS);
    mock.timers.tick(1000);
    world.outbox.before = (m) => { if (isReview(m)) throw failure(code); };
    const cancel = () => world.send(cancellation(), [OMAR, ZOE]);
    assert.deepEqual(await cancel(), { refused });
    assert.deepEqual([got(world), rows(world, "sends")], [[`Review ${LINA}`], 1]);
    world.outbox.before = () => {};
    assert.ok("sent" in (await cancel() as Json));
    // With no known end the invitation does not go to Omar again.
    assert.deepEqual(got(world).slice(1), [...(refused === "rateLimit" ? [`Review ${OMAR}`] : []), `Cancelled ${OMAR}`]);
  }
});

test("many slow invitations before a cancellation: the client has its answer in time", async () => {
  const world = new World();
  world.outbox.before = (m) => { if (to(m) !== LINA) throw failure("E_RATE_LIMIT_EXCEEDED"); };
  for (const subject of ["One", "Two", "Three"]) {
    await world.send(invitation(subject), GUESTS);
    mock.timers.tick(1000);
  }
  world.outbox.before = () => mock.timers.tick(15_000);
  const cancel = () => world.send(cancellation({ To: OMAR }), [OMAR]);
  assert.deepEqual(await cancel(), { refused: "serverFail" });
  assert.deepEqual(got(world).slice(3), [`One ${OMAR}`, `Two ${OMAR}`]);
  assert.ok("sent" in (await cancel() as Json));
  assert.deepEqual(got(world).slice(5), [`Three ${OMAR}`, `Cancelled ${OMAR}`]);
});

test("a cancellation to one guest: the invitation goes to them first, or neither goes", async () => {
  const world = new World();
  world.outbox.before = (m) => { if (to(m) !== LINA) throw failure("E_RATE_LIMIT_EXCEEDED"); };
  await world.send(invitation(), GUESTS);
  await alarms(world);
  mock.timers.tick(MINUTE / 2);
  const cancel = () => world.send(cancellation({ To: OMAR }), [OMAR.toUpperCase()]);
  assert.deepEqual(await cancel(), { refused: "rateLimit" });
  assert.equal(rows(world, "sends"), 1);
  // Other mail does not wait for an invitation.
  world.outbox.before = () => {};
  assert.ok("sent" in (await world.send(mail("Hello", { From: ADDRESS, To: OMAR }), [OMAR]) as Json));
  assert.deepEqual(got(world), [`Review ${LINA}`, `Hello ${OMAR}`]);
  assert.ok("sent" in (await cancel() as Json));
  assert.deepEqual(got(world).slice(2), [`Review ${OMAR}`, `Cancelled ${OMAR.toUpperCase()}`]);
  // The limit is over, so the others do not wait for the time of the next try.
  await wait(world, 0);
  assert.deepEqual(got(world).slice(4), [`Review ${ZOE}`]);
  await finished(world, 3);
});

test("a cancellation while the invitation is on its way, or cannot be read, is refused for now", async () => {
  const world = new World();
  await world.send(invitation(), GUESTS);
  const gate = Promise.withResolvers<void>();
  let waits = false;
  world.outbox.before = () => { waits = true; return gate.promise; };
  const alarm = world.runAlarm();
  await settled(() => waits);
  mock.timers.tick(1000);
  const cancel = () => world.send(cancellation({ To: OMAR }), [OMAR]);
  assert.deepEqual(await cancel(), { refused: "serverFail" });
  gate.resolve();
  await alarm;
  assert.ok("sent" in (await cancel() as Json));
  assert.deepEqual(got(world), [`Review ${LINA}`, `Review ${OMAR}`, `Review ${ZOE}`, `Cancelled ${OMAR}`]);

  const other = new World();
  await other.send(invitation(), GUESTS);
  mock.timers.tick(1000);
  let gets = 0;
  // The import and the submission read the cancellation before the invitation is read.
  other.bucket.before = (op) => { if (op === "get" && ++gets === 3) throw new Error("R2 is down"); };
  assert.deepEqual(await other.send(cancellation({ To: OMAR }), [OMAR]), { refused: "serverFail" });
  assert.equal(gets, 3);
  assert.deepEqual([rows(other, "sends"), other.outbox.left.length], [1, 1]);
});

test("an invitation that nobody is known to have holds up no cancellation", async () => {
  const world = new World();
  world.outbox.before = () => { throw failure("E_INTERNAL_SERVER_ERROR"); };
  assert.equal(await world.send(invitation(), GUESTS), "unconfirmed");
  world.outbox.before = () => {};
  mock.timers.tick(MINUTE);
  assert.ok("sent" in (await world.send(cancellation(), GUESTS) as Json));
  await alarms(world);
  assert.deepEqual(got(world), GUESTS.map((g) => `Cancelled ${g}`));
});

/** Each call that a stop of the Durable Object can fall between. */
function cutAt(world: World, wanted: number, cut: () => void): void {
  let step = 0;
  const here = () => {
    if (++step !== wanted) return undefined;
    cut();
    return never();
  };
  world.storage.synced = here;
  world.outbox.before = async (m) => {
    await here();
    if (to(m) === ZOE) throw failure("E_RECIPIENT_SUPPRESSED");
  };
  world.outbox.after = here;
  world.bucket.before = here;
  world.bucket.written = here;
  const { storage } = world;
  const setAlarm = storage.setAlarm.bind(storage);
  storage.setAlarm = async (at) => {
    await here();
    await setAlarm(at);
  };
}

test("the Durable Object stops at any step: nobody is lost, nobody gets it twice by itself, and there is one notice", async (t) => {
  // A request that ended with its Durable Object waits for nothing.
  t.mock.method(globalThis, "setTimeout", () => {});
  const guests = [LINA, OMAR, ZOE, "ivy@example.com"];
  let steps = 0;
  for (let step = 1, cut = true; cut; step++) {
    const world = new World();
    cut = false;
    let inAlarm = false;
    const stopped = Promise.withResolvers<void>();
    cutAt(world, step, () => {
      cut = true;
      stopped.resolve();
    });
    const restart = () => {
      cutAt(world, -1, () => {});
      world.restart();
      // The runtime fires an alarm that did not end again.
      if (inAlarm && cut) world.storage.alarm = Date.now();
    };
    let result: unknown;
    const sending = world.send(invitation(), guests).then((r) => { result = r; });
    await Promise.race([sending, stopped.promise]);
    if (cut) restart();
    const leftFirst = world.outbox.left.length;
    if (!cut) {
      inAlarm = true;
      await Promise.race([wait(world, 2 * DAY), stopped.promise]);
      restart();
    }
    if (!result) {
      // The client heard nothing, and the person tries again after a time.
      await wait(world, 3 * MINUTE);
      assert.ok("sent" in Object(await world.send(invitation(), guests)), `step ${step}`);
    }
    await wait(world, 2 * DAY);
    const got = recipients(world);
    const told = await inbox(world);
    const said = told.length > 0 ? await text(world, told[0]) : "";
    assert.equal(told.length, 1, `step ${step}`);
    assert.ok(said.includes(ZOE));
    for (const guest of guests) {
      const copies = got.filter((g) => g === guest).length;
      const known = !said.includes(guest);
      if (known) assert.ok(copies === 1 || (guest === LINA && !result && leftFirst === 1 && copies === 2), `step ${step}: ${guest} ${got}`);
      else assert.ok(copies <= 1, `step ${step}: ${guest} ${got}`);
    }
    assert.deepEqual((await world.emails({ inMailbox: "sent" })).length, 1, `step ${step}`);
    assert.deepEqual([rows(world, "fanouts"), rows(world, "recipients")], [0, 0], `step ${step}`);
    world.checkObjects();
    assert.equal(world.bucket.objects.size, 2, `step ${step}`);
    steps = step;
  }
  assert.ok(steps > 25, String(steps));
});
