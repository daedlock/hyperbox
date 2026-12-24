import { mock, test } from "node:test";
import assert from "node:assert/strict";
import { ADDRESS, basic, mail, PASSWORD, World } from "./fakes/world.ts";

mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-22T09:00:00Z") });

const world = new World();

/** The status of one request; each test has client addresses of its own, as the count is shared. */
async function status(ip: string, authorization: string, path = "/.well-known/jmap", method = "GET"): Promise<number> {
  return (await world.fetch(path, { method, headers: { authorization, "cf-connecting-ip": ip } })).status;
}

const right = basic(ADDRESS, PASSWORD);
const wrong = basic(ADDRESS, "a-wrong-password");

test("every path needs the sign-in, and the answer says how", async () => {
  for (const [path, method] of [["/.well-known/jmap", "GET"], ["/version", "GET"], ["/jmap/", "POST"], ["/jmap/upload/mailbox/", "POST"], ["/jmap/download/mailbox/x/x", "GET"], ["/jmap/eventsource/", "GET"], ["/", "GET"]]) {
    const answer = await world.fetch(path, { method, headers: { authorization: "", "cf-connecting-ip": "192.0.2.1" } });
    assert.equal(answer.status, 401, path);
    assert.match(answer.headers.get("www-authenticate")!, /^Basic realm=/);
  }
});

test("the address in any case with the right password opens it; anything else does not", async () => {
  const ip = "192.0.2.2";
  assert.equal(await status(ip, right), 200);
  assert.equal(await status(ip, basic("ADA@Example.com", PASSWORD)), 200);
  for (const bad of [wrong, basic("bob@example.com", PASSWORD), basic(ADDRESS, PASSWORD.toUpperCase()), basic(ADDRESS, ""), basic("", ""), "Basic %%%", `Bearer ${PASSWORD}`, "Basic"]) {
    assert.equal(await status(ip, bad), 401, bad);
  }
});

test("a mailbox with no password, or with one that guesses can find, opens for nobody", async () => {
  const unset = new World();
  const logged = mock.method(console, "error", () => {});
  for (const password of ["", "fifteen-letters", undefined]) {
    unset.env.MAILBOX_PASSWORD = password as string;
    assert.equal((await unset.fetch("/version", { headers: { authorization: basic(ADDRESS, password ?? "") } })).status, 503);
  }
  logged.mock.restore();
});

test("an address that guesses is told to stop, for ten minutes", async () => {
  const attacker = "198.51.100.1";
  for (let i = 0; i < 10; i++) assert.equal(await status(attacker, wrong), 401);
  assert.equal(await status(attacker, wrong), 429);
  const answer = await world.fetch("/version", { headers: { authorization: wrong, "cf-connecting-ip": attacker } });
  assert.equal(answer.headers.get("retry-after"), "600");
  assert.equal(await status("203.0.113.5", wrong), 401, "another address has its own count");
  mock.timers.tick(10 * 60_000);
  assert.equal(await status(attacker, wrong), 401);
});

test("an attacker behind the owner's own network cannot lock the owner out, also where the owner never was", async () => {
  const shared = "198.51.100.2";
  for (let i = 0; i < 30; i++) await status(shared, wrong);
  assert.equal(await status(shared, wrong), 429);
  assert.equal(await status(shared, right), 200);
  assert.equal(await status(shared, ""), 401, "a browser can still ask for the password");
  assert.equal(await status(shared, wrong), 429, "the owner's sign-in gives the attacker no new tries");
});

test("a page of another site cannot use the password that a browser keeps", async () => {
  const paths = [["/version", "GET"], ["/jmap/eventsource/", "GET"], ["/jmap/", "POST"], ["/jmap/upload/mailbox/", "POST"]];
  for (const from of [{ origin: "https://evil.example.net" }, { origin: "null" }, { origin: "http://mail.example.com" }, { "sec-fetch-site": "cross-site" }, { "sec-fetch-site": "same-site" }]) {
    for (const [path, method] of paths) assert.equal((await world.fetch(path, { method, headers: from as Record<string, string> })).status, 403, JSON.stringify([from, path]));
  }
  for (const from of [{ origin: "https://mail.example.com", "sec-fetch-site": "same-origin" }, { "sec-fetch-site": "none" }]) {
    assert.equal((await world.fetch("/version", { headers: from as Record<string, string> })).status, 200);
  }
});

test("a form cannot make a JMAP call: the request must be application/json", async () => {
  await world.deliver(mail("Lunch"));
  const [{ id }] = await world.emails();
  const body = JSON.stringify({ using: ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"], methodCalls: [["Email/set", { accountId: "mailbox", destroy: [id] }, "0"]] });
  // The types of a form and of a request with no preflight, and none.
  for (const type of ["text/plain", "application/x-www-form-urlencoded", "multipart/form-data; boundary=b", "text/plain; x=application/json", null]) {
    const answer = await world.fetch("/jmap/", { method: "POST", body: new TextEncoder().encode(body), headers: type === null ? {} : { "content-type": type } });
    assert.equal(answer.status, 400, String(type));
  }
  assert.deepEqual(await world.subjects(), ["Lunch"]);
  assert.equal((await world.fetch("/jmap/", { method: "POST", body, headers: { "content-type": "Application/JSON; charset=utf-8" } })).status, 200);
  assert.deepEqual(await world.subjects(), []);
});

test("a client with an IPv6 network is one client", async () => {
  for (let i = 0; i < 10; i++) await status(`2001:db8:0:7:${i}::1`, wrong);
  assert.equal(await status("2001:db8::7:ffff:0:0:1", wrong), 429);
  assert.equal(await status("2001:db8:0:8::1", wrong), 401);
});

test("a request with no credentials is no guess", async () => {
  for (let i = 0; i < 30; i++) assert.equal(await status("192.0.2.9", ""), 401);
  assert.equal(await status("192.0.2.9", right), 200);
});
