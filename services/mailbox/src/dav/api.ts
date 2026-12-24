// The calendar over CalDAV (RFC 4791): what Hyperbox needs, and what another calendar app needs to
// read and change events. No scheduling (RFC 6638): Hyperbox sends the invitations by mail.

import { json, mediaType, notFound, readBytes } from "../http.ts";
import type { Condition, Store } from "../store.ts";
import { described } from "./ical.ts";
import { broken, multistatus, response, wantedBy } from "./multistatus.ts";
import type { Wanted } from "./multistatus.ts";
import { report } from "./report.ts";
import { CALENDAR, etagOf, hrefOf, inside, MAX_EVENT, propertiesOf, propertiesOfEvent, resourceAt } from "./resources.ts";
import type { Folder, Resource } from "./resources.ts";
import { DAV, escaped, isNamed, parse } from "./xml.ts";
import type { Element } from "./xml.ts";

/** Room for 10,000 hrefs: more than an app asks for at once. */
const MAX_XML = 1024 * 1024;

export async function answer(req: Request, store: Store, address: string): Promise<Response> {
  const url = new URL(req.url);
  const resource = resourceAt(url.pathname);
  if (!resource) return notFound();
  const methods = methodsOf(resource);
  if (!methods.includes(req.method)) return json(405, { detail: "This cannot be done here." }, { allow: methods.join(", ") });
  switch (req.method) {
    case "OPTIONS":
      return new Response(null, { headers: { allow: methods.join(", "), dav: "1, 3, calendar-access" } });
    case "PROPFIND":
      return propfind(req, resource, store, address);
    case "REPORT": {
      const e = await xml(req);
      return e instanceof Response ? e : e ? report(e, store, url) : broken(400, "d:supported-report");
    }
  }
  const { event } = resource as { event: string };
  if (req.method === "PUT") return put(req, event, store);
  if (req.method === "DELETE") return remove(req, event, store);
  return get(req, event, store);
}

function methodsOf(resource: Resource): string[] {
  if ("event" in resource) return ["OPTIONS", "GET", "HEAD", "PUT", "DELETE", "PROPFIND"];
  return resource.folder === CALENDAR ? ["OPTIONS", "PROPFIND", "REPORT"] : ["OPTIONS", "PROPFIND"];
}

/** The root element of the request, null when it has no body, or the answer that refuses it. */
async function xml(req: Request): Promise<Element | null | Response> {
  const bytes = await readBytes(req, MAX_XML);
  if (!bytes) return json(413, { detail: "The request is too large." });
  if (bytes.length === 0) return null;
  const text = decoded(bytes);
  return (text !== null && parse(text)) || json(400, { detail: "The request is not XML that this calendar can read." });
}

async function propfind(req: Request, resource: Resource, store: Store, address: string): Promise<Response> {
  const e = await xml(req);
  if (e instanceof Response) return e;
  const wanted = e ? isNamed(e, DAV, "propfind") && wantedBy(e) : "all";
  if (!wanted) return json(400, { detail: "The request does not say which properties it wants." });
  if ("event" in resource) {
    const event = store.event(resource.event);
    return event ? multistatus([response(hrefOf(event.name), propertiesOfEvent(event, store), wanted)].values()) : notFound();
  }
  const depth = req.headers.get("depth");
  if (depth !== "0" && depth !== "1") return broken(403, "d:propfind-finite-depth");
  return multistatus(folders(resource.folder, depth === "1", store, address, wanted));
}

function* folders(folder: Folder, whole: boolean, store: Store, address: string, wanted: Wanted): Generator<string> {
  // The list is read before the first answer goes out, together with the state of the calendar.
  const events = whole && folder === CALENDAR ? store.events() : [];
  for (const one of whole ? [folder, ...inside(folder)] : [folder]) yield response(one, propertiesOf(one, store, address), wanted);
  for (const event of events) yield response(hrefOf(event.name), propertiesOfEvent(event, store), wanted);
}

function get(req: Request, name: string, store: Store): Response {
  const event = store.event(name);
  if (!event) return notFound();
  const headers = {
    etag: etagOf(store, event.changed),
    "cache-control": "private, no-cache",
    "x-content-type-options": "nosniff",
    "content-security-policy": "default-src 'none'; sandbox",
  };
  const condition = conditionOf(req, store);
  if (!condition(event.changed)) return new Response(null, { status: req.headers.has("if-match") ? 412 : 304, headers });
  const body = req.method === "HEAD" ? null : event.data;
  return new Response(body, { headers: { ...headers, "content-type": "text/calendar; charset=utf-8", "content-length": String(event.size) } });
}

async function put(req: Request, name: string, store: Store): Promise<Response> {
  if (!["", "text/calendar"].includes(mediaType(req.headers.get("content-type")))) return broken(403, "c:supported-calendar-data");
  const bytes = await readBytes(req, MAX_EVENT);
  if (!bytes) return broken(403, "c:max-resource-size");
  const data = decoded(bytes);
  const event = data === null ? "valid-calendar-data" : described(data);
  if (typeof event === "string") return broken(403, `c:${event}`);
  const done = store.putEvent(name, { ...event, data: data!, size: bytes.length }, conditionOf(req, store));
  if (done === "condition") return changedMeanwhile();
  if (done === "full") return broken(507, "d:quota-not-exceeded");
  if ("sameUid" in done) return broken(403, "c:no-uid-conflict", `<d:href>${escaped(hrefOf(done.sameUid))}</d:href>`);
  return new Response(null, { status: done.made ? 201 : 204, headers: { etag: etagOf(store, done.changed) } });
}

function remove(req: Request, name: string, store: Store): Response {
  const done = store.deleteEvent(name, conditionOf(req, store));
  return done === "deleted" ? new Response(null, { status: 204 }) : done === "gone" ? notFound() : changedMeanwhile();
}

const changedMeanwhile = () => json(412, { detail: "Another app changed this event." });

/** `If-Match` and `If-None-Match` (RFC 9110 §13.1). The store asks in the transaction of the change. */
function conditionOf(req: Request, store: Store): Condition {
  const [match, noneMatch] = ["if-match", "if-none-match"].map((name) => req.headers.get(name));
  const names = (list: string, changed: number | null, weak: string) =>
    changed !== null && (list.trim() === "*" || (list.match(/(?:W\/)?"[^"]*"/g) ?? []).some((tag) => tag.replace(weak, "") === etagOf(store, changed)));
  // A weak tag never matches in the first one, and does in the other.
  return (changed) => (match === null || names(match, changed, "")) && (noneMatch === null || !names(noneMatch, changed, "W/"));
}

/** The bytes as text, or null when they are not UTF-8. A mark at the start stays: the event goes back as it came. */
function decoded(bytes: Uint8Array): string | null {
  try {
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return null;
  }
}
