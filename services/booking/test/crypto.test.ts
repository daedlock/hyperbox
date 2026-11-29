import { test } from "node:test";
import assert from "node:assert/strict";
import { hmacSha256Hex, hostKey, seal, unseal } from "../src/crypto.ts";

const master = Buffer.alloc(32, 1).toString("base64");

test("a sealed credential opens only with its host's key and its row", async () => {
  const key = await hostKey(master, "host-a");
  const sealed = await seal(key, '{"refreshToken":"rt"}', "connection:host-a:c1");
  assert.match(sealed, /^v1\./);
  assert.ok(!sealed.includes("rt"));
  assert.equal(await unseal(key, sealed, "connection:host-a:c1"), '{"refreshToken":"rt"}');
  await assert.rejects(unseal(key, sealed, "connection:host-a:c2"));
  await assert.rejects(unseal(await hostKey(master, "host-b"), sealed, "connection:host-a:c1"));
  assert.notEqual(await seal(key, "x", "a"), await seal(key, "x", "a"), "a fresh IV each time");
});

test("the master key must be base64 of at least 32 bytes", async () => {
  await assert.rejects(hostKey(Buffer.alloc(16).toString("base64"), "h"));
  await assert.rejects(hostKey("not base64 !!", "h"));
});

test("HMAC-SHA256 (RFC 4231 case 2)", async () => {
  assert.equal(await hmacSha256Hex("Jefe", "what do ya want for nothing?"), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
});
