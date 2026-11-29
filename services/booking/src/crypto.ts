// Credentials at rest: AES-256-GCM with a key per host, derived by HKDF from MASTER_KEY.
// The plaintext exists only in memory while a request uses it.

import { base64url, fromBase64url, hex } from "./ids.ts";

const VERSION = "v1";
const encoder = new TextEncoder();

// Every stored credential is sealed with a key derived with this salt: another salt makes them
// all unreadable.
const SALT = "hyperbox-booking";

export async function hostKey(masterKey: string, hostId: string): Promise<CryptoKey> {
  let raw: Uint8Array;
  try {
    raw = Uint8Array.from(atob(masterKey), (c) => c.charCodeAt(0));
  } catch {
    throw new Error("MASTER_KEY is not base64");
  }
  if (raw.length < 32) throw new Error("MASTER_KEY must hold at least 32 bytes");
  const base = await crypto.subtle.importKey("raw", raw, "HKDF", false, ["deriveKey"]);
  return crypto.subtle.deriveKey(
    { name: "HKDF", hash: "SHA-256", salt: encoder.encode(SALT), info: encoder.encode(`host:${hostId}`) },
    base,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

/** `aad` binds the envelope to its row, so a sealed value copied to another row does not open. */
export async function seal(key: CryptoKey, plaintext: string, aad: string): Promise<string> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: encoder.encode(aad) }, key, encoder.encode(plaintext));
  const out = new Uint8Array(iv.length + ct.byteLength);
  out.set(iv);
  out.set(new Uint8Array(ct), iv.length);
  return `${VERSION}.${base64url(out)}`;
}

export async function unseal(key: CryptoKey, sealed: string, aad: string): Promise<string> {
  const [version, body] = sealed.split(".");
  if (version !== VERSION || !body) throw new Error("unknown envelope");
  const bytes = fromBase64url(body);
  const pt = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: bytes.subarray(0, 12), additionalData: encoder.encode(aad) },
    key,
    bytes.subarray(12),
  );
  return new TextDecoder().decode(pt);
}

export async function hmacSha256Hex(secret: string, body: string): Promise<string> {
  const key = await crypto.subtle.importKey("raw", encoder.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return hex(await crypto.subtle.sign("HMAC", key, encoder.encode(body)));
}
