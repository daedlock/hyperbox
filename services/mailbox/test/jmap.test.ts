import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { ADDRESS, header, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

const HOUR = 3_600_000;

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

async function alarms(world: World): Promise<void> {
  for (let i = 0; i < 50 && (await world.runAlarm()); i++);
}

/** Pages through a query as the app does: `anchor` and `anchorOffset: 1`, until a short page. */
async function pages(world: World, limit: number, between: (page: string[], n: number) => Promise<void> = async () => {}, filter: Json | null = null): Promise<string[]> {
  const all: string[] = [];
  for (let n = 0; ; n++) {
    const from = all.length > 0 ? { anchor: all.at(-1), anchorOffset: 1 } : { position: 0 };
    const answer = await world.call("Email/query", { filter, sort: [{ property: "receivedAt", isAscending: false }], collapseThreads: false, limit, ...from });
    assert.equal(answer.error, undefined);
    all.push(...answer.ids);
    if (answer.ids.length < (answer.limit ?? limit)) return all;
    await between(answer.ids, n);
  }
}

test("the session has its URLs on the request's own origin and the limits that the calls keep", async () => {
  const world = new World();
  const session = await (await world.fetch("/.well-known/jmap")).json() as Json;
  assert.equal(session.apiUrl, "https://mail.example.com/jmap/");
  assert.equal(session.downloadUrl, "https://mail.example.com/jmap/download/{accountId}/{blobId}/{name}?type={type}");
  assert.equal(session.uploadUrl, "https://mail.example.com/jmap/upload/{accountId}/");
  assert.equal(session.eventSourceUrl, "https://mail.example.com/jmap/eventsource/?types={types}&closeafter={closeafter}&ping={ping}");
  assert.equal(session.username, ADDRESS);
  assert.equal(session.primaryAccounts["urn:ietf:params:jmap:mail"], "mailbox");
  assert.deepEqual(Object.keys(session.accounts.mailbox.accountCapabilities), Object.keys(session.capabilities).filter((c) => !c.endsWith(":core")));
  assert.ok(!Object.keys(session.capabilities).some((c) => c.includes("calendar")));
  const { sessionState } = await world.request([]);
  assert.equal(sessionState, session.state);
  const { maxObjectsInGet, maxCallsInRequest, maxSizeRequest } = session.capabilities["urn:ietf:params:jmap:core"];
  assert.equal((await world.call("Email/get", { ids: Array.from({ length: maxObjectsInGet + 1 }, (_, i) => `m${i + 1}`) })).error, "requestTooLarge");
  assert.equal((await world.call("Email/get", { ids: Array.from({ length: maxObjectsInGet }, (_, i) => `m${i + 1}`) })).notFound.length, maxObjectsInGet);
  const refused = async (body: string) => {
    const answer = await world.fetch("/jmap/", { method: "POST", body, headers: { "content-type": "application/json" } });
    assert.equal(answer.status, 400);
    return await answer.json() as Json;
  };
  const using = ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"];
  const calls = Array.from({ length: maxCallsInRequest + 1 }, (_, i) => ["Mailbox/get", { accountId: "mailbox" }, `c${i}`]);
  assert.equal((await refused(JSON.stringify({ using, methodCalls: calls }))).limit, "maxCallsInRequest");
  assert.equal((await refused(JSON.stringify({ using, methodCalls: [], x: "x".repeat(maxSizeRequest) }))).limit, "maxSizeRequest");
});

test("the version is behind the sign-in, and other paths are not found", async () => {
  const world = new World();
  assert.deepEqual(await (await world.fetch("/version")).json(), { version: 3, store: 3 });
  for (const path of ["/", "/jmap", "/jmap/upload/mailbox/", "/jmap/download/other/x/x", "/jmap/download/mailbox/../x"]) assert.equal((await world.fetch(path)).status, 404, path);
  assert.equal((await world.fetch("/jmap/upload/other/", { method: "POST", body: "x" })).status, 404);
});

test("a request that is not JMAP is a problem answer; a method that is not there is a method error", async () => {
  const world = new World();
  const problem = async (body: string) => {
    const answer = await world.fetch("/jmap/", { method: "POST", body, headers: { "content-type": "application/json" } });
    assert.equal(answer.status, 400);
    assert.equal(answer.headers.get("content-type"), "application/problem+json");
    return (await answer.json() as Json).type.replace("urn:ietf:params:jmap:error:", "");
  };
  assert.equal(await problem("{"), "notJSON");
  for (const body of ["null", "[]", "{}", '{"using":[],"methodCalls":[["Email/get",{}]]}', '{"using":[1],"methodCalls":[]}', '{"using":[],"methodCalls":[["a",[],"0"]]}']) assert.equal(await problem(body), "notRequest", body);
  assert.equal(await problem('{"using":["urn:ietf:params:jmap:calendars"],"methodCalls":[]}'), "unknownCapability");
  for (const name of ["Email/copy", "Mailbox/set", "CalendarEvent/get", "toString", "__proto__"]) assert.equal((await world.call(name)).error, "unknownMethod", name);
  const { methodResponses } = await world.request([["Email/get", { accountId: "mailbox", ids: [] }, "0"]], { using: ["urn:ietf:params:jmap:core"] });
  assert.equal(methodResponses[0][1].type, "unknownMethod");
  assert.equal((await world.call("Email/get", { accountId: "other", ids: [] })).error, "accountNotFound");
  assert.equal((await world.call("Email/get", { ids: "m1" })).error, "invalidArguments");
  assert.equal((await world.call("Email/get", { ids: [], properties: ["bodyValues"] })).error, "invalidArguments");
  assert.equal((await world.call("Email/get", { ids: [], fetchAllBodyValues: true })).error, "invalidArguments");
});

test("a call reads the results of the ones before it, and an error does not stop the next", async () => {
  const world = new World();
  const state = await world.state();
  await world.deliver(mail("One"));
  await world.deliver(mail("Two"));
  const a = { accountId: "mailbox" };
  const ref = (resultOf: string, name: string, path: string) => ({ resultOf, name, path });
  const { methodResponses: r } = await world.request([
    ["Email/changes", { ...a, sinceState: state, maxChanges: 50 }, "c0"],
    ["Email/get", { ...a, "#ids": ref("c0", "Email/changes", "/created"), properties: ["threadId"] }, "c1"],
    ["Email/get", { ...a, "#ids": ref("c1", "Email/get", "/list/*/id"), properties: ["preview"] }, "c2"],
    ["Email/get", { ...a, "#ids": ref("c1", "Email/get", "/list/1/nothing") }, "c3"],
    ["Email/get", { ...a, "#ids": ref("c3", "Email/get", "/list/*/id") }, "c4"],
    ["Email/get", { ...a, ids: [], "#ids": ref("c0", "Email/changes", "/created") }, "c5"],
    ["Email/get", { ...a, "#ids": ref("c0", "Email/changes", "/updated") }, "c6"],
  ]);
  assert.deepEqual(r[1][1].list, [{ id: "m1", threadId: "t1" }, { id: "m2", threadId: "t2" }]);
  assert.deepEqual(r[2][1].list.map((e: Json) => e.preview), ["Text of One.", "Text of Two."]);
  assert.deepEqual(r.slice(3, 6).map((x: Json) => x[1].type), ["invalidResultReference", "invalidResultReference", "invalidArguments"]);
  assert.deepEqual(r[6][1].list, []);
});

test("the folders are there from the start, with their roles, and a role finds its folder", async () => {
  const world = new World();
  const { ids, queryState } = await world.call("Mailbox/query", { position: 0, limit: 200 });
  const { list } = await world.call("Mailbox/get", { ids, properties: ["id", "name", "role", "parentId"] });
  assert.deepEqual(list.map((m: Json) => [m.name, m.role]), [["Inbox", "inbox"], ["Drafts", "drafts"], ["Sent", "sent"], ["Archive", "archive"], ["Spam", "junk"], ["Trash", "trash"]]);
  assert.deepEqual(list[0], { id: "inbox", name: "Inbox", role: "inbox", parentId: null });
  assert.deepEqual((await world.call("Mailbox/query", { filter: { role: "trash" } })).ids, ["trash"]);
  assert.deepEqual((await world.call("Mailbox/query", { filter: { role: "all" } })).ids, []);
  assert.deepEqual((await world.call("Mailbox/query", { position: 4, limit: 1 })).ids, ["junk"]);
  assert.equal((await world.call("Mailbox/query", { filter: { name: "x" } })).error, "unsupportedFilter");
  await world.deliver(mail("One"));
  assert.equal((await world.call("Mailbox/query")).queryState, queryState, "mail does not change the list of folders");
  await world.deliver(mail("Re: One", { "In-Reply-To": "<One@example.com>" }));
  await world.call("Email/set", { update: { m1: { "keywords/$seen": true } } });
  const { list: counted, notFound } = await world.call("Mailbox/get", { ids: ["inbox", "none"] });
  assert.deepEqual([counted[0].totalEmails, counted[0].unreadEmails, counted[0].totalThreads, counted[0].unreadThreads], [2, 1, 1, 1]);
  assert.deepEqual(notFound, ["none"]);
});

test("a query is newest first, by folder and by date, and says a limit it lowered", async () => {
  const world = new World();
  for (const name of ["A", "B", "C"]) {
    await world.deliver(mail(name));
    await world.deliver(mail(`${name}2`));
    mock.timers.tick(HOUR);
  }
  const all = ["C2", "C", "B2", "B", "A2", "A"];
  assert.deepEqual(await world.subjects(), all);
  const [, , { receivedAt: at }] = await world.emails();
  assert.deepEqual(await world.subjects({ after: at }), all.slice(0, 4));
  assert.deepEqual(await world.subjects({ before: at }), all.slice(4));
  await world.call("Email/set", { update: { m1: { mailboxIds: { archive: true } }, m4: { "mailboxIds/archive": true } } });
  assert.deepEqual(await world.subjects({ inMailbox: "archive" }), ["B2", "A"]);
  assert.deepEqual(await world.subjects({ inMailbox: "archive", before: at }), ["A"]);
  assert.deepEqual(await world.subjects({ inMailbox: "nothing" }), []);
  assert.deepEqual(await world.call("Email/query", { filter: null, limit: 0, calculateTotal: true }).then((r) => [r.ids, r.total]), [[], 6]);
  assert.equal((await world.call("Email/query", { limit: 5000 })).limit, 500);
  assert.equal((await world.call("Email/query", { limit: 200 })).limit, undefined);
  assert.equal((await world.call("Email/query", { filter: { text: "x" } })).error, "unsupportedFilter");
  assert.equal((await world.call("Email/query", { filter: { after: "yesterday" } })).error, "invalidArguments");
  assert.equal((await world.call("Email/query", { sort: [{ property: "size" }] })).error, "unsupportedSort");
  assert.deepEqual((await world.call("Email/query", { anchor: "m4", limit: 2 })).ids, ["m4", "m3"]);
  assert.deepEqual((await world.call("Email/query", { anchor: "m4", anchorOffset: 2, limit: 9 })).ids, ["m2", "m1"]);
  for (const anchor of ["m99", "x", "m1' OR 1=1"]) assert.equal((await world.call("Email/query", { anchor, anchorOffset: 1 })).error, "anchorNotFound");
});

test("a first sync misses nothing and repeats nothing while mail comes and goes between its pages", async () => {
  const world = new World();
  // Many in one second: the order among them must be exact too.
  for (let i = 0; i < 40; i++) {
    await world.deliver(mail(`Old ${i}`));
    if (i % 7 === 0) mock.timers.tick(1000);
  }
  const before = (await world.emails()).map((e) => e.id);
  const state = await world.state();
  const gone: string[] = [];
  const seen = await pages(world, 5, async (page, n) => {
    mock.timers.tick(n % 2 ? 1000 : 0);
    await world.deliver(mail(`New ${n}`));
    // One that the client has, one that it does not have yet; never the anchor.
    const rest = before.slice(before.indexOf(page.at(-1)!) + 1);
    for (const id of [page[1], rest[2]]) {
      if (!id) continue;
      gone.push(id);
      await world.call("Email/set", { destroy: [id] });
    }
  });
  assert.equal(new Set(seen).size, seen.length, "an id came twice");
  for (const id of before) assert.ok(seen.includes(id) || gone.includes(id), `${id} is missing`);
  // The changes since the state read first bring the rest.
  const { created, destroyed } = await world.call("Email/changes", { sinceState: state });
  const local = new Set([...seen, ...created]);
  for (const id of destroyed) local.delete(id);
  assert.deepEqual([...local].sort(), (await world.emails()).map((e) => e.id).sort());
});

test("an anchor that was destroyed, or left the folder, is anchorNotFound: never a short page that ends the sync", async () => {
  const world = new World();
  for (let i = 0; i < 6; i++) await world.deliver(mail(`Mail ${i}`));
  const ids = (await world.emails()).map((e) => e.id);
  await world.call("Email/set", { update: { [ids[2]]: { mailboxIds: { archive: true } } }, destroy: [ids[1]] });
  assert.equal((await world.call("Email/query", { anchor: ids[1], anchorOffset: 1, limit: 2 })).error, "anchorNotFound");
  assert.deepEqual((await world.call("Email/query", { anchor: ids[2], anchorOffset: 1, limit: 2 })).ids, [ids[3], ids[4]]);
  assert.equal((await world.call("Email/query", { filter: { inMailbox: "inbox" }, anchor: ids[2], anchorOffset: 1, limit: 2 })).error, "anchorNotFound");
});

test("changes: created, updated, destroyed and what they make together", async () => {
  const world = new World();
  await world.deliver(mail("Kept"));
  await world.deliver(mail("Changed"));
  await world.deliver(mail("Changed and destroyed"));
  const since = await world.state();
  await world.call("Email/set", { update: { m2: { "keywords/$seen": true }, m3: { "keywords/$seen": true } } });
  await world.call("Email/set", { update: { m2: { "keywords/$flagged": true } }, destroy: ["m3"] });
  await world.deliver(mail("New"));
  await world.deliver(mail("New and changed"));
  await world.deliver(mail("New and destroyed"));
  const [last, changed, fresh] = (await world.emails()).map((e) => e.id);
  await world.call("Email/set", { update: { [changed]: { "keywords/$seen": true } }, destroy: [last] });
  const now = await world.state();
  assert.deepEqual(await world.call("Email/changes", { sinceState: since, maxChanges: 50 }), {
    accountId: "mailbox", oldState: since, newState: now, hasMoreChanges: false,
    created: [fresh, changed], updated: ["m2"], destroyed: ["m3"],
  });
  const none = await world.call("Email/changes", { sinceState: now });
  assert.deepEqual([none.newState, none.created, none.updated, none.destroyed, none.hasMoreChanges], [now, [], [], [], false]);
});

test("a state of the future, of another store or of no store cannot be calculated", async () => {
  const world = new World();
  await world.deliver(mail("One"));
  const state = await world.state();
  const [epoch, seq] = state.split("-");
  for (const sinceState of [`${epoch}-${Number(seq) + 1}`, `00000000-${seq}`, seq, "", "e1", `${state}x`, `${epoch}--1`]) {
    assert.equal((await world.call("Email/changes", { sinceState })).error, "cannotCalculateChanges", sinceState);
  }
  world.restart();
  assert.equal(await world.state(), state, "a restart keeps the state");
  assert.equal((await world.call("Email/changes", { sinceState: state, maxChanges: 0 })).error, "invalidArguments");
  assert.equal((await world.call("Email/changes", {})).error, "invalidArguments");
});

test("a client that pages through random changes has what the server has", async () => {
  const world = new World();
  let seed = 7;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  const local = new Map<string, Json>();
  let state = await world.state();
  let n = 0;
  const change = async () => {
    const ids = (await world.emails()).map((e) => e.id);
    const id = ids[random(ids.length || 1)];
    const kind = ids.length < 3 ? 0 : random(5);
    if (kind < 2) await world.deliver(mail(`Mail ${n++}`));
    else if (kind < 4) await world.call("Email/set", { update: { [id]: random(2) ? { "keywords/$seen": random(2) ? true : null } : { mailboxIds: { [["inbox", "archive", "trash"][random(3)]]: true } } } });
    else await world.call("Email/set", { destroy: [id] });
  };
  /** One page, as the app reads it: only a created Email becomes a new one. */
  const page = async () => {
    const got = await world.call("Email/changes", { sinceState: state, maxChanges: 1 + random(4) });
    assert.equal(got.error, undefined);
    assert.ok(!got.hasMoreChanges || got.newState !== state, "a page must move on");
    const lists = [...got.created, ...got.updated, ...got.destroyed];
    assert.equal(new Set(lists).size, lists.length, "an id is in two lists");
    const { list } = await world.call("Email/get", { ids: [...got.created, ...got.updated], properties: ["mailboxIds", "keywords"] });
    for (const email of list) {
      if (got.created.includes(email.id)) local.set(email.id, email);
      else assert.ok(local.has(email.id), `${email.id} is updated, but the client never got it`), local.set(email.id, email);
    }
    for (const id of got.destroyed) local.delete(id);
    state = got.newState;
    return got.hasMoreChanges;
  };
  for (let round = 0; round < 150; round++) {
    for (let i = random(6); i > 0; i--) await change();
    // Sometimes the client stops part way, and more changes come before its next page.
    if (random(3) === 0) await page();
    else while (await page());
    if (random(10) === 0) world.restart();
  }
  while (await page());
  const { ids } = await world.call("Email/query", {});
  const { list } = await world.call("Email/get", { ids, properties: ["mailboxIds", "keywords"] });
  const sorted = (emails: Json[]) => emails.sort((a, b) => (a.id < b.id ? -1 : 1));
  assert.deepEqual(sorted([...local.values()]), sorted(list));
  assert.ok(list.length > 10);
});

test("a patch changes only what it names, and an invalid one changes nothing", async () => {
  const world = new World();
  await world.deliver(mail("One"));
  const set = async (patch: unknown) => {
    const answer = await world.call("Email/set", { update: { m1: patch } });
    return answer.updated && "m1" in answer.updated ? "updated" : answer.notUpdated.m1.type;
  };
  const now = async () => {
    const [{ mailboxIds, keywords }] = await world.emails();
    return [Object.keys(mailboxIds).sort(), Object.keys(keywords).sort()];
  };
  assert.equal(await set({ "keywords/$seen": true, "keywords/$Flagged": true }), "updated");
  assert.deepEqual(await now(), [["inbox"], ["$flagged", "$seen"]]);
  assert.equal(await set({ "keywords/$FLAGGED": null, "mailboxIds/archive": true, "mailboxIds/inbox": null }), "updated");
  assert.deepEqual(await now(), [["archive"], ["$seen"]]);
  const state = await world.state();
  for (const bad of [
    { "mailboxIds/archive": null },
    { mailboxIds: {} },
    { mailboxIds: { inbox: false } },
    { "mailboxIds/nowhere": true },
    { "mailboxIds/__proto__": true },
    { "keywords/$seen": false },
    { "keywords/two words": true },
    { "keywords/$flagged": true, "mailboxIds/nowhere": true },
    { keywords: { a: true }, "keywords/b": true },
    { subject: "x" },
    { "keywords/a/b": true },
  ]) assert.equal(await set(bad), "invalidProperties", JSON.stringify(bad));
  assert.equal(await set([]), "invalidPatch");
  assert.deepEqual(await now(), [["archive"], ["$seen"]]);
  assert.equal(await set({ "keywords/$seen": true }), "updated");
  assert.equal(await world.state(), state, "the same patch again is no change");
  assert.equal(await set({ keywords: {}, mailboxIds: { trash: true, inbox: true } }), "updated");
  assert.deepEqual(await now(), [["inbox", "trash"], []]);
  const wrong = await world.call("Email/set", { update: { m99: { "keywords/$seen": true }, "x' OR 1=1": {} }, destroy: ["m98"], create: { n: {} } });
  assert.equal(wrong.notUpdated.m99.type, "notFound");
  assert.equal(wrong.notUpdated["x' OR 1=1"].type, "notFound");
  assert.equal(wrong.notDestroyed.m98.type, "notFound");
  assert.equal(wrong.notCreated.n.type, "forbidden");
  assert.equal((await world.call("Email/set", { ifInState: state, destroy: ["m1"] })).error, "stateMismatch");
});

test("destroy: the object goes after the Email, also when the bucket is down at first", async () => {
  const world = new World();
  await world.deliver(mail("One"));
  await world.deliver(mail("Two"));
  const { destroyed } = await world.call("Email/set", { destroy: ["m1"], update: { m1: { "keywords/$seen": true } } });
  assert.deepEqual(destroyed, ["m1"]);
  assert.equal(world.bucket.objects.size, 2);
  world.checkObjects();
  world.bucket.before = () => { throw new Error("R2 is down"); };
  const logged = mock.method(console, "error", () => {});
  await alarms(world);
  logged.mock.restore();
  assert.equal(world.bucket.objects.size, 2);
  world.checkObjects();
  world.bucket.before = () => {};
  world.restart();
  mock.timers.tick(HOUR);
  await alarms(world);
  assert.equal(world.bucket.objects.size, 1);
  world.checkObjects();
  assert.deepEqual(await world.subjects(), ["Two"]);
});

test("an import makes an Email from an upload, with a creation id for the calls after it", async () => {
  const world = new World();
  const blobId = await world.upload(mail("Draft", { "In-Reply-To": "<a@example.com>" }));
  const { methodResponses: r } = await world.request([
    ["Email/import", { accountId: "mailbox", emails: { m: { blobId, mailboxIds: { drafts: true }, keywords: { $draft: true, $seen: true } }, x: { blobId: "none", mailboxIds: { drafts: true } }, y: { blobId, mailboxIds: {} } } }, "c0"],
    ["Email/set", { accountId: "mailbox", update: { "#m": { "keywords/$draft": null, "mailboxIds/drafts": null, "mailboxIds/sent": true } } }, "c1"],
  ]);
  const { id, size } = r[0][1].created.m;
  assert.equal(size, mail("Draft", { "In-Reply-To": "<a@example.com>" }).length);
  assert.equal(r[0][1].notCreated.x.type, "blobNotFound");
  assert.equal(r[0][1].notCreated.y.type, "invalidProperties");
  assert.deepEqual(r[1][1].updated, { [id]: null });
  const [email] = await world.emails();
  assert.deepEqual([email.id, email.blobId, email.mailboxIds, email.keywords, email.preview], [id, blobId, { sent: true }, { $seen: true }, "Text of Draft."]);
  assert.equal(header(email, "subject"), "Draft");
  // It was read from its start only, however large it is.
  assert.deepEqual(world.bucket.reads, [256 * 1024]);
  assert.equal((await world.call("Email/import", { emails: { m: { blobId: await world.upload("no message"), mailboxIds: { drafts: true } } } })).notCreated.m.type, "invalidEmail");
});

test("an import when R2 is down is serverFail, and the upload is still there for the next try", async () => {
  const world = new World();
  const blobId = await world.upload(mail("Draft"));
  const emails = { m: { blobId, mailboxIds: { drafts: true } } };
  world.bucket.before = () => { throw new Error("R2 is down"); };
  const logged = mock.method(console, "error", () => {});
  assert.equal((await world.call("Email/import", { emails })).notCreated.m.type, "serverFail");
  logged.mock.restore();
  world.bucket.before = () => {};
  assert.ok((await world.call("Email/import", { emails })).created.m);
  world.checkObjects();
});

test("two Emails of one upload share its object until the last one goes", async () => {
  const world = new World();
  const blobId = await world.upload(mail("Copy"));
  const emails = { a: { blobId, mailboxIds: { drafts: true } }, b: { blobId, mailboxIds: { sent: true } } };
  const { created } = await world.call("Email/import", { emails });
  await world.call("Email/set", { destroy: [created.a.id] });
  await alarms(world);
  assert.equal(world.bucket.objects.size, 1);
  world.checkObjects();
  await world.call("Email/set", { destroy: [created.b.id] });
  await alarms(world);
  assert.equal(world.bucket.objects.size, 0);
});

test("an upload that nothing imports expires after a day; an imported one never does", async () => {
  const world = new World();
  await world.import(mail("Kept"));
  const unused = await world.upload(mail("Unused"));
  mock.timers.tick(23 * HOUR);
  await alarms(world);
  assert.equal(world.bucket.objects.size, 2);
  mock.timers.tick(2 * HOUR);
  await alarms(world);
  assert.equal(world.bucket.objects.size, 1);
  assert.deepEqual(await world.subjects(), ["Kept"]);
  world.checkObjects();
  assert.equal((await world.fetch(`/jmap/download/mailbox/${unused}/x`)).status, 404);
});

test("an upload that expires in the middle of its import: no Email without an object", async () => {
  const world = new World();
  const blobId = await world.upload(mail("Late"));
  world.bucket.before = async (op) => {
    if (op !== "get") return;
    world.bucket.before = () => {};
    const get = world.bucket.objects.get(`mail/${blobId}`)!;
    mock.timers.tick(25 * HOUR);
    await alarms(world);
    assert.equal(world.bucket.objects.size, 0);
    // R2 had read the bytes before they went.
    world.bucket.objects.set(`mail/${blobId}`, get);
  };
  const { notCreated } = await world.call("Email/import", { emails: { m: { blobId, mailboxIds: { drafts: true } } } });
  assert.equal(notCreated.m.type, "blobNotFound");
  assert.deepEqual(await world.subjects(), []);
});

test("an upload that is empty, too large, of no known length or cut off is refused", async () => {
  const world = new World();
  const post = (body: BodyInit | null, headers: Record<string, string>) => world.fetch("/jmap/upload/mailbox/", { method: "POST", body, headers }).then((r) => r.status);
  assert.equal(await post(null, { "content-length": "0" }), 400);
  assert.equal(await post("x", { "content-length": String(60 << 20) }), 413);
  assert.equal(await post("x", {}), 411);
  assert.equal(world.bucket.objects.size, 0);
  const logged = mock.method(console, "error", () => {});
  assert.equal(await post("short", { "content-length": "50" }), 500);
  logged.mock.restore();
  assert.equal(world.bucket.objects.size, 0);
  mock.timers.tick(25 * HOUR);
  await alarms(world);
  world.checkObjects();
});

test("a download is a file: no type or name in the link makes a browser open it", async () => {
  const world = new World();
  const blobId = await world.upload("Subject: x\r\n\r\n<script>alert(1)</script>");
  const get = (rest: string) => world.fetch(`/jmap/download/mailbox/${blobId}/${rest}`);
  const html = await get("a.html?type=text%2Fhtml");
  assert.equal(html.headers.get("content-type"), "application/octet-stream");
  assert.equal(html.headers.get("x-content-type-options"), "nosniff");
  assert.match(html.headers.get("content-security-policy")!, /sandbox/);
  assert.equal(html.headers.get("content-disposition"), "attachment; filename*=UTF-8''a.html");
  assert.equal((await get("m.eml?type=message%2Frfc822")).headers.get("content-type"), "message/rfc822");
  assert.equal((await get("%22%0d%0aX%3a%201%22?type=x%0d%0ay")).headers.get("content-disposition"), "attachment; filename*=UTF-8''%22%0D%0AX%3A%201%22");
  assert.equal((await get("%ff")).status, 200);
  assert.equal((await world.fetch("/jmap/download/mailbox/none/x")).status, 404);
});
