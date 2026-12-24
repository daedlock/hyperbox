// The reports of the calendar: the changes since a token (RFC 6578), the events with these hrefs,
// and the events that a filter wants (RFC 4791 §7.8, §7.9).

import type { Listed, Store } from "../store.ts";
import { bound } from "./ical.ts";
import { broken, gone, multistatus, response, wantedBy, wants } from "./multistatus.ts";
import type { Wanted } from "./multistatus.ts";
import { hrefOf, propertiesOfEvent, resourceAt, sinceOf, stateOf, tokenOf } from "./resources.ts";
import { CALDAV, child, DAV, escaped, isNamed } from "./xml.ts";
import type { Element } from "./xml.ts";

export function report(e: Element, store: Store, url: URL): Response {
  const wanted = wantedBy(e) ?? [];
  if (!isWholeEvent(e)) return broken(403, "c:supported-calendar-data");
  if (isNamed(e, DAV, "sync-collection")) return sync(e, store, wanted);
  if (isNamed(e, CALDAV, "calendar-multiget")) return multistatus(named(e, store, wanted, url));
  if (isNamed(e, CALDAV, "calendar-query")) return query(e, store, wanted);
  return broken(403, "d:supported-report");
}

/** The calendar gives an event as it came. `expand` asks for its dates, and an app that gets the rule in their place would show it wrong. */
function isWholeEvent(e: Element): boolean {
  const data = child(e, DAV, "prop")?.children.find((p) => isNamed(p, CALDAV, "calendar-data"));
  const { attributes } = data ?? { attributes: new Map<string, string>() };
  return !(data && child(data, CALDAV, "expand")) && (attributes.get("content-type") ?? "text/calendar") === "text/calendar" && (attributes.get("version") ?? "2.0") === "2.0";
}

function sync(e: Element, store: Store, wanted: Wanted): Response {
  const token = child(e, DAV, "sync-token")?.text.trim() ?? "";
  const since = token === "" ? 0 : sinceOf(store, token);
  if (since === null) return broken(403, "d:valid-sync-token");
  const changed = token === "" ? store.events() : store.changedEvents(since);
  const limit = child(child(e, DAV, "limit") ?? e, DAV, "nresults")?.text.trim();
  // The answer is always whole (RFC 6578 §3.7).
  if (limit !== undefined && changed.length > Number(limit)) return broken(507, "d:number-of-matches-within-limits");
  return multistatus(listed(changed, store, wanted), `<d:sync-token>${escaped(tokenOf(stateOf(store)))}</d:sync-token>\n`);
}

/** Each href is written back as the client has it. */
function* named(e: Element, store: Store, wanted: Wanted, url: URL): Generator<string> {
  for (const { ns, local, text } of e.children) {
    if (ns !== DAV || local !== "href") continue;
    const href = text.trim();
    const at = URL.parse(href, url);
    const resource = at?.origin === url.origin ? resourceAt(at.pathname) : null;
    const event = resource && "event" in resource ? store.event(resource.event) : null;
    yield event ? shown(href, event, store, wanted, event.data) : gone(href);
  }
}

function* listed(events: Listed[], store: Store, wanted: Wanted): Generator<string> {
  const withData = wants(wanted, CALDAV, "calendar-data");
  for (const event of events) {
    const href = hrefOf(event.name);
    if (event.uid === null) {
      yield gone(href);
    } else if (!withData) {
      yield shown(href, event, store, wanted);
    } else {
      // The client reads slowly, and the event can have changed: its version and its text are of one moment.
      const now = store.event(event.name);
      yield now ? shown(href, now, store, wanted, now.data) : gone(href);
    }
  }
}

function shown(href: string, event: Listed, store: Store, wanted: Wanted, data?: string): string {
  const properties = propertiesOfEvent(event, store);
  if (data !== undefined && wants(wanted, CALDAV, "calendar-data")) properties.push({ ns: CALDAV, local: "calendar-data", value: escaped(data) });
  return response(href, properties, wanted);
}

function query(e: Element, store: Store, wanted: Wanted): Response {
  const events = matches(child(e, CALDAV, "filter"), store);
  return events instanceof Response ? events : multistatus(listed(events, store, wanted));
}

/**
 * The events that the filter wants. It can name the kind of component, one time range, and a text in
 * the uid. Each other filter is refused with its condition: an app then lists the calendar, which
 * is better than a list that is not what it asked for.
 */
function matches(filter: Element | undefined, store: Store): Listed[] | Response {
  const unknown = broken(403, "c:supported-filter");
  const calendar = filter && only(filter.children, "VCALENDAR");
  if (!calendar) return broken(403, "c:valid-filter");
  if (calendar.children.length === 0) return store.events();
  const component = only(calendar.children, null);
  if (!component) return unknown;
  let [after, before] = [-Infinity, Infinity];
  const tests: ((uid: string) => boolean)[] = [];
  for (const part of component.children) {
    if (isNamed(part, CALDAV, "time-range")) {
      const [start, end] = ["start", "end"].map((name) => part.attributes.get(name));
      const [from, to] = [start, end].map((value) => (value === undefined ? null : bound(value)));
      if ((start !== undefined && from === null) || (end !== undefined && to === null) || (from === null && to === null)) return broken(403, "c:valid-filter");
      after = Math.max(after, from ?? -Infinity);
      before = Math.min(before, to ?? Infinity);
      continue;
    }
    const [text, ...others] = part.children;
    const isUid = isNamed(part, CALDAV, "prop-filter") && part.attributes.get("name")?.toUpperCase() === "UID";
    if (!isUid || !text || others.length > 0 || !isNamed(text, CALDAV, "text-match")) return unknown;
    const collation = text.attributes.get("collation") ?? "i;ascii-casemap";
    if (!["i;ascii-casemap", "i;octet", "default"].includes(collation)) return broken(403, "c:supported-collation");
    const folded = (s: string) => (collation === "i;octet" ? s : s.replace(/[A-Z]/g, (letter) => letter.toLowerCase()));
    const wanted = folded(text.text);
    const negated = text.attributes.get("negate-condition") === "yes";
    tests.push((uid) => folded(uid).includes(wanted) !== negated);
  }
  // The calendar has events only.
  if (component.attributes.get("name")?.toUpperCase() !== "VEVENT") return [];
  return store.events(after, before).filter((event) => tests.every((test) => test(event.uid!)));
}

/** The one comp-filter in `parts`, when there is nothing else; `name`: the component that it must be for. */
function only(parts: Element[], name: string | null): Element | null {
  const [one, ...others] = parts;
  if (!one || others.length > 0 || !isNamed(one, CALDAV, "comp-filter")) return null;
  return name === null || one.attributes.get("name")?.toUpperCase() === name ? one : null;
}
