// The answers in XML: a multistatus (RFC 4918 §13) with a response for each thing, and an error
// that names the condition that a request breaks.

import type { Property } from "./resources.ts";
import { CALDAV, CALENDARSERVER, child, DAV, escaped, isNamed } from "./xml.ts";
import type { Element, Name } from "./xml.ts";

const START = '<?xml version="1.0" encoding="utf-8"?>\n';
const NAMESPACES = `xmlns:d="${DAV}" xmlns:c="${CALDAV}"`;
const PREFIXES: Record<string, string> = { [DAV]: "d", [CALDAV]: "c", [CALENDARSERVER]: "cs" };
/** What goes to the client at once, in characters. */
const CHUNK = 64 * 1024;

/** The properties that a request asks for: these ones, all with their values, or all names. */
export type Wanted = Name[] | "all" | "names";

/** What the element with `prop`, `allprop` or `propname` asks for; null when it has none of them. */
export function wantedBy(e: Element): Wanted | null {
  const prop = child(e, DAV, "prop");
  if (prop) return prop.children;
  if (child(e, DAV, "allprop")) return "all";
  return child(e, DAV, "propname") ? "names" : null;
}

export const wants = (wanted: Wanted, ns: string, local: string) => Array.isArray(wanted) && wanted.some((name) => isNamed(name, ns, local));

/** One thing with its properties. The ones that it does not have are named too. */
export function response(href: string, has: Property[], wanted: Wanted): string {
  let found: string[];
  let missing: string[] = [];
  if (wanted === "names") {
    found = has.map((p) => written(p, ""));
  } else if (wanted === "all") {
    // Only what RFC 4918 defines: the other ones are for a client that asks (RFC 4791 §5.2).
    found = has.filter((p) => p.ns === DAV && /^(resourcetype|displayname|get.*)$/.test(p.local)).map((p) => written(p, p.value));
  } else {
    const values = wanted.map((name) => ({ name, value: has.find((p) => isNamed(p, name.ns, name.local))?.value }));
    found = values.filter((v) => v.value !== undefined).map((v) => written(v.name, v.value!));
    missing = values.filter((v) => v.value === undefined).map((v) => written(v.name, ""));
  }
  const group = (properties: string[], status: string) => `<d:propstat><d:prop>${properties.join("")}</d:prop><d:status>HTTP/1.1 ${status}</d:status></d:propstat>`;
  const groups = (found.length > 0 || missing.length === 0 ? group(found, "200 OK") : "") + (missing.length > 0 ? group(missing, "404 Not Found") : "");
  return `<d:response><d:href>${escaped(href)}</d:href>${groups}</d:response>\n`;
}

/** Something that is not there, or not any more. */
export function gone(href: string): string {
  return `<d:response><d:href>${escaped(href)}</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>\n`;
}

function written({ ns, local }: Name, value: string): string {
  const prefix = PREFIXES[ns] ?? (ns === "" ? null : "x");
  const name = prefix === null ? local : `${prefix}:${local}`;
  const own = prefix === "x" ? ` xmlns:x="${escaped(ns)}"` : "";
  return value === "" ? `<${name}${own}/>` : `<${name}${own}>${value}</${name}>`;
}

/**
 * The answer with these responses. Each is made when the client is ready for it: a hundred large
 * events do not have to be in the memory at once.
 */
export function multistatus(responses: Iterator<string>, end = ""): Response {
  const encoder = new TextEncoder();
  let text = `${START}<d:multistatus ${NAMESPACES} xmlns:cs="${CALENDARSERVER}">\n`;
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      let last = false;
      while (!last && text.length < CHUNK) {
        const next = responses.next();
        last = next.done === true;
        text += last ? `${end}</d:multistatus>\n` : next.value;
      }
      controller.enqueue(encoder.encode(text));
      text = "";
      if (last) controller.close();
    },
  });
  return new Response(body, { status: 207, headers: { "content-type": "application/xml; charset=utf-8", "cache-control": "no-store" } });
}

/** An error with its condition (RFC 4918 §16), as an element with the prefix `d` or `c`. */
export function broken(status: number, condition: string, value = ""): Response {
  const body = `${START}<d:error ${NAMESPACES}>${value === "" ? `<${condition}/>` : `<${condition}>${value}</${condition}>`}</d:error>\n`;
  return new Response(body, { status, headers: { "content-type": "application/xml; charset=utf-8", "cache-control": "no-store" } });
}
