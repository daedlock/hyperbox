// A fake CalDAV server: discovery, a calendar without free-busy-query (so the service lists
// events and reads them), and PUT/DELETE of event resources.

import { serve } from "./http.ts";
import type { Request } from "./http.ts";

export const DAV_USER = "host@example.com";
export const DAV_PASS = "secret-pass";

export interface FakeCaldav {
  url: string;
  calls: { method: string; path: string; body: string }[];
  /** Event resources of /dav/calendars/work/, by path. */
  resources: Map<string, string>;
  close(): Promise<void>;
}

const multistatus = (inner: string) => ({
  status: 207,
  headers: { "content-type": "application/xml; charset=utf-8" },
  body: `<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">${inner}</d:multistatus>`,
});

const response = (href: string, props: string) => `<d:response><d:href>${href}</d:href><d:propstat><d:prop>${props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`;

const escapeXml = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

export async function startFakeCaldav(): Promise<FakeCaldav> {
  const fake = { calls: [] as FakeCaldav["calls"], resources: new Map<string, string>() };
  const expected = `Basic ${Buffer.from(`${DAV_USER}:${DAV_PASS}`).toString("base64")}`;

  function handle(req: Request) {
    fake.calls.push({ method: req.method, path: req.path, body: req.body });
    if (req.headers.authorization !== expected) return { status: 401, headers: { "www-authenticate": 'Basic realm="dav"' } };
    if (req.method === "PROPFIND" && req.path === "/dav/") {
      return multistatus(response("/dav/", "<d:current-user-principal><d:href>/dav/principal/</d:href></d:current-user-principal><d:resourcetype><d:collection/></d:resourcetype>"));
    }
    if (req.method === "PROPFIND" && req.path === "/dav/principal/") {
      return multistatus(response("/dav/principal/", "<c:calendar-home-set><d:href>/dav/calendars/</d:href></c:calendar-home-set>"));
    }
    if (req.method === "PROPFIND" && req.path === "/dav/calendars/") {
      return multistatus(
        response("/dav/calendars/", "<d:resourcetype><d:collection/></d:resourcetype>") +
          response(
            "/dav/calendars/work/",
            '<d:displayname>Work</d:displayname><d:resourcetype><d:collection/><c:calendar/></d:resourcetype><c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set><d:current-user-privilege-set><d:privilege><d:write/></d:privilege></d:current-user-privilege-set>',
          ) +
          response("/dav/calendars/tasks/", '<d:displayname>Tasks</d:displayname><d:resourcetype><d:collection/><c:calendar/></d:resourcetype><c:supported-calendar-component-set><c:comp name="VTODO"/></c:supported-calendar-component-set>'),
      );
    }
    if (req.method === "REPORT" && req.path === "/dav/calendars/work/") {
      if (req.body.includes("free-busy-query")) return { status: 501 };
      return multistatus([...fake.resources].map(([href, ics]) => response(href, `<c:calendar-data>${escapeXml(ics)}</c:calendar-data>`)).join(""));
    }
    if (req.path.startsWith("/dav/calendars/work/") && req.path.endsWith(".ics")) {
      if (req.method === "PUT") {
        const created = !fake.resources.has(req.path);
        fake.resources.set(req.path, req.body);
        return { status: created ? 201 : 204 };
      }
      if (req.method === "DELETE") return { status: fake.resources.delete(req.path) ? 204 : 404 };
    }
    return { status: 404 };
  }

  const server = await serve(handle);
  return Object.assign(fake, server);
}
