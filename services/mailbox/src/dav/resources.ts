// What there is under /dav/, and the properties of each thing: the person (the principal), the
// folder with the calendars (the home), the one calendar, and its events.

import type { Listed, Store } from "../store.ts";
import { CALDAV, CALENDARSERVER, DAV, escaped } from "./xml.ts";
import type { Name } from "./xml.ts";

const ROOT = "/dav/";
const PRINCIPAL = "/dav/principal/";
const HOME = "/dav/calendars/";
export const CALENDAR = "/dav/calendars/calendar/";

/** The largest event, in bytes. A row of a Durable Object has at most 2 MB. */
export const MAX_EVENT = 1024 * 1024;
const MAX_NAME = 255;

/** The reports of the calendar (report.ts). */
export const REPORTS: Name[] = [
  { ns: CALDAV, local: "calendar-multiget" },
  { ns: CALDAV, local: "calendar-query" },
  { ns: DAV, local: "sync-collection" },
];

export type Folder = typeof ROOT | typeof PRINCIPAL | typeof HOME | typeof CALENDAR;
export type Resource = { folder: Folder } | { event: string };

/** What a path names, whether it is there or not. Null for a path that names nothing here. */
export function resourceAt(path: string): Resource | null {
  const folder = [ROOT, PRINCIPAL, HOME, CALENDAR].find((f) => f === path || f === `${path}/`);
  if (folder) return { folder: folder as Folder };
  if (!path.startsWith(CALENDAR)) return null;
  const segment = path.slice(CALENDAR.length);
  let name: string;
  try {
    name = decodeURIComponent(segment);
  } catch {
    return null;
  }
  const isName = !segment.includes("/") && name.length <= MAX_NAME && /[^]\.ics$/i.test(name) && !/[\0-\x1f\x7f]/.test(name);
  return isName ? { event: name } : null;
}

export const hrefOf = (event: string) => CALENDAR + encodeURIComponent(event);

/** What is in a folder. */
export function inside(folder: Folder): Folder[] {
  return folder === ROOT ? [PRINCIPAL, HOME] : folder === HOME ? [CALENDAR] : [];
}

/** The version of the event with this last change. */
export const etagOf = (store: Store, changed: number) => `"${store.epoch}-${changed}"`;

/** The state of the calendar, or an earlier one. */
export const stateOf = (store: Store, seq = store.calendar().seq) => `${store.epoch}-${seq}`;

/** A sync token is a URI (RFC 6578 §4). */
export const tokenOf = (state: string) => `data:,${state}`;

/** The number in a token of this store, or null: another store's, one not reached yet, or one so old that a deletion since is not known any more. */
export function sinceOf(store: Store, token: string): number | null {
  const m = /^data:,([0-9a-f]+)-(\d{1,15})$/.exec(token);
  const { seq, forgotten } = store.calendar();
  const since = Number(m?.[2]);
  return m?.[1] === store.epoch && since <= seq && since >= forgotten ? since : null;
}

/** A property with its value as XML. */
export type Property = Name & { value: string };

const d = (local: string, value = ""): Property => ({ ns: DAV, local, value });
const c = (local: string, value = ""): Property => ({ ns: CALDAV, local, value });
const href = (path: string) => `<d:href>${escaped(path)}</d:href>`;
const privileges = (...names: string[]) => d("current-user-privilege-set", names.map((name) => `<d:privilege><d:${name}/></d:privilege>`).join(""));

const EVERYWHERE = [d("current-user-principal", href(PRINCIPAL))];
const READ = [...EVERYWHERE, privileges("read", "read-current-user-privilege-set")];
const WRITE = [...EVERYWHERE, privileges("read", "read-current-user-privilege-set", "write-content", "bind", "unbind")];

export function propertiesOf(folder: Folder, store: Store, address: string): Property[] {
  switch (folder) {
    case ROOT:
      return [d("resourcetype", "<d:collection/>"), ...READ];
    case PRINCIPAL:
      return [
        d("resourcetype", "<d:collection/><d:principal/>"),
        d("displayname", escaped(address)),
        d("principal-URL", href(PRINCIPAL)),
        c("calendar-home-set", href(HOME)),
        // The addresses by which an app knows the person among the guests of an event.
        c("calendar-user-address-set", href(`mailto:${address}`)),
        ...READ,
      ];
    case HOME:
      return [d("resourcetype", "<d:collection/>"), ...READ];
    case CALENDAR: {
      const state = stateOf(store);
      return [
        d("resourcetype", "<d:collection/><c:calendar/>"),
        d("displayname", "Calendar"),
        d("sync-token", tokenOf(state)),
        { ns: CALENDARSERVER, local: "getctag", value: state },
        d("supported-report-set", REPORTS.map(({ ns, local }) => `<d:supported-report><d:report><${ns === DAV ? "d" : "c"}:${local}/></d:report></d:supported-report>`).join("")),
        c("supported-calendar-component-set", '<c:comp name="VEVENT"/>'),
        c("supported-calendar-data", '<c:calendar-data content-type="text/calendar" version="2.0"/>'),
        c("supported-collation-set", ["i;ascii-casemap", "i;octet"].map((name) => `<c:supported-collation>${name}</c:supported-collation>`).join("")),
        c("max-resource-size", String(MAX_EVENT)),
        ...WRITE,
      ];
    }
  }
}

export function propertiesOfEvent(event: Listed, store: Store): Property[] {
  return [
    d("resourcetype"),
    d("getetag", escaped(etagOf(store, event.changed))),
    d("getcontenttype", "text/calendar; charset=utf-8; component=VEVENT"),
    d("getcontentlength", String(event.size)),
    ...WRITE,
  ];
}
