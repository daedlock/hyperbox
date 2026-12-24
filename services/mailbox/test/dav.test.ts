import { test } from "node:test";
import assert from "node:assert/strict";
import { child, DAV, escaped, parse } from "../src/dav/xml.ts";
import type { Element } from "../src/dav/xml.ts";
import { ADDRESS, event, World } from "./fakes/world.ts";

const CALENDAR = "/dav/calendars/calendar/";
const MB = 1024 * 1024;

interface Answer {
  status: number;
  /** The path of each response, with its properties (status 200) as text, or "gone". */
  items: Map<string, Map<string, string> | "gone">;
  root: Element;
}

/** A request with XML, and the multistatus that comes back. */
async function dav(world: World, method: string, path: string, body?: string, headers: Record<string, string> = {}): Promise<Answer> {
  const answer = await world.fetch(path, { method, body, headers: { "content-type": "application/xml; charset=utf-8", ...headers } });
  const text = await answer.text();
  assert.equal(answer.status, 207, text);
  assert.equal(answer.headers.get("content-type"), "application/xml; charset=utf-8");
  const root = parse(text)!;
  assert.ok(root, "an answer that is XML");
  const items: Answer["items"] = new Map();
  for (const response of root.children.filter((e) => e.local === "response")) {
    const href = child(response, DAV, "href")!.text;
    const found = response.children.find((p) => child(p, DAV, "status")?.text === "HTTP/1.1 200 OK");
    const isGone = child(response, DAV, "status")?.text === "HTTP/1.1 404 Not Found";
    items.set(href, isGone ? "gone" : new Map(found && child(found, DAV, "prop")!.children.map((p) => [p.local, p.text])));
  }
  return { status: answer.status, items, root };
}

const propfind = (world: World, path: string, props: string, depth = "0") =>
  dav(world, "PROPFIND", path, `<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/"><d:prop>${props}</d:prop></d:propfind>`, { depth });

const sync = (token: string, props = "<d:getetag/>") => `<d:sync-collection xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:sync-token>${token}</d:sync-token><d:sync-level>1</d:sync-level><d:prop>${props}</d:prop></d:sync-collection>`;
const query = (filter: string, props = "<d:getetag/>") => `<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop>${props}</d:prop><c:filter><c:comp-filter name="VCALENDAR">${filter}</c:comp-filter></c:filter></c:calendar-query>`;
const multiget = (...hrefs: string[]) => `<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>${hrefs.map((h) => `<d:href>${h}</d:href>`).join("")}</c:calendar-multiget>`;

async function changes(world: World, token = ""): Promise<{ token: string; changed: Record<string, string> }> {
  const { root, items } = await dav(world, "REPORT", CALENDAR, sync(token));
  const changed = [...items].map(([href, item]) => [decodeURIComponent(href.slice(CALENDAR.length)), item === "gone" ? "gone" : item.get("getetag")!]);
  return { token: child(root, DAV, "sync-token")!.text, changed: Object.fromEntries(changed) };
}

/** The status, and the condition that the answer names. */
async function refusal(answer: Response | Promise<Response>): Promise<string> {
  const { status, headers } = await answer;
  const text = await (await answer).text();
  return headers.get("content-type")?.startsWith("application/xml") ? `${status} ${parse(text)!.children[0].local}` : String(status);
}

const report = (world: World, body: string) => world.fetch(CALENDAR, { method: "REPORT", body, headers: { "content-type": "application/xml" } });
const remove = (world: World, name: string, headers = {}) => world.fetch(CALENDAR + name, { method: "DELETE", headers });
const etag = (answer: Response) => answer.headers.get("etag")!;

test("an app finds the calendar from the host", async () => {
  const world = new World();
  for (const method of ["GET", "PROPFIND"]) {
    const start = await world.fetch("/.well-known/caldav", { method });
    assert.equal(start.status, 301);
    assert.equal(start.headers.get("location"), "/dav/");
  }
  const only = async (path: string, props: string) => [...(await propfind(world, path, props)).items.values()][0] as Map<string, string>;
  const href = async (path: string, name: string, prefix = "d") => find((await propfind(world, path, `<${prefix}:${name}/>`)).root, name)!.children[0].text;
  const principal = await href("/dav/", "current-user-principal");
  const home = await href(principal, "calendar-home-set", "c");
  assert.deepEqual([principal, home], ["/dav/principal/", "/dav/calendars/"]);
  assert.equal(await href(principal, "calendar-user-address-set", "c"), `mailto:${ADDRESS}`);
  assert.equal((await only(principal, "<d:displayname/>")).get("displayname"), ADDRESS);
  const { root, items } = await propfind(world, home, "<d:resourcetype/><d:displayname/><c:supported-calendar-component-set/><d:current-user-privilege-set/><d:supported-report-set/><d:sync-token/><cs:getctag/>", "1");
  assert.deepEqual([...items.keys()], [home, CALENDAR]);
  const [, calendar] = root.children;
  assert.deepEqual(find(calendar, "resourcetype")!.children.map((e) => e.local), ["collection", "calendar"]);
  assert.deepEqual(find(calendar, "supported-report-set")!.children.map((e) => e.children[0].children[0].local), ["calendar-multiget", "calendar-query", "sync-collection"]);
  assert.deepEqual(find(calendar, "current-user-privilege-set")!.children.map((e) => e.children[0].local), ["read", "read-current-user-privilege-set", "write-content", "bind", "unbind"]);
  assert.equal(find(calendar, "comp")!.attributes.get("name"), "VEVENT");
  // A path without its slash is the same thing.
  assert.deepEqual([...(await propfind(world, "/dav/calendars", "<d:resourcetype/>")).items.keys()], [home]);
});

function find(e: Element, local: string): Element | undefined {
  return e.local === local ? e : e.children.map((c) => find(c, local)).find((c) => c !== undefined);
}

test("the calendar does not say that it sends invitations", async () => {
  const world = new World();
  for (const path of ["/dav/", "/dav/principal/", "/dav/calendars/", CALENDAR, `${CALENDAR}e1.ics`]) {
    const answer = await world.fetch(path, { method: "OPTIONS" });
    assert.equal(answer.status, 200);
    assert.equal(answer.headers.get("dav"), "1, 3, calendar-access");
    assert.equal(answer.headers.get("allow")!.includes("REPORT"), path === CALENDAR);
  }
  const { root } = await propfind(world, "/dav/principal/", "<c:schedule-outbox-URL/><c:schedule-inbox-URL/>");
  assert.deepEqual(root.children[0].children.slice(1).map((p) => child(p, DAV, "status")!.text), ["HTTP/1.1 404 Not Found"]);
});

test("each path needs the sign-in, and a page of another site gets nothing", async () => {
  const world = new World();
  await world.putEvent("e1.ics", event("e1"));
  for (const [method, path] of [["GET", "/.well-known/caldav"], ["OPTIONS", "/dav/"], ["PROPFIND", CALENDAR], ["REPORT", CALENDAR], ["GET", `${CALENDAR}e1.ics`], ["PUT", `${CALENDAR}e2.ics`], ["DELETE", `${CALENDAR}e1.ics`]]) {
    const refused = await world.fetch(path, { method, headers: { authorization: "" } });
    assert.equal(refused.status, 401, path);
    assert.match(refused.headers.get("www-authenticate")!, /^Basic /);
    assert.equal((await world.fetch(path, { method, headers: { origin: "https://example.net" } })).status, 403);
  }
  assert.deepEqual(Object.keys((await changes(world)).changed), ["e1.ics"]);
});

test("an event comes back as it came, by GET and in XML", async () => {
  const world = new World();
  const text = event("e1", 'SUMMARY:Café & <tea> "now" ]]> \u{1f600}\r\nX-OTHER;A="b:c":d\r\n ef');
  for (const [name, body] of [["e1.ics", text], ["feeds.ics", event("e2").replaceAll("\r\n", "\n")], ["mark.ics", `\ufeff${event("e3")}`]]) {
    const made = await world.putEvent(name, body);
    assert.equal(made.status, 201);
    const got = await world.fetch(CALENDAR + name);
    assert.deepEqual([got.status, etag(got), got.headers.get("content-type")], [200, etag(made), "text/calendar; charset=utf-8"]);
    const bytes = Buffer.from(await got.arrayBuffer());
    assert.deepEqual(bytes, Buffer.from(body));
    assert.equal(got.headers.get("content-length"), String(bytes.length));
    const { items } = await dav(world, "REPORT", CALENDAR, multiget(CALENDAR + name));
    assert.deepEqual([...(items.get(CALENDAR + name) as Map<string, string>)], [["getetag", etag(made)], ["calendar-data", body]]);
  }
  const head = await world.fetch(`${CALENDAR}e1.ics`, { method: "HEAD" });
  assert.deepEqual([head.status, await head.text(), head.headers.get("content-length")], [200, "", String(Buffer.byteLength(text))]);
  const again = await world.fetch(`${CALENDAR}e1.ics`, { headers: { "if-none-match": `W/${etag(head)}` } });
  assert.equal(again.status, 304);
});

test("a name can have each character that a uid has", async () => {
  const world = new World();
  for (const [segment, name] of [["a%40example.com.ics", "a@example.com.ics"], ["..%2Fa%2Fb%20c.ics", "../a/b c.ics"], ["%C3%BC%3F%23%26%3C%25.ics", "ü?#&<%.ics"]]) {
    assert.equal((await world.putEvent(segment, event(name))).status, 201);
    assert.ok((await changes(world)).changed[name], name);
    assert.equal((await world.fetch(CALENDAR + segment)).status, 200);
  }
  // Another spelling is the same event, and the answer has the spelling of the question.
  assert.equal((await world.fetch(`${CALENDAR}a@example.com.ics`)).status, 200);
  const spellings = [`${CALENDAR}a@example.com.ics`, `https://mail.example.com${CALENDAR}a%40example.com.ics`];
  const { items } = await dav(world, "REPORT", CALENDAR, multiget(...spellings));
  assert.deepEqual([...items].map(([href, item]) => [href, item !== "gone"]), spellings.map((href) => [href, true]));
  for (const bad of ["e1", "e1.txt", ".ics", "a/b.ics", "%FF.ics", "a%00.ics", `${"a".repeat(252)}.ics`]) {
    assert.equal((await world.putEvent(bad, event("bad"))).status, 404, bad);
  }
});

test("a write happens only on the version that its client saw", async () => {
  const world = new World();
  const put = async (text: string, headers = {}) => await world.putEvent("e1.ics", text, headers);
  assert.equal((await put(event("e1"), { "if-match": '"any"' })).status, 412, "there is no event yet");
  assert.equal((await put(event("e1"), { "if-match": "*" })).status, 412);
  const first = await put(event("e1"), { "if-none-match": "*" });
  assert.equal(first.status, 201);
  assert.equal((await put(event("e1", "SUMMARY:Two"), { "if-none-match": "*" })).status, 412);
  const second = await put(event("e1", "SUMMARY:Two"), { "if-match": `"x", ${etag(first)}` });
  assert.equal(second.status, 204);
  assert.notEqual(etag(second), etag(first));
  for (const old of [etag(first), `W/${etag(second)}`, `W/"a", W/${etag(second)}`, "x", ""]) {
    assert.equal((await put(event("e1", "SUMMARY:Three"), { "if-match": old })).status, 412, old);
    assert.equal((await remove(world, "e1.ics", { "if-match": old })).status, 412, old);
  }
  assert.equal(await (await world.fetch(`${CALENDAR}e1.ics`)).text(), event("e1", "SUMMARY:Two"));
  assert.equal((await remove(world, "e1.ics", { "if-match": etag(second) })).status, 204);
  assert.equal((await remove(world, "e1.ics")).status, 404);
  assert.equal((await remove(world, "e1.ics", { "if-match": etag(second) })).status, 412);
  assert.equal((await world.fetch(`${CALENDAR}e1.ics`)).status, 404);
});

test("of two computers that change one event at the same time, one gets 412", async () => {
  const world = new World();
  const first = etag(await world.putEvent("e1.ics", event("e1")));
  const both = await Promise.all(["Mine", "Theirs"].map((name) => world.putEvent("e1.ics", event("e1", `SUMMARY:${name}`), { "if-match": first })));
  assert.deepEqual(both.map((a) => a.status).sort(), [204, 412]);
  const made = await Promise.all(["e2.ics", "e2.ics"].map((name) => world.putEvent(name, event("e2"), { "if-none-match": "*" })));
  assert.deepEqual(made.map((a) => a.status).sort(), [201, 412]);
});

test("a change that the disk does not take leaves nothing behind", async () => {
  const world = new World();
  const first = await world.putEvent("e1.ics", event("e1"));
  const before = await changes(world);
  const { exec } = world.storage.sql;
  world.storage.sql.exec = (sql, ...args) => {
    if (/INSERT INTO events|UPDATE events/.test(sql)) throw new Error("the disk is full");
    return exec(sql, ...args);
  };
  assert.equal((await world.putEvent("e1.ics", event("e1", "SUMMARY:Two"), { "if-match": etag(first) })).status, 500);
  assert.equal((await world.putEvent("e2.ics", event("e2"))).status, 500);
  assert.equal((await remove(world, "e1.ics")).status, 500);
  world.storage.sql.exec = exec;
  assert.deepEqual(await changes(world), before);
  assert.deepEqual(world.storage.db.prepare("SELECT events, bytes FROM calendar").get()!.events, 1);
});

test("a uid is in the calendar once, and an event keeps its uid", async () => {
  const world = new World();
  const made = await world.putEvent("a&b.ics", event("e1"));
  const conflict = await world.putEvent("e1.ics", event("e1"), { "if-none-match": "*" });
  assert.equal(conflict.status, 403);
  const [condition] = parse(await conflict.text())!.children;
  assert.deepEqual([condition.local, condition.children[0].text], ["no-uid-conflict", `${CALENDAR}a%26b.ics`]);
  assert.equal(await refusal(world.putEvent("a&b.ics", event("e2"))), "403 no-uid-conflict");
  assert.equal(await (await world.fetch(`${CALENDAR}a&b.ics`)).text(), event("e1"));
  // After the event is gone, its uid can have another name.
  assert.equal((await remove(world, "a&b.ics", { "if-match": etag(made) })).status, 204);
  assert.equal((await world.putEvent("e1.ics", event("e1"))).status, 201);
  assert.equal((await world.putEvent("a&b.ics", event("e3"))).status, 201, "and its name another uid");
});

test("what is no event, or too large, is refused with its condition", async () => {
  const world = new World();
  const put = (text: string | Uint8Array, headers = {}) => refusal(world.putEvent("e1.ics", text, headers));
  assert.equal(await put("hello"), "403 valid-calendar-data");
  assert.equal(await put(new Uint8Array([0xff, 0xfe])), "403 valid-calendar-data");
  assert.equal(await put(event("e1", "SUMMARY:a\u000bb")), "403 valid-calendar-data");
  assert.equal(await put(event("e1").replace("VERSION", "METHOD:REQUEST\r\nVERSION")), "403 valid-calendar-object-resource");
  assert.equal(await put(event("e1").replaceAll("VEVENT", "VTODO")), "403 supported-calendar-component");
  assert.equal(await put(event("e1"), { "content-type": "application/json" }), "403 supported-calendar-data");
  const large = (size: number) => event("e1", `DESCRIPTION:${"a".repeat(size)}`);
  const room = MB - large(0).length;
  assert.equal(await put(large(room + 1)), "403 max-resource-size");
  assert.deepEqual((await changes(world)).changed, {});
  assert.equal((await world.putEvent("e1.ics", large(room))).status, 201);
});

test("a full calendar takes no more, and lets the person change and delete", async () => {
  const world = new World();
  await world.putEvent("e1.ics", event("e1", "SUMMARY:A long name"));
  const count = (events: number, bytes: number) => world.storage.db.exec(`UPDATE calendar SET events = ${events}, bytes = ${bytes}`);
  count(50_000, 1000);
  assert.equal(await refusal(world.putEvent("e2.ics", event("e2"))), "507 quota-not-exceeded");
  assert.equal((await world.putEvent("e1.ics", event("e1", "SUMMARY:A much longer name"))).status, 204);
  assert.equal((await remove(world, "e1.ics")).status, 204);
  assert.equal((await world.putEvent("e2.ics", event("e2"))).status, 201);
  count(1, 1024 * MB);
  assert.equal(await refusal(world.putEvent("e3.ics", event("e3"))), "507 quota-not-exceeded");
  assert.equal(await refusal(world.putEvent("e2.ics", event("e2", "SUMMARY:A much longer name"))), "507 quota-not-exceeded");
  assert.equal((await world.putEvent("e2.ics", event("e2", "SUMMARY:No"))).status, 204);
});

test("the count of events and bytes stays right", async () => {
  const world = new World();
  let seed = 3;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let i = 0; i < 300; i++) {
    const name = `e${random(8)}`;
    if (random(3) === 0) await remove(world, `${name}.ics`);
    else await world.putEvent(`${name}.ics`, event(name, `SUMMARY:${"é".repeat(random(50))}`));
  }
  const { db } = world.storage;
  const real = db.prepare("SELECT COUNT(uid) AS events, SUM(LENGTH(CAST(data AS BLOB))) AS bytes FROM events").get();
  assert.deepEqual(db.prepare("SELECT events, bytes FROM calendar").get(), real);
});

test("a token gives each change since, and each deletion", async () => {
  const world = new World();
  const empty = await changes(world);
  assert.deepEqual(empty.changed, {});
  for (const uid of ["a", "b", "c"]) await world.putEvent(`${uid}.ics`, event(uid));
  const all = await changes(world);
  assert.deepEqual(Object.keys(all.changed), ["a.ics", "b.ics", "c.ics"]);
  assert.deepEqual((await changes(world, empty.token)).changed, all.changed);
  assert.deepEqual(await changes(world, all.token), { token: all.token, changed: {} });
  const b2 = etag(await world.putEvent("b.ics", event("b", "SUMMARY:Two")));
  await remove(world, "a.ics");
  await world.putEvent("ghost.ics", event("ghost"));
  await remove(world, "ghost.ics");
  await remove(world, "c.ics");
  const c2 = etag(await world.putEvent("c.ics", event("c")));
  const next = await changes(world, all.token);
  assert.deepEqual(next.changed, { "b.ics": b2, "a.ics": "gone", "ghost.ics": "gone", "c.ics": c2 });
  assert.notEqual(next.token, all.token);
  assert.deepEqual((await changes(world)).changed, { "b.ics": b2, "c.ics": c2 }, "a first list has no deletions");
  assert.deepEqual(await changes(world, all.token), next, "the same question has the same answer");
  // The other two ways to see a change agree with it.
  const ctag = async () => [...(await propfind(world, CALENDAR, "<cs:getctag/><d:sync-token/>")).items.values()][0] as Map<string, string>;
  const before = await ctag();
  assert.equal(before.get("sync-token"), next.token);
  await world.putEvent("b.ics", event("b", "SUMMARY:Three"));
  assert.notEqual((await ctag()).get("getctag"), before.get("getctag"));
  const list = await propfind(world, CALENDAR, "<d:resourcetype/><d:getetag/>", "1");
  assert.deepEqual([...list.items.keys()], [CALENDAR, `${CALENDAR}c.ics`, `${CALENDAR}b.ics`]);
  assert.match(before.get("sync-token")!, /^[a-z]+:/, "a token is a URI");
});

test("a token that this calendar does not know is refused, so the app starts again", async () => {
  const [world, other] = [new World(), new World()];
  for (const w of [world, other]) await w.putEvent("a.ics", event("a"));
  const { token } = await changes(world);
  const later = token.replace(/\d+$/, "9");
  for (const bad of [(await changes(other)).token, later, "data:,x", "x", `${token} x`, token.replace("data:,", "")]) {
    assert.equal(await refusal(report(world, sync(bad))), "403 valid-sync-token", bad);
  }
  const old = token;
  for (let i = 0; i < 3; i++) {
    await world.putEvent("b.ics", event("b"));
    await remove(world, "b.ics");
  }
  assert.deepEqual((await changes(world, old)).changed, { "b.ics": "gone" });
});

test("the oldest deletions are forgotten, and a token from before them is refused", async () => {
  const world = new World();
  await world.putEvent("a.ics", event("a"));
  await world.putEvent("b.ics", event("b"));
  const { token } = await changes(world);
  // 9,999 deletions, and the next ones over the calendar itself.
  world.storage.db.exec(`WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 9999)
    INSERT INTO events (name, uid, changed, size, first, last, data) SELECT 'g' || i || '.ics', NULL, i + 2, 0, 0, 0, NULL FROM n;
    UPDATE calendar SET seq = seq + 9999`);
  await remove(world, "a.ics");
  assert.equal((await (await report(world, sync(token))).text()).match(/ 404 Not Found/g)!.length, 10_000);
  const known = await changes(world);
  await remove(world, "b.ics");
  assert.equal(await refusal(report(world, sync(token))), "403 valid-sync-token");
  assert.deepEqual((await changes(world, known.token)).changed, { "b.ics": "gone" });
  const rows = world.storage.db.prepare("SELECT COUNT(*) AS n FROM events").get()!.n;
  assert.equal(rows, 10_000);
});

test("a multiget names what is not there, also a path of another place", async () => {
  const world = new World();
  await world.putEvent("a.ics", event("a"));
  const hrefs = [`${CALENDAR}a.ics`, `${CALENDAR}gone.ics`, "/etc/passwd", "https://example.net/dav/calendars/calendar/a.ics", "//", CALENDAR, "a&amp;b"];
  const { items } = await dav(world, "REPORT", CALENDAR, multiget(...hrefs));
  assert.deepEqual([...items].map(([href, item]) => [escaped(href), item === "gone"]), hrefs.map((href, i) => [href, i > 0]));
});

test("a time range gives each event that has a date in it", async () => {
  const world = new World();
  const put = (uid: string, start: string, lines = "X-A:1") => world.putEvent(`${uid}.ics`, event(uid, lines, start));
  await put("before", "20261130T225959Z");
  await put("touches", "20261130T230000Z");
  await put("into", "20261130T233000Z");
  await put("in", "20261215T120000Z");
  await put("at-end", "20270101T000000Z");
  await put("weekly", "20200106T090000Z", "RRULE:FREQ=WEEKLY");
  await put("ended", "20200106T090000Z", "RRULE:FREQ=WEEKLY;UNTIL=20201231T000000Z");
  await put("until", "20200106T090000Z", "RRULE:FREQ=WEEKLY;UNTIL=20261207T090000Z");
  await put("next-year", "20270201T090000Z", "RRULE:FREQ=WEEKLY");
  const names = async (range: string) => [...(await dav(world, "REPORT", CALENDAR, query(`<c:comp-filter name="VEVENT"><c:time-range ${range}/></c:comp-filter>`))).items.keys()].map((href) => href.slice(CALENDAR.length, -4)).sort();
  assert.deepEqual(await names('start="20261201T000000Z" end="20270101T000000Z"'), ["in", "into", "until", "weekly"]);
  assert.deepEqual(await names('start="20270101T000000Z"'), ["at-end", "next-year", "weekly"]);
  assert.deepEqual(await names('end="20200106T090001Z"'), ["ended", "until", "weekly"]);
  for (const bad of ["", 'start="20261201"', 'start="20261201T000000"', 'start="x" end="20270101T000000Z"']) {
    assert.equal(await refusal(report(world, query(`<c:comp-filter name="VEVENT"><c:time-range ${bad}/></c:comp-filter>`))), "403 valid-filter", bad);
  }
});

test("a filter by uid, by component, or none", async () => {
  const world = new World();
  for (const uid of ["a@example.com", "A@example.com2", "b&c"]) await world.putEvent(`${encodeURIComponent(uid)}.ics`, event(uid));
  const names = async (filter: string) => [...(await dav(world, "REPORT", CALENDAR, query(filter))).items.keys()].map((href) => decodeURIComponent(href.slice(CALENDAR.length, -4)));
  const uid = (match: string, text: string) => `<c:comp-filter name="VEVENT"><c:prop-filter name="UID"><c:text-match ${match}>${text}</c:text-match></c:prop-filter></c:comp-filter>`;
  assert.deepEqual(await names(uid('collation="i;octet"', "a@example.com")), ["a@example.com"]);
  assert.deepEqual(await names(uid("", "a@EXAMPLE.com")), ["a@example.com", "A@example.com2"]);
  assert.deepEqual(await names(uid('collation="i;octet" negate-condition="yes"', "a@example.com")), ["A@example.com2", "b&c"]);
  assert.deepEqual(await names(uid('collation="i;octet"', "b&amp;c")), ["b&c"]);
  assert.deepEqual(await names(uid('collation="i;octet"', "%")), [], "no pattern of the database");
  assert.equal((await names("")).length, 3);
  assert.equal((await names('<c:comp-filter name="VEVENT"/>')).length, 3);
  assert.deepEqual(await names('<c:comp-filter name="VTODO"/>'), []);
  assert.equal(await refusal(report(world, query(uid('collation="i;unicode-casemap"', "a")))), "403 supported-collation");
  for (const other of ['<c:comp-filter name="VEVENT"><c:prop-filter name="SUMMARY"><c:text-match>a</c:text-match></c:prop-filter></c:comp-filter>', '<c:comp-filter name="VEVENT"><c:is-not-defined/></c:comp-filter>', '<c:comp-filter name="VEVENT"/><c:comp-filter name="VTODO"/>', "<c:is-not-defined/>"]) {
    assert.equal(await refusal(report(world, query(other))), "403 supported-filter", other);
  }
});

test("a request that this calendar does not know is refused, and changes nothing", async () => {
  const world = new World();
  await world.putEvent("a.ics", event("a"));
  assert.equal(await refusal(report(world, '<c:free-busy-query xmlns:c="urn:ietf:params:xml:ns:caldav"/>')), "403 supported-report");
  assert.equal(await refusal(report(world, query("", '<c:calendar-data><c:expand start="20261201T000000Z" end="20270101T000000Z"/></c:calendar-data>'))), "403 supported-calendar-data");
  assert.equal(await refusal(report(world, sync("").replace("<d:prop>", "<d:limit><d:nresults>0</d:nresults></d:limit><d:prop>"))), "507 number-of-matches-within-limits");
  for (const bad of ["<a", "<!DOCTYPE a><a/>", "hello"]) assert.equal(await refusal(report(world, bad)), "400");
  assert.equal(await refusal(report(world, `<a>${" ".repeat(MB)}</a>`)), "413");
  const all = (depth?: string) => world.fetch(CALENDAR, { method: "PROPFIND", headers: depth ? { depth } : {} });
  assert.equal(await refusal(all()), "403 propfind-finite-depth");
  assert.equal(await refusal(all("infinity")), "403 propfind-finite-depth");
  assert.equal(await refusal(world.fetch(CALENDAR, { method: "PROPFIND", body: "<a/>", headers: { depth: "0" } })), "400");
  for (const [method, path] of [["DELETE", CALENDAR], ["PUT", CALENDAR], ["DELETE", "/dav/calendars/"], ["PROPPATCH", CALENDAR], ["MKCALENDAR", `${CALENDAR}`], ["POST", `${CALENDAR}a.ics`], ["MOVE", `${CALENDAR}a.ics`], ["REPORT", "/dav/"], ["GET", CALENDAR]]) {
    const answer = await world.fetch(path, { method });
    assert.equal(answer.status, 405, `${method} ${path}`);
    assert.ok(answer.headers.get("allow")!.startsWith("OPTIONS, "));
  }
  for (const path of ["/dav/other/", "/dav/calendars/other/", "/dav/calendars/calendar/a/", "/davx"]) assert.equal((await world.fetch(path, { method: "PROPFIND", headers: { depth: "0" } })).status, 404, path);
  assert.deepEqual(Object.keys((await changes(world)).changed), ["a.ics"]);
});

test("all properties, their names, and one that nobody knows", async () => {
  const world = new World();
  await world.putEvent("a.ics", event("a"));
  const ask = async (body?: string) => (await dav(world, "PROPFIND", `${CALENDAR}a.ics`, body)).root.children[0];
  for (const body of [undefined, '<propfind xmlns="DAV:"><allprop/></propfind>']) {
    assert.deepEqual(child((await ask(body)).children[1], DAV, "prop")!.children.map((p) => p.local), ["resourcetype", "getetag", "getcontenttype", "getcontentlength"]);
  }
  const names = child((await ask('<propfind xmlns="DAV:"><propname/></propfind>')).children[1], DAV, "prop")!.children;
  assert.ok(names.length > 4 && names.every((p) => p.text === "" && p.children.length === 0));
  const [, found, missing] = (await ask('<propfind xmlns="DAV:"><prop><getetag/><x:color xmlns:x="urn:&quot;x&amp;"/><plain xmlns=""/></prop></propfind>')).children;
  assert.deepEqual(child(found, DAV, "prop")!.children.map((p) => p.local), ["getetag"]);
  assert.equal(child(missing, DAV, "status")!.text, "HTTP/1.1 404 Not Found");
  assert.deepEqual(child(missing, DAV, "prop")!.children.map((p) => [p.ns, p.local]), [['urn:"x&', "color"], ["", "plain"]]);
});

test("a large answer is made while the client reads, and each event in it is of one moment", async () => {
  const world = new World();
  const text = (uid: string, mark: string) => event(uid, `SUMMARY:${mark}\r\nDESCRIPTION:${"&".repeat(200_000)}`);
  const names = Array.from({ length: 30 }, (_, i) => `e${i}`);
  for (const name of names) await world.putEvent(`${name}.ics`, text(name, "Old"));
  const read = world.storage.sql.exec;
  let events = 0;
  world.storage.sql.exec = (sql, ...args) => {
    if (sql.includes("size, data FROM events")) events++;
    return read(sql, ...args);
  };
  const answer = await report(world, sync("", "<d:getetag/><c:calendar-data/>"));
  await new Promise((done) => setTimeout(done, 5));
  assert.ok(events < 3, `${events} events are in the memory`);
  const changed = etag(await world.putEvent("e20.ics", text("e20", "New")));
  await remove(world, "e25.ics");
  const root = parse((await answer.text()).replaceAll("&amp;", ""))!;
  const items = root.children.filter((e) => e.local === "response");
  assert.equal(items.length, 30);
  assert.equal(find(items[20], "getetag")!.text, changed);
  assert.match(find(items[20], "calendar-data")!.text, /SUMMARY:New/);
  assert.equal(child(items[25], DAV, "status")!.text, "HTTP/1.1 404 Not Found");
  // Its token is of the start, so the two changes come again.
  const { changed: later } = await changes(world, child(root, DAV, "sync-token")!.text);
  assert.deepEqual(later, { "e20.ics": changed, "e25.ics": "gone" });
});

test("a list of the whole calendar is read from the index", async () => {
  const world = new World();
  await changes(world);
  for (const sql of ["SELECT name, uid, changed, size FROM events WHERE uid IS NOT NULL AND last > 1 AND first < 2 ORDER BY changed", "SELECT name, uid, changed, size FROM events WHERE changed > 1 ORDER BY changed"]) {
    const plan = JSON.stringify(world.storage.db.prepare(`EXPLAIN QUERY PLAN ${sql}`).all());
    assert.match(plan, /COVERING INDEX events_list/);
    assert.doesNotMatch(plan, /TEMP B-TREE/);
  }
  const plan = JSON.stringify(world.storage.db.prepare("EXPLAIN QUERY PLAN SELECT changed FROM events INDEXED BY events_gone WHERE uid IS NULL ORDER BY changed DESC LIMIT 1 OFFSET 9").all());
  assert.match(plan, /COVERING INDEX events_gone/);
  assert.doesNotMatch(plan, /TEMP B-TREE/);
});
