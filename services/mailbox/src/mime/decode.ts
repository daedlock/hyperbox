// Transfer encodings and charsets of hostile parts: broken input gives the text that is there,
// never an error.

/** Bytes as a string of one character for each byte, so string search works on them. */
export function binary(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i += 8192) out += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return out;
}

export function unbinary(text: string): Uint8Array {
  const out = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
  return out;
}

/** The bytes of a part's body, from its `Content-Transfer-Encoding`. */
export function transferDecoded(body: string, encoding: string): Uint8Array {
  switch (encoding.trim().toLowerCase()) {
    case "base64":
      return base64(body);
    case "quoted-printable":
      return quotedPrintable(body);
    default:
      return unbinary(body);
  }
}

/** The value of each base64 character, or -1. */
const SEXTETS = new Int8Array(256).fill(-1);
for (const [i, c] of [..."ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"].entries()) SEXTETS[c.charCodeAt(0)] = i;

/** One pass with no copy of the text: an attachment can be most of what the memory holds. */
function base64(body: string): Uint8Array {
  const out = new Uint8Array(Math.ceil((body.length * 3) / 4));
  let size = 0;
  let held = 0;
  let bits = 0;
  for (let i = 0; i < body.length; i++) {
    const sextet = SEXTETS[body.charCodeAt(i)];
    if (sextet < 0) continue;
    held = ((held << 6) | sextet) & 0xffff;
    bits += 6;
    if (bits < 8) continue;
    bits -= 8;
    out[size++] = held >> bits;
  }
  // One character alone in the last group is no byte.
  return out.subarray(0, size);
}

function quotedPrintable(body: string): Uint8Array {
  return unbinary(body.replace(/=(?:([0-9A-Fa-f]{2})|[ \t]*(?:\r?\n|$))/g, (_, hex: string | undefined) => (hex ? String.fromCharCode(parseInt(hex, 16)) : "")));
}

/** The bytes of a part's body, or null when its encoding is broken: what it meant is not known. */
export function exactlyDecoded(body: string, encoding: string): Uint8Array | null {
  switch (encoding.trim().toLowerCase()) {
    case "":
    case "7bit":
    case "8bit":
    case "binary":
      return unbinary(body);
    case "quoted-printable":
      return /=(?![0-9A-Fa-f]{2}|[ \t]*(?:\r?\n|$))/.test(body) ? null : quotedPrintable(body);
    case "base64":
      return isBase64(body) ? base64(body) : null;
    default:
      return null;
  }
}

/** Only base64 and line ends, whole groups, and nothing after the padding. */
function isBase64(body: string): boolean {
  if (/[^A-Za-z0-9+/=\s]/.test(body)) return false;
  const padding = body.indexOf("=");
  if (padding >= 0 && /[^=\s]/.test(body.slice(padding))) return false;
  let count = 0;
  for (let i = 0; i < body.length; i++) if (SEXTETS[body.charCodeAt(i)] >= 0) count++;
  return count % 4 !== 1;
}

/** Text in `charset`; with none, or one that is not known, UTF-8 or else windows-1252. */
export function charsetDecoded(bytes: Uint8Array, charset: string | undefined): string {
  try {
    if (charset) return new TextDecoder(charset.trim()).decode(bytes);
  } catch {
    // The name is not a charset.
  }
  const text = new TextDecoder().decode(bytes);
  // The bytes can end inside a character: they are the first part of the message. A loop, as a
  // regular expression for the end tries again from each of a long run of them.
  let end = text.length;
  while (end > 0 && text[end - 1] === "\ufffd") end--;
  const broken = text.indexOf("\ufffd");
  return broken >= 0 && broken < end ? new TextDecoder("windows-1252").decode(bytes) : text;
}

/** Text that a header field is made of: encoded words can hide line ends and other control characters. */
export function oneLine(text: string): string {
  return text.replace(/[\x00-\x1f\x7f]+/g, " ");
}

/** The text of bytes that are all in `charset`, or null. */
export function exactText(bytes: Uint8Array, charset: string | undefined): string | null {
  try {
    return new TextDecoder(charset?.trim() || "utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** A header value with its encoded words (RFC 2047) as text. White space between two words is not text. */
export function wordsDecoded(value: string): string {
  return value.replace(/=\?[^?\s]{1,80}\?[BbQq]\?[^?\s]*\?=(?:\s+=\?[^?\s]{1,80}\?[BbQq]\?[^?\s]*\?=)*/g, (run) => {
    const chunks: { charset: string; bytes: string }[] = [];
    for (const [, charset, encoding, text] of run.matchAll(/=\?([^?\s]+)\?([BbQq])\?([^?\s]*)\?=/g)) {
      const name = charset.replace(/\*.*$/, "").toLowerCase();
      const bytes = binary(encoding.toLowerCase() === "b" ? base64(text) : quotedPrintable(text.replaceAll("_", " ")));
      const last = chunks.at(-1);
      // Some programs split a character between two words.
      if (last?.charset === name) last.bytes += bytes;
      else chunks.push({ charset: name, bytes });
    }
    return chunks.map((c) => charsetDecoded(unbinary(c.bytes), c.charset)).join("");
  });
}
