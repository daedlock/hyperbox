// A small reader for the XML of a WebDAV request, which anybody could have written: no DTD, only
// the five entities of XML and character references, and a limit for the depth and the number of
// elements. And the way to write text in an answer.

export const DAV = "DAV:";
export const CALDAV = "urn:ietf:params:xml:ns:caldav";
export const CALENDARSERVER = "http://calendarserver.org/ns/";

const MAX_DEPTH = 32;
const MAX_ELEMENTS = 20_000;
const MAX_ATTRIBUTES = 32;

export interface Name {
  ns: string;
  local: string;
}

export interface Element extends Name {
  /** The attributes without a namespace. */
  attributes: Map<string, string>;
  children: Element[];
  text: string;
}

/** An element that is not closed yet: its name in the text, and the prefixes that it can use. */
interface Open {
  element: Element;
  name: string;
  prefixes: Map<string, string>;
}

const NAME = String.raw`[\p{L}_][\p{L}\p{M}\p{N}_.\-]*`;
const QNAME = `(?:${NAME}:)?${NAME}`;
const TAG = new RegExp(String.raw`<(${QNAME})((?:\s+${QNAME}\s*=\s*(?:"[^"<]*"|'[^'<]*'))*)\s*(/?)>`, "uy");
const END = new RegExp(String.raw`</(${QNAME})\s*>`, "uy");
const ATTRIBUTE = new RegExp(String.raw`(${QNAME})\s*=\s*(?:"([^"]*)"|'([^']*)')`, "gu");
const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
/** What XML 1.0 does not allow, also as a character reference. */
const FORBIDDEN = /[\0-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;

/** The root element, or null for a text that is not XML, or more of it than a request needs. */
export function parse(source: string): Element | null {
  if (FORBIDDEN.test(source)) return null;
  const text = source.replace(/\r\n?/g, "\n");
  const open: Open[] = [];
  let root: Element | null = null;
  let count = 0;
  for (let at = 0; at < text.length; ) {
    const next = text.indexOf("<", at);
    if (next !== at) {
      const data = text.slice(at, next < 0 ? undefined : next);
      const plain = unescaped(data);
      if (plain === null || (open.length === 0 && plain.trim() !== "")) return null;
      if (open.length > 0) open[open.length - 1].element.text += plain;
      if (next < 0) break;
      at = next;
    }
    const skipped = skip(text, at);
    if (skipped) {
      if (skipped.data !== undefined) {
        if (open.length === 0) return null;
        open[open.length - 1].element.text += skipped.data;
      }
      at = skipped.end;
      continue;
    }
    END.lastIndex = TAG.lastIndex = at;
    const end = END.exec(text);
    if (end) {
      if (open.pop()?.name !== end[1]) return null;
      at = END.lastIndex;
      continue;
    }
    const tag = TAG.exec(text);
    const parent = open.at(-1);
    if (!tag || (!parent && root) || ++count > MAX_ELEMENTS || open.length >= MAX_DEPTH) return null;
    const started = element(tag[1], tag[2], parent?.prefixes ?? new Map([["xml", "http://www.w3.org/XML/1998/namespace"]]));
    if (!started) return null;
    if (parent) parent.element.children.push(started.element);
    else root = started.element;
    if (!tag[3]) open.push(started);
    at = TAG.lastIndex;
  }
  return open.length === 0 ? root : null;
}

/** A comment, an instruction or a CDATA section at `at`. A DTD is none of them, so it is no tag either. */
function skip(text: string, at: number): { end: number; data?: string } | null {
  for (const [start, stop] of [["<!--", "-->"], ["<?", "?>"], ["<![CDATA[", "]]>"]]) {
    if (!text.startsWith(start, at)) continue;
    const from = at + start.length;
    const to = text.indexOf(stop, from);
    if (to < 0) return null;
    return { end: to + stop.length, data: start === "<![CDATA[" ? text.slice(from, to) : undefined };
  }
  return null;
}

function element(name: string, source: string, inherited: Map<string, string>): Open | null {
  const written = new Map<string, string>();
  for (const [, key, double, single] of source.matchAll(ATTRIBUTE)) {
    const value = unescaped(double ?? single);
    if (value === null || written.has(key) || written.size >= MAX_ATTRIBUTES) return null;
    written.set(key, value);
  }
  let prefixes = inherited;
  const attributes = new Map<string, string>();
  for (const [key, value] of written) {
    if (key === "xmlns" || key.startsWith("xmlns:")) {
      if (prefixes === inherited) prefixes = new Map(inherited);
      prefixes.set(key.slice(6), value);
    } else if (!key.includes(":")) {
      attributes.set(key, value);
    }
  }
  const colon = name.indexOf(":");
  const ns = prefixes.get(name.slice(0, Math.max(colon, 0))) ?? (colon < 0 ? "" : null);
  if (ns === null) return null;
  return { element: { ns, local: name.slice(colon + 1), attributes, children: [], text: "" }, name, prefixes };
}

/** The text with its references replaced; null when one is not known. */
function unescaped(text: string): string | null {
  if (!text.includes("&")) return text;
  let known = true;
  const plain = text.replace(/&([^&;]*);?/g, (whole, name: string) => {
    const code = /^#(?:x([0-9a-f]{1,6})|(\d{1,7}))$/i.exec(name);
    const number = code ? parseInt(code[1] ?? code[2], code[1] ? 16 : 10) : 0;
    const value = code ? (number <= 0x10ffff ? String.fromCodePoint(number) : "\0") : Object.hasOwn(ENTITIES, name) ? ENTITIES[name] : "\0";
    if (!whole.endsWith(";") || FORBIDDEN.test(value)) known = false;
    return value;
  });
  return known ? plain : null;
}

export const isNamed = (e: Name, ns: string, local: string) => e.ns === ns && e.local === local;

export const child = (e: Element, ns: string, local: string) => e.children.find((c) => isNamed(c, ns, local));

/** Text for an element or an attribute. A reader makes a line feed of a carriage return, so that one goes as a reference. */
export function escaped(text: string): string {
  return text.replace(/[&<>"\r]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "\r": "&#13;" })[c]!);
}
