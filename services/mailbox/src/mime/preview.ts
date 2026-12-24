// The first words of a message, from the first part of its bytes. Hostile bytes give a poor
// preview, never an error; every loop is bounded.

import { binary, charsetDecoded, transferDecoded } from "./decode.ts";
import type { Field } from "./fields.ts";
import type { Entity } from "./parts.ts";
import { children, entity } from "./parts.ts";

/** The most characters of a preview (RFC 8621 §4.1.4). */
const PREVIEW_CHARS = 256;
/** Enough text to make a preview from: invisible characters and spaces go later. */
const TEXT_CHARS = 4096;
/** The most characters of one part that are decoded; HTML can start with a long style sheet. */
const PART_CHARS = 128 * 1024;
const MAX_DEPTH = 8;

export function preview(fields: Field[], body: Uint8Array): string {
  return tidy(textOf(entity(fields, binary(body)), 0));
}

function textOf(part: Entity, depth: number): string {
  if (part.attached) return "";
  if (part.type.startsWith("multipart/")) {
    if (depth === MAX_DEPTH) return "";
    const { parts } = children(part);
    // The plain text of an alternative says the same as its HTML, without the markup.
    if (part.type === "multipart/alternative") parts.sort((a, b) => Number(b.type === "text/plain") - Number(a.type === "text/plain"));
    for (const child of parts) {
      const text = textOf(child, depth + 1);
      if (tidy(text) !== "") return text;
    }
    return "";
  }
  if (part.type !== "text/plain" && part.type !== "text/html") return "";
  const text = charsetDecoded(transferDecoded(part.body.slice(0, PART_CHARS), part.encoding), part.params.get("charset"));
  return part.type === "text/html" ? htmlText(text) : text.slice(0, TEXT_CHARS);
}

/** Tags that stand inside a word; every other tag ends one. */
const INLINE = new Set(["a", "abbr", "b", "big", "code", "del", "em", "font", "i", "ins", "mark", "s", "small", "span", "strike", "strong", "sub", "sup", "u", "wbr"]);
/** Elements whose content is not text. */
const SILENT = new Set(["script", "style", "template", "title"]);

/** The text of simple HTML, one pass, up to the length a preview needs. */
function htmlText(html: string): string {
  // Only ASCII letters change, so an offset in one is the same offset in the other.
  const lower = html.replace(/[A-Z]+/g, (s) => s.toLowerCase());
  let out = "";
  let i = 0;
  while (i < html.length && out.length < TEXT_CHARS) {
    const lt = html.indexOf("<", i);
    // White space is most of some templates: it must not use up the length.
    out += entities(html.slice(i, Math.min(lt < 0 ? html.length : lt, i + TEXT_CHARS)).replace(/\s+/g, " "));
    if (lt < 0) break;
    const comment = html.startsWith("<!--", lt);
    const close = comment ? html.indexOf("-->", lt + 4) : html.indexOf(">", lt);
    if (close < 0) break;
    i = close + (comment ? 3 : 1);
    if (comment) continue;
    const name = /^[a-z][a-z0-9]*/.exec(lower.slice(lt + 1, lt + 20))?.[0] ?? "";
    if (SILENT.has(name)) {
      const end = lower.indexOf(`</${name}`, i);
      if (end < 0) break;
      i = end;
      continue;
    }
    const closing = /^\/([a-z][a-z0-9]*)/.exec(lower.slice(lt + 1, lt + 20))?.[1];
    if (!INLINE.has(closing ?? name) && !out.endsWith(" ")) out += " ";
  }
  return out;
}

const NAMED: Record<string, string> = {
  amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ", copy: "\u00a9", reg: "\u00ae", trade: "\u2122",
  hellip: "\u2026", mdash: "\u2014", ndash: "\u2013", lsquo: "\u2018", rsquo: "\u2019", ldquo: "\u201c", rdquo: "\u201d",
  laquo: "\u00ab", raquo: "\u00bb", bull: "\u2022", middot: "\u00b7", euro: "\u20ac", pound: "\u00a3",
  zwnj: "", zwj: "", shy: "",
};

function entities(text: string): string {
  return text.replace(/&(?:#(\d{1,7})|#[xX]([0-9a-fA-F]{1,6})|([a-zA-Z]{2,8}));?/g, (whole, dec?: string, hex?: string, name?: string) => {
    if (name) return Object.hasOwn(NAMED, name) ? NAMED[name] : whole;
    const code = dec ? parseInt(dec, 10) : parseInt(hex as string, 16);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
  });
}

/** One line of visible text: marketing mail pads its preview with invisible characters. */
function tidy(text: string): string {
  const line = text
    .slice(0, TEXT_CHARS)
    .replace(/[\u00ad\u034f\u061c\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff\ufffd]/g, "")
    .replace(/[\s\x00-\x1f\x7f-\x9f]+/g, " ")
    .trim()
    .toWellFormed();
  return Array.from(line).slice(0, PREVIEW_CHARS).join("");
}
