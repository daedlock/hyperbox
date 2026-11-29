// CalDAV (RFC 4791) with Basic auth: discovery, busy times, and the service's own events.

import type { Busy, Interval } from "../availability.ts";
import { busyFromFreeBusy, busyFromIcs, icsCalendar } from "./ics.ts";
import { all, first, parseXml, textOf } from "./xml.ts";
import type { XmlNode } from "./xml.ts";
import { CalendarError, transient } from "./types.ts";
import type { CalendarClient, CalendarInfo, EventDraft, Written } from "./types.ts";
import { icsStamp } from "../time.ts";

export interface CaldavSecret {
  url: string;
  username: string;
  password: string;
}

const TIMEOUT = 15_000;
const XML = "application/xml; charset=utf-8";
const DAV_NS = 'xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"';

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function basic(user: string, pass: string): string {
  const bytes = new TextEncoder().encode(`${user}:${pass}`);
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return `Basic ${btoa(s)}`;
}

function range(r: Interval): string {
  return `start="${icsStamp(r.start)}" end="${icsStamp(r.end)}"`;
}

function asCollection(u: string): string {
  return u.endsWith("/") ? u : `${u}/`;
}

export function caldavClient(secret: CaldavSecret, opts: { zone: string; self: string | null }): CalendarClient {
  const origin = new URL(secret.url).origin;
  const auth = basic(secret.username, secret.password);

  /** A URL on the server: hrefs from the server or the app may not point anywhere else. */
  function resolve(href: string): string {
    let u: URL;
    try {
      u = new URL(href, secret.url);
    } catch {
      throw new CalendarError("rejected", "The calendar address is not valid.");
    }
    if (u.origin !== origin) throw new CalendarError("rejected", "The calendar is on another server.");
    return u.toString();
  }

  /** One request: same-server redirects followed, one retry on a network error, 429 or 5xx. */
  async function request(method: string, url: string, body?: string, headers: Record<string, string> = {}): Promise<Response> {
    let target = resolve(url);
    for (let hop = 0, attempt = 0; hop < 4; ) {
      let res: Response;
      try {
        res = await fetch(target, {
          method,
          body,
          redirect: "manual",
          headers: { authorization: auth, ...(body ? { "content-type": headers["content-type"] ?? XML } : {}), ...headers },
          signal: AbortSignal.timeout(TIMEOUT),
        });
      } catch {
        if (attempt++ === 0) {
          await sleep(300);
          continue;
        }
        throw new CalendarError("unreachable", "The calendar server cannot be reached.");
      }
      if ([301, 302, 307, 308].includes(res.status) && res.headers.get("location")) {
        target = resolve(res.headers.get("location") as string);
        hop++;
        continue;
      }
      if (transient(res.status) && attempt++ === 0) {
        await res.body?.cancel();
        await sleep(300);
        continue;
      }
      if (res.status === 401) {
        await res.body?.cancel();
        throw new CalendarError("auth", "The calendar server refused the login.");
      }
      if (transient(res.status)) {
        await res.body?.cancel();
        throw new CalendarError("unreachable", "The calendar server is not answering.");
      }
      return res;
    }
    throw new CalendarError("rejected", "The calendar server redirects too often.");
  }

  async function multistatus(res: Response): Promise<XmlNode[]> {
    if (res.status !== 207) {
      await res.body?.cancel();
      throw new CalendarError("rejected", `The calendar server answered ${res.status}.`);
    }
    return all(parseXml(await res.text()), "response");
  }

  function propfind(url: string, depth: "0" | "1", props: string): Promise<Response> {
    return request("PROPFIND", url, `<?xml version="1.0" encoding="utf-8"?><d:propfind ${DAV_NS}><d:prop>${props}</d:prop></d:propfind>`, { depth });
  }

  /** The calendar home: named by the URL itself, by its principal, or the URL is the home. */
  async function home(): Promise<string> {
    const hrefIn = (node: XmlNode | undefined, name: string) => {
      const n = node && first(node, name);
      return n ? textOf(first(n, "href")) : "";
    };
    const [r] = await multistatus(await propfind(secret.url, "0", "<d:current-user-principal/><c:calendar-home-set/><d:resourcetype/>"));
    const direct = hrefIn(r, "calendar-home-set");
    if (direct) return resolve(direct);
    const principal = hrefIn(r, "current-user-principal");
    if (principal) {
      const [p] = await multistatus(await propfind(principal, "0", "<c:calendar-home-set/>"));
      const viaPrincipal = hrefIn(p, "calendar-home-set");
      if (viaPrincipal) return resolve(viaPrincipal);
    }
    return resolve(secret.url);
  }

  async function busyOne(href: string, r: Interval): Promise<Busy[]> {
    const fb = await request("REPORT", href, `<?xml version="1.0" encoding="utf-8"?><c:free-busy-query ${DAV_NS}><c:time-range ${range(r)}/></c:free-busy-query>`, { depth: "1" });
    if (fb.status === 200 && (fb.headers.get("content-type") ?? "").includes("text/calendar")) return busyFromFreeBusy(await fb.text(), r);
    await fb.body?.cancel();
    // Servers without free-busy-query: list the events and read them.
    const query = `<?xml version="1.0" encoding="utf-8"?><c:calendar-query ${DAV_NS}><d:prop><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range ${range(r)}/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>`;
    const out: Busy[] = [];
    for (const resp of await multistatus(await request("REPORT", href, query, { depth: "1" }))) {
      for (const data of all(resp, "calendar-data")) {
        try {
          out.push(...busyFromIcs(data.text, r, opts));
        } catch {
          // An oversized or broken resource must not hide the busy times of the others.
        }
      }
    }
    return out;
  }

  async function put(href: string, draft: EventDraft): Promise<Written> {
    const body = icsCalendar(
      {
        uid: `hyperbox-${draft.bookingId}`,
        sequence: draft.sequence,
        start: draft.start,
        end: draft.end,
        summary: draft.summary,
        description: draft.description,
        location: draft.location,
        organizer: draft.organizer,
        attendees: draft.attendees,
        bookingId: draft.bookingId,
        url: null,
        status: "CONFIRMED",
        stamp: Date.now(),
      },
      null,
    );
    const res = await request("PUT", href, body, { "content-type": "text/calendar; charset=utf-8" });
    await res.body?.cancel();
    if (!res.ok) throw new CalendarError("rejected", `The calendar server answered ${res.status}.`);
    return { eventId: href, meetLink: null };
  }

  return {
    async check() {
      await home();
    },

    async listCalendars() {
      const out: CalendarInfo[] = [];
      const props = "<d:displayname/><d:resourcetype/><c:supported-calendar-component-set/><d:current-user-privilege-set/>";
      for (const r of await multistatus(await propfind(await home(), "1", props))) {
        const href = textOf(first(r, "href"));
        const type = first(r, "resourcetype");
        if (!href || !type || !first(type, "calendar")) continue;
        const comps = all(r, "comp").map((c) => (c.attrs.name ?? "").toUpperCase());
        if (comps.length && !comps.includes("VEVENT")) continue;
        const privileges = first(r, "current-user-privilege-set");
        const writable = !privileges || ["write", "write-content", "all"].some((p) => first(privileges, p));
        const url = resolve(href);
        out.push({ remoteId: url, name: textOf(first(r, "displayname")) || decodeURIComponent(url.split("/").filter(Boolean).pop() ?? url), primary: false, writable });
      }
      return out;
    },

    async busy(ids, r) {
      return (await Promise.all(ids.map((id) => busyOne(asCollection(resolve(id)), r)))).flat();
    },

    async create(calendarId, draft) {
      return put(`${asCollection(resolve(calendarId))}hyperbox-${encodeURIComponent(draft.bookingId)}.ics`, draft);
    },

    async update(_calendarId, eventId, draft) {
      return put(resolve(eventId), draft);
    },

    async remove(_calendarId, eventId) {
      const res = await request("DELETE", resolve(eventId));
      await res.body?.cancel();
      if (!res.ok && res.status !== 404 && res.status !== 410) throw new CalendarError("rejected", `The calendar server answered ${res.status}.`);
    },
  };
}
