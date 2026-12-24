import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { failure } from "./fakes/email.ts";
import { ADDRESS, header, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

const MINUTE = 60_000;
const LINA = "lina@example.com";

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

/** A message of this mailbox. */
function own(subject: string, more: Record<string, string | null> = {}, body?: string): string {
  return mail(subject, { From: `Ada <${ADDRESS}>`, To: "Lina <lina@example.com>", ...more }, body);
}

async function alarms(world: World): Promise<void> {
  for (let i = 0; i < 50 && (await world.runAlarm()); i++);
}

/** The Emails of each folder that has some, by subject. */
async function folders(world: World): Promise<Record<string, string[]>> {
  const out: Record<string, string[]> = {};
  for (const email of await world.emails()) for (const id of Object.keys(email.mailboxIds)) (out[id] ??= []).push(header(email, "subject")!);
  return out;
}

const records = (world: World) => world.storage.db.prepare("SELECT message_id, state FROM sends").all().map((r) => ({ ...r }));

/** A call to Email Sending that does not end. */
const never = () => new Promise<void>(() => {});

/** Lets every step that can run do so, for a request that hangs. */
async function settled(done: () => boolean): Promise<void> {
  for (let i = 0; i < 200 && !done(); i++) await new Promise((r) => setImmediate(r));
  assert.ok(done());
}

test("one recipient: the message leaves byte for byte without its Bcc, and the Sent copy has the id it left with", async () => {
  const world = new World();
  const body = "Grüße\r\n\r\n.\r\nFrom here on\r\n";
  const bytes = Buffer.from(own("Lunch", { "User-Agent": "Hyperbox", Bcc: "omar@example.com,\r\n eve@example.com", "In-Reply-To": "<q@example.com>" }, body));
  const sent = await world.send(bytes, [LINA]);
  const [left] = world.outbox.left;
  assert.equal(world.outbox.left.length, 1);
  assert.deepEqual(left.recipients, [LINA]);
  assert.equal(left.raw!.slice(left.raw!.indexOf("\r\n\r\n") + 4), Buffer.from(`${body}\r\n`).toString("latin1"));
  assert.ok(!/bcc|omar|eve/i.test(left.raw!));
  assert.ok(left.raw!.includes("User-Agent: Hyperbox\r\nIn-Reply-To: <q@example.com>\r\n"));

  const [copy] = await world.emails();
  assert.deepEqual(sent, { sent: copy.id });
  assert.deepEqual([copy.mailboxIds, copy.keywords], [{ sent: true }, { $seen: true }]);
  assert.equal(header(copy, "message-id"), left.id);
  // Only that field is another one, and the Bcc is still there for the person.
  const stored = await world.raw(copy);
  assert.equal(stored, bytes.toString("latin1").replace("<Lunch@example.com>", left.id));
  assert.equal(copy.size, stored.length);
  assert.deepEqual(records(world), [{ message_id: "<Lunch@example.com>", state: "sent" }]);
  await alarms(world);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 1);
});

test("a message that is not UTF-8 leaves with its own bytes", async () => {
  const world = new World();
  const bytes = Buffer.from(own("Old", { "Content-Type": "text/plain; charset=iso-8859-1" }, "Gr\u00fc\u00dfe"), "latin1");
  await world.send(bytes, [LINA]);
  assert.ok(world.outbox.left[0].raw!.endsWith("\r\n\r\nGr\u00fc\u00dfe\r\n"));
});

test("an answer to the sent message is in its thread, whichever id it names", async () => {
  const world = new World();
  await world.send(own("Lunch"), [LINA]);
  await world.deliver(mail("Re: Lunch", { "In-Reply-To": world.outbox.left[0].id }));
  await world.deliver(mail("Re: Lunch 2", { "In-Reply-To": "<Lunch@example.com>" }));
  assert.equal(new Set((await world.emails()).map((e) => e.threadId)).size, 1);
});

test("the record is on disk before the call, and the draft is not in Sent before the end", async () => {
  const world = new World();
  let synced: unknown;
  world.storage.synced = () => { synced = records(world); };
  world.outbox.before = async () => {
    assert.deepEqual(synced, [{ message_id: "<Lunch@example.com>", state: "sending" }]);
    assert.deepEqual(await folders(world), { drafts: ["Lunch"] });
  };
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
});

test("a message that was sent is never sent again: the same Email is the answer, also with other bytes", async () => {
  const world = new World();
  const first = await world.send(own("Lunch"), [LINA]);
  await world.call("Email/set", { update: { [(first as Json).sent]: { mailboxIds: { archive: true } } } });
  mock.timers.tick(30 * 24 * 60 * MINUTE);
  world.restart();
  assert.deepEqual(await world.send(own("Lunch", { Date: "Thu, 21 Jan 2027 09:00:00 +0000" }), [LINA]), first);
  assert.equal(world.outbox.left.length, 1);
  // The person moved the copy: it stays there.
  assert.deepEqual(await folders(world), { archive: ["Lunch"] });
  mock.timers.tick(25 * 60 * MINUTE);
  await alarms(world);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 1);
});

test("a repeated submission of a copy that is refused for another reason does not destroy the copy", async () => {
  const world = new World();
  const first = await world.send(own("Lunch"), [LINA]);
  assert.deepEqual(await world.send(own("Lunch"), [LINA], { identityId: "nobody" }), first);
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
});

test("the copy was deleted since: a repeated submission sends nothing and the new copy goes to Sent", async () => {
  const world = new World();
  const { sent } = await world.send(own("Lunch"), [LINA]) as Json;
  await world.call("Email/set", { destroy: [sent] });
  const again = await world.send(own("Lunch"), [LINA]) as Json;
  assert.ok(again.sent && again.sent !== sent);
  assert.equal(world.outbox.left.length, 1);
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
  mock.timers.tick(MINUTE);
  await alarms(world);
  assert.equal(header((await world.emails())[0], "message-id"), world.outbox.left[0].id);
  world.checkObjects();
});

test("two mails with their own ids both leave", async () => {
  const world = new World();
  await world.send(own("One"), [LINA]);
  await world.send(own("Two"), [LINA]);
  assert.equal(world.outbox.left.length, 2);
});

test("a submission while the first one is on its way is unconfirmed, sends nothing and leaves no second copy", async () => {
  const world = new World();
  const gate = Promise.withResolvers<void>();
  world.outbox.after = () => gate.promise;
  const first = world.send(own("Lunch"), [LINA]);
  await settled(() => world.outbox.left.length === 1);
  assert.equal(await world.send(own("Lunch"), [LINA]), "unconfirmed");
  assert.deepEqual(await folders(world), { drafts: ["Lunch"] });
  gate.resolve();
  assert.ok("sent" in (await first as Json));
  assert.equal(world.outbox.left.length, 1);
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
});

test("two submissions at the same moment send once and leave one copy", async () => {
  const world = new World();
  // Both imports read R2 before either is an Email, so there are two drafts.
  const both = Promise.withResolvers<void>();
  let reads = 0;
  world.bucket.before = async (op) => {
    if (op !== "get" || ++reads > 4) return;
    if (reads === 2 || reads === 4) {
      const { resolve } = both;
      await new Promise((r) => setImmediate(r));
      resolve();
    } else await both.promise;
  };
  const results = await Promise.all([world.send(own("Lunch"), [LINA]), world.send(own("Lunch"), [LINA])]);
  assert.equal(world.outbox.left.length, 1);
  assert.ok(results.some((r) => r !== "unconfirmed" && "sent" in r), JSON.stringify(results));
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
});

test("the Durable Object stops between the send and its record: unconfirmed, then the person's own try sends", async () => {
  const world = new World();
  world.outbox.after = never;
  void world.send(own("Lunch"), [LINA]);
  await settled(() => world.outbox.left.length === 1);
  world.restart();
  world.outbox.after = () => {};
  // The call can still be on its way.
  mock.timers.tick(MINUTE);
  assert.equal(await world.send(own("Lunch"), [LINA]), "unconfirmed");
  assert.equal(world.outbox.left.length, 1);
  mock.timers.tick(MINUTE);
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
  assert.equal(world.outbox.left.length, 2);
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
  assert.equal(await world.send(own("Lunch"), [LINA]).then((r) => (r as Json).sent), (await world.emails())[0].id);
  assert.equal(world.outbox.left.length, 2);
});

test("an answer that proves nothing is unconfirmed, also when it comes after the message left", async () => {
  for (const code of ["E_INTERNAL_SERVER_ERROR", "E_DELIVERY_FAILED", "E_SOMETHING_NEW", "toString", undefined]) {
    const world = new World();
    world.outbox.after = () => { throw code === undefined ? new Error("Network connection lost.") : failure(code); };
    assert.equal(await world.send(own("Lunch"), [LINA]), "unconfirmed", code);
    // What may have left stays where the person can see it.
    assert.deepEqual(await folders(world), { drafts: ["Lunch"] });
    world.outbox.after = () => {};
    assert.ok("sent" in (await world.send(own("Lunch", {}, "Edited."), [LINA]) as Json));
    assert.ok(world.outbox.left[1].raw!.endsWith("\r\n\r\nEdited.\r\n"), "the new try has its own bytes");
    assert.deepEqual(await folders(world), { sent: ["Lunch"] }, "the first draft is the same message");
  }
});

test("a try with no known end that the person filed is no draft: the next try leaves it", async () => {
  const world = new World();
  world.outbox.after = () => { throw failure("E_INTERNAL_SERVER_ERROR"); };
  await world.send(own("Lunch"), [LINA]);
  await world.call("Email/set", { update: { m1: { mailboxIds: { archive: true }, "keywords/$draft": null } } });
  world.outbox.after = () => {};
  await world.send(own("Lunch"), [LINA]);
  assert.deepEqual(await folders(world), { sent: ["Lunch"], archive: ["Lunch"] });
});

test("a slow first try that ends after the second one began: the message is sent, and no try sends it again", async () => {
  const world = new World();
  const gate = Promise.withResolvers<void>();
  world.outbox.after = () => gate.promise;
  const first = world.send(own("Lunch"), [LINA]);
  await settled(() => world.outbox.left.length === 1);
  mock.timers.tick(2 * MINUTE);
  world.outbox.before = async () => {
    gate.resolve();
    await first;
    throw failure("E_RATE_LIMIT_EXCEEDED");
  };
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { refused: "rateLimit" });
  assert.ok("sent" in (await first as Json));
  world.outbox.before = () => {};
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
  assert.equal(world.outbox.left.length, 1);
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
});

test("each refusal of Cloudflare has its kind, leaves no copy and no record, and a later try sends", async () => {
  const kinds: Record<string, string[]> = {
    invalidEmail: [
      "E_VALIDATION_ERROR", "E_FIELD_MISSING", "E_TOO_MANY_ATTACHMENTS", "E_HEADER_NOT_ALLOWED", "E_HEADER_USE_API_FIELD", "E_HEADER_VALUE_INVALID",
      "E_HEADER_VALUE_TOO_LONG", "E_HEADER_NAME_INVALID", "E_HEADERS_TOO_LARGE", "E_HEADERS_TOO_MANY",
    ],
    tooManyRecipients: ["E_TOO_MANY_RECIPIENTS"],
    tooLarge: ["E_CONTENT_TOO_LARGE"],
    forbiddenFrom: ["E_SENDER_NOT_VERIFIED"],
    forbiddenToSend: ["E_SENDER_DOMAIN_NOT_AVAILABLE", "E_SENDER_DOMAIN_NOT_CONFIGURED", "E_ACCOUNT_SUSPENDED", "E_RECIPIENT_NOT_ALLOWED", "E_RECIPIENT_PLAN_RESTRICTED"],
    invalidRecipients: ["E_RECIPIENT_SUPPRESSED"],
    rateLimit: ["E_EMAIL_SENDING_NOT_READY", "E_RATE_LIMIT_EXCEEDED", "E_DAILY_LIMIT_EXCEEDED"],
  };
  for (const [kind, codes] of Object.entries(kinds)) {
    for (const code of codes) {
      const world = new World();
      world.outbox.before = () => { throw failure(code); };
      assert.deepEqual(await world.send(own("Lunch"), [LINA]), { refused: kind }, code);
      assert.deepEqual([await folders(world), records(world)], [{}, []]);
      world.outbox.before = () => {};
      assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
      assert.equal(world.outbox.left.length, 1);
    }
  }
  const world = new World();
  world.outbox.before = () => { throw new TypeError("Incorrect type"); };
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { refused: "invalidEmail" });
});

test("a refusal names Cloudflare's code and not its text, which can hold an address", async () => {
  const world = new World();
  const emailId = await world.import(own("Lunch"), "drafts", { keywords: { $draft: true } });
  world.outbox.before = () => { throw failure("E_RECIPIENT_SUPPRESSED"); };
  const create = { s: { emailId, identityId: "me", envelope: { mailFrom: { email: ADDRESS }, rcptTo: [{ email: LINA }] } } };
  const { notCreated } = await world.call("EmailSubmission/set", { create });
  assert.deepEqual(notCreated.s, { type: "invalidRecipients", description: "Cloudflare refused the message (E_RECIPIENT_SUPPRESSED)." });
});

test("the message cannot be read before the send: nothing left, and the client tries again", async () => {
  const world = new World();
  let gets = 0;
  world.bucket.before = (op) => { if (op === "get" && ++gets === 2) throw new Error("R2 is down"); };
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { refused: "serverFail" });
  assert.deepEqual([world.outbox.left.length, records(world)], [0, []]);
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
});

test("the Sent copy cannot be written: the answer is sent, and the alarm gives the copy its id later", async () => {
  const world = new World();
  world.outbox.after = () => { world.bucket.before = (op) => { if (op === "put") throw new Error("R2 is down"); }; };
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
  assert.deepEqual(await folders(world), { sent: ["Lunch"] });
  assert.equal(header((await world.emails())[0], "message-id"), "<Lunch@example.com>");
  mock.timers.tick(MINUTE);
  await alarms(world);
  world.bucket.before = () => {};
  // The client has the old header, and never reads the header of one Email again: it gets a new one.
  const [old] = await world.emails();
  await world.call("Email/set", { update: { [old.id]: { "mailboxIds/archive": true, "keywords/$flagged": true } } });
  const before = await world.state();
  for (let i = 0; i < 3; i++) {
    mock.timers.tick(2 * MINUTE);
    await alarms(world);
  }
  const [copy, ...others] = await world.emails();
  assert.deepEqual(others, []);
  assert.equal(header(copy, "message-id"), world.outbox.left[0].id);
  const { created, updated, destroyed } = await world.call("Email/changes", { sinceState: before });
  assert.deepEqual([created, updated, destroyed], [[copy.id], [], [old.id]]);
  assert.deepEqual([copy.mailboxIds, copy.keywords, copy.threadId, copy.receivedAt], [{ sent: true, archive: true }, { $seen: true, $flagged: true }, old.threadId, old.receivedAt]);
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { sent: copy.id }, "it is still the copy of that message");
  assert.equal(world.outbox.left.length, 1);
  assert.equal(await world.raw(copy), own("Lunch").replace("<Lunch@example.com>", world.outbox.left[0].id));
  mock.timers.tick(25 * 60 * MINUTE);
  await alarms(world);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 1);
});

test("the runtime stops the Durable Object while it reads one Sent copy: the next alarm begins with the others", async () => {
  const world = new World();
  world.outbox.after = () => { world.bucket.before = (op) => { if (op === "put") throw new Error("R2 is down"); }; };
  for (const subject of ["Poison", "Lunch"]) {
    world.bucket.before = () => {};
    await world.send(own(subject), [LINA]);
    mock.timers.tick(1000);
  }
  const poison = `mail/${(await world.emails()).find((e) => header(e, "subject") === "Poison")!.blobId}`;
  let reads = 0;
  world.bucket.before = (op, key) => (op === "get" && key === poison && ++reads > 0 ? never() : undefined);
  mock.timers.tick(MINUTE);
  void world.runAlarm();
  await settled(() => reads === 1);
  world.restart();
  // The runtime fires an alarm that did not end again.
  void world.box.alarm();
  for (let i = 0; i < 50; i++) await new Promise((r) => setImmediate(r));
  const ids = (await world.emails()).map((e) => [header(e, "subject"), header(e, "message-id")]);
  assert.deepEqual([reads, Object.fromEntries(ids)], [1, { Poison: "<Poison@example.com>", Lunch: world.outbox.left[1].id }]);
});

test("another device reads the draft while it is on its way: it gets the Sent copy as a new Email", async () => {
  const world = new World();
  let [state, read] = ["", {} as Json];
  world.outbox.after = async () => {
    [read] = await world.emails();
    state = await world.state();
  };
  const sent = await world.send(own("Lunch"), [LINA]);
  assert.equal(header(read, "message-id"), "<Lunch@example.com>");
  const [copy, ...others] = await world.emails();
  // The sender hears of the Email that is there, not of the one that it imported.
  assert.deepEqual(sent, { sent: copy.id });
  assert.deepEqual([others, header(copy, "message-id"), copy.mailboxIds], [[], world.outbox.left[0].id, { sent: true }]);
  const { created, updated, destroyed } = await world.call("Email/changes", { sinceState: state });
  assert.deepEqual([created, updated, destroyed], [[copy.id], [], [read.id]]);
  await alarms(world);
  world.checkObjects();
});

test("the answers of a send name the copy as it is after it, also in createdIds", async () => {
  for (const read of [false, true]) {
    const world = new World();
    if (read) world.outbox.after = async () => void (await world.emails());
    const blobId = await world.upload(own("Lunch"));
    const answer = await world.request(
      [
        ["Email/import", { accountId: "mailbox", emails: { m: { blobId, mailboxIds: { drafts: true }, keywords: { $draft: true } } } }, "c0"],
        ["EmailSubmission/set", { accountId: "mailbox", create: { s: { emailId: "#m", identityId: "me", envelope: { mailFrom: { email: ADDRESS }, rcptTo: [{ email: LINA }] } } } }, "c1"],
      ],
      { createdIds: {} },
    );
    const [copy] = await world.emails();
    const { id, blobId: blob, size } = answer.methodResponses[0][1].created.m;
    assert.deepEqual([id, blob, size, answer.createdIds.m], [copy.id, copy.blobId, copy.size, copy.id]);
    assert.deepEqual([copy.id === "m1", blob === blobId], [!read, false]);
  }
});

test("the Durable Object's storage fails after the message left: the answer is still that it was sent", async () => {
  // Each time that the end of a send reaches one of these, until there is no such time.
  for (const failing of [/^UPDATE sends SET state = 'sent'/, /^SELECT message_id AS messageId/, /^SELECT e\.num/]) {
    for (let nth = 1, failed = true; failed; nth++) {
      const world = new World();
      const { sql } = world.storage;
      const exec = sql.exec.bind(sql);
      let left = nth;
      world.outbox.after = () => {
        sql.exec = ((query: string, ...args: never[]) => {
          if (failing.test(query.trim()) && --left === 0) throw new Error("disk I/O error");
          return exec(query, ...args);
        }) as typeof sql.exec;
      };
      assert.ok("sent" in Object(await world.send(own("Lunch"), [LINA])), `${failing}, ${nth}`);
      failed = left <= 0;
      assert.ok(failed || nth > 1, String(failing));
    }
  }
});

test("another device that reads only the flags has nothing old: the Email stays the same", async () => {
  const world = new World();
  world.outbox.after = async () => {
    await world.call("Email/get", { ids: ["m1"], properties: ["id", "mailboxIds", "keywords"] });
  };
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { sent: "m1" });
  assert.deepEqual((await world.emails()).map((e) => e.id), ["m1"]);
});

test("a draft that was imported in an earlier request has a blob that its client knows: the copy is a new Email", async () => {
  const world = new World();
  const emailId = await world.import(own("Lunch"), "drafts", { keywords: { $draft: true } });
  const create = { s: { emailId, identityId: "me", envelope: { mailFrom: { email: ADDRESS }, rcptTo: [{ email: LINA }] } } };
  assert.ok((await world.call("EmailSubmission/set", { create })).created.s);
  const [copy, ...others] = await world.emails();
  assert.deepEqual([others, copy.id === emailId, header(copy, "message-id")], [[], false, world.outbox.left[0].id]);
});

test("the Durable Object stops after the new bytes of the copy are in R2: their object is not forgotten", async (t) => {
  // The request ends with its Durable Object, so nothing waits for its answer.
  t.mock.method(globalThis, "setTimeout", () => {});
  const world = new World();
  let written = false;
  world.outbox.after = () => {
    world.bucket.written = () => {
      written = true;
      return never();
    };
  };
  void world.send(own("Lunch"), [LINA]);
  await settled(() => written);
  world.restart();
  world.bucket.written = () => {};
  assert.equal(world.bucket.objects.size, 2);
  world.checkObjects();
  mock.timers.tick(2 * MINUTE);
  await alarms(world);
  mock.timers.tick(25 * 60 * MINUTE);
  await alarms(world);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 1);
  assert.equal(header((await world.emails())[0], "message-id"), world.outbox.left[0].id);
});

test("the Durable Object stops between the import and the send: the next try takes the first draft away", async () => {
  const world = new World();
  let gets = 0;
  world.bucket.before = (op) => (op === "get" && ++gets === 2 ? never() : undefined);
  void world.send(own("Lunch"), [LINA]);
  await settled(() => gets === 2);
  world.restart();
  assert.deepEqual([await folders(world), records(world)], [{ drafts: ["Lunch"] }, []]);
  await world.import(own("Other"), "drafts", { keywords: { $draft: true } });
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
  assert.equal(world.outbox.left.length, 1);
  assert.deepEqual(await folders(world), { sent: ["Lunch"], drafts: ["Other"] });
});

test("the draft is destroyed while the message is read for the send: nothing leaves", async () => {
  const world = new World();
  let gets = 0;
  world.bucket.before = async (op) => {
    if (op === "get" && ++gets === 2) await world.call("Email/set", { destroy: ["m1"] });
  };
  assert.deepEqual(await world.send(own("Lunch"), [LINA]), { refused: "invalidProperties" });
  assert.deepEqual([world.outbox.left.length, records(world)], [0, []]);
});

test("R2 hangs after the send and then fails: the answer waits 10 seconds and no more", async (t) => {
  const world = new World();
  const gate = Promise.withResolvers<void>();
  world.outbox.after = () => {
    world.bucket.before = () => gate.promise;
    t.mock.method(globalThis, "setTimeout", (work: () => void, ms: number) => (assert.equal(ms, 10_000), setImmediate(work)));
  };
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
  // An error that nobody waits for would end the process.
  gate.reject(new Error("R2 is down"));
  await new Promise((done) => setImmediate(done));
});

test("the record cannot be written after the send: the answer is still sent", async () => {
  const world = new World();
  const exec = world.storage.sql.exec;
  world.outbox.after = () => {
    world.storage.sql.exec = (query, ...args) => {
      if (query.includes("state = 'sent'")) throw new Error("the disk is full");
      return exec(query, ...args);
    };
  };
  assert.ok("sent" in (await world.send(own("Lunch"), [LINA]) as Json));
});

test("the person deletes the copy while its new bytes are on their way: it stays deleted", async () => {
  const world = new World();
  world.outbox.after = () => {
    world.bucket.written = async () => {
      world.bucket.written = () => {};
      await world.call("Email/set", { destroy: ["m1"] });
    };
  };
  await world.send(own("Lunch"), [LINA]);
  assert.deepEqual(await world.subjects(), []);
  mock.timers.tick(2 * MINUTE);
  await alarms(world);
  world.checkObjects();
  assert.equal(world.bucket.objects.size, 0);
  assert.equal(world.storage.alarm, null, "no work is left");
});

test("only this mailbox sends: From, Sender and the envelope are its address, and the identity is its own", async () => {
  const world = new World();
  const { list, notFound } = await world.call("Identity/get", { ids: ["me", "you"] });
  assert.deepEqual([list.map((i: Json) => [i.id, i.email]), notFound], [[["me", ADDRESS]], ["you"]]);
  const refusals: [string, Record<string, string | null>, Json][] = [
    ["forbiddenFrom", { From: "Eve <eve@example.com>" }, {}],
    ["forbiddenFrom", { From: `${ADDRESS}, eve@example.com` }, {}],
    ["forbiddenFrom", { From: `"${ADDRESS}" <eve@example.com>` }, {}],
    ["forbiddenFrom", { From: null }, {}],
    ["forbiddenFrom", { FROM: "eve@example.com" }, {}],
    ["forbiddenFrom", { Sender: "eve@example.com" }, {}],
    ["invalidEmail", { "Message-ID": null }, {}],
    ["forbiddenMailFrom", {}, { envelope: { mailFrom: { email: "eve@example.com" }, rcptTo: [{ email: LINA }] } }],
    ["noRecipients", {}, { envelope: { mailFrom: { email: ADDRESS }, rcptTo: [] } }],
    ["invalidRecipients", {}, { envelope: { mailFrom: { email: ADDRESS }, rcptTo: [{ email: "lina@example.com, eve@example.com" }] } }],
    ["tooManyRecipients", {}, { envelope: { mailFrom: { email: ADDRESS }, rcptTo: Array.from({ length: 51 }, (_, i) => ({ email: `p${i}@example.com` })) } }],
    ["invalidProperties", {}, { envelope: null }],
    ["invalidProperties", {}, { envelope: { mailFrom: { email: ADDRESS, parameters: { HOLDFOR: "600" } }, rcptTo: [{ email: LINA }] } }],
    ["invalidProperties", {}, { identityId: "you" }],
  ];
  for (const [kind, fields, more] of refusals) assert.deepEqual(await world.send(own("Lunch", fields), [LINA], more), { refused: kind }, JSON.stringify([fields, more]));
  assert.ok("sent" in (await world.send(own("Lunch", { From: "Ada <Ada@Example.com>", Sender: ADDRESS }), [LINA, "LINA@example.com"]) as Json));
  assert.deepEqual(world.outbox.left.map((l) => [l.recipients, l.raw !== undefined]), [[[LINA], true]], "one person, so one raw send");
});

test("a message above 25 MiB is refused before it is read", async () => {
  const world = new World();
  const line = `${"x".repeat(998)}\r\n`;
  world.outbox.before = () => assert.fail("it went out");
  assert.deepEqual(await world.send(own("Big", {}, line.repeat(26 * 1049)), [LINA]), { refused: "tooLarge" });
  assert.ok(Math.max(...world.bucket.reads.map((r) => r ?? Infinity)) <= 256 * 1024);
});

test("the submission needs its capability, one message, and a patch for that message", async () => {
  const world = new World();
  const session = await (await world.fetch("/.well-known/jmap")).json() as Json;
  assert.equal(session.primaryAccounts["urn:ietf:params:jmap:submission"], "mailbox");
  const using = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
  const { methodResponses } = await world.request([["Identity/get", { accountId: "mailbox" }, "0"]], { using });
  assert.equal(methodResponses[0][1].type, "unknownMethod");
  assert.equal((await world.call("EmailSubmission/set", { create: { a: {}, b: {} } })).error, "requestTooLarge");
  assert.equal((await world.call("EmailSubmission/set", { create: { a: {} }, onSuccessUpdateEmail: { "#b": {} } })).error, "invalidArguments");
  assert.equal((await world.call("EmailSubmission/set", { create: { a: {} }, onSuccessDestroyEmail: ["#a"] })).error, "invalidArguments");
  assert.equal((await world.call("EmailSubmission/set", {})).created, null);
  assert.equal((await world.call("EmailSubmission/set", { create: { a: { emailId: "m9" } } })).notCreated.a.type, "invalidProperties");
  assert.equal(world.outbox.left.length, 0);
});

test("the implicit Email/set answers for the patch, also when the patch is refused after the send", async () => {
  const world = new World();
  const emailId = await world.import(own("Lunch"), "drafts", { keywords: { $draft: true } });
  const create = { s: { emailId, identityId: "me", envelope: { mailFrom: { email: ADDRESS }, rcptTo: [{ email: LINA }] } } };
  const { methodResponses: [submitted, implicit] } = await world.request([["EmailSubmission/set", { accountId: "mailbox", create, onSuccessUpdateEmail: { "#s": { "mailboxIds/none": true } } }, "c0"]]);
  const [copy] = await world.emails();
  assert.deepEqual([submitted[1].created.s.id, implicit[0], implicit[2]], [copy.id.replace("m", "s"), "Email/set", "c0"]);
  assert.equal(implicit[1].notUpdated[copy.id].type, "invalidProperties");
  assert.equal(world.outbox.left.length, 1);
});
