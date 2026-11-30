// The pages: one static shell (web/index.html) for every page route, with the title, the
// Open Graph tags and the route's first JSON answer put in, so the first paint needs no request.

import { escapeHtml, scriptJson } from "../html.ts";
import { isDev } from "../env.ts";
import type { Env } from "../env.ts";
import { HttpError, notFound } from "../http.ts";
import { randomId } from "../ids.ts";
import type { Route, Router } from "../router.ts";
import { turnstileSiteKey } from "../turnstile.ts";
import { bookingAnswer, eventAnswer, hostAnswer, singleAnswer } from "./public.ts";

const FALLBACK_SHELL = '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><!--HEAD--></head><body><!--BOOT--></body></html>';

let cachedShell: string | null = null;

async function shell(env: Env, url: URL): Promise<string> {
  if (cachedShell && !isDev(env)) return cachedShell;
  const res = await env.ASSETS.fetch(new Request(new URL("/", url)));
  const text = res.ok ? await res.text() : FALLBACK_SHELL;
  if (res.ok) cachedShell = text;
  return text;
}

interface Meta {
  title: string;
  description: string;
  image: string | null;
  index: boolean;
}

function headTags(m: Meta, url: URL): string {
  const attr = escapeHtml;
  const description = m.description.replace(/\s+/g, " ").trim().slice(0, 200);
  const tags = [
    `<title>${attr(m.title)}</title>`,
    `<meta name="description" content="${attr(description)}">`,
    `<meta property="og:type" content="website">`,
    `<meta property="og:site_name" content="Hyperbox">`,
    `<meta property="og:title" content="${attr(m.title)}">`,
    `<meta property="og:description" content="${attr(description)}">`,
    `<meta property="og:url" content="${attr(url.origin + url.pathname)}">`,
    `<meta name="twitter:card" content="summary">`,
  ];
  if (m.image) tags.push(`<meta property="og:image" content="${attr(m.image)}">`);
  if (!m.index) tags.push(`<meta name="robots" content="noindex, nofollow">`);
  return tags.join("\n");
}

function securityHeaders(nonce: string, https: boolean): Headers {
  const h = new Headers({
    "content-type": "text/html; charset=utf-8",
    "cache-control": "no-store",
    // Pages are embedded on hosts' sites (?embed=1), so any site may frame them.
    "content-security-policy": [
      "default-src 'self'",
      // Turnstile (src/turnstile.ts) loads its script and runs its check in a frame.
      `script-src 'self' 'nonce-${nonce}' https://challenges.cloudflare.com`,
      "frame-src https://challenges.cloudflare.com",
      "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com",
      "font-src 'self' https://fonts.gstatic.com",
      "img-src 'self' https: data:",
      "connect-src 'self'",
      "frame-ancestors *",
      "base-uri 'none'",
      "form-action 'self'",
      "object-src 'none'",
    ].join("; "),
    "x-content-type-options": "nosniff",
    // Manage links carry their token in the path; no other site may see it.
    "referrer-policy": "no-referrer",
    "permissions-policy": "camera=(), microphone=(), geolocation=(), payment=()",
  });
  if (https) h.set("strict-transport-security", "max-age=31536000; includeSubDomains");
  return h;
}

/** The page kinds of the web app's router; __BOOT__ is { route, status, data } with data the API answer. */
type PageRoute = "profile" | "event" | "single" | "booking" | "not_found";

async function page(r: Route, route: PageRoute, load: () => Promise<{ data: unknown; meta: Meta }>): Promise<Response> {
  let status = 200;
  let data: unknown;
  let meta: Meta;
  try {
    ({ data, meta } = await load());
  } catch (e) {
    if (!(e instanceof HttpError)) throw e;
    status = e.status;
    data = e.body();
    meta = { title: "This link no longer works · Hyperbox", description: e.message, image: null, index: false };
  }
  const nonce = randomId(16);
  const early = status === 200 && route === "event" ? earlySlots(data as EventData) : "";
  const html = (await shell(r.env, r.url))
    .replace(/<script\b/g, `<script nonce="${nonce}"`)
    .replace("<!--HEAD-->", () => headTags(meta, r.url) + preloads(route))
    .replace("<!--BOOT-->", () => `<script nonce="${nonce}">window.__SITE__=${scriptJson(https(r.env.SITE_URL ?? null))};window.__TURNSTILE__=${scriptJson(turnstileSiteKey(r.env))};window.__BOOT__=${scriptJson({ route, status, data })}${early}</script>`);
  return new Response(html, { status, headers: securityHeaders(nonce, r.url.protocol === "https:") });
}

/** The modules each page needs, fetched at once instead of one import level at a time. */
const MODULES: Record<PageRoute, string[]> = {
  profile: ["/lib/dom.js", "/lib/i18n.js", "/lib/api.js", "/lib/tz.js", "/views/profile.js"],
  event: ["/lib/dom.js", "/lib/i18n.js", "/lib/api.js", "/lib/tz.js", "/views/event.js", "/views/picker.js", "/views/tzpicker.js"],
  single: ["/lib/dom.js", "/lib/i18n.js", "/lib/api.js", "/lib/tz.js", "/views/event.js", "/views/picker.js", "/views/tzpicker.js"],
  booking: ["/lib/dom.js", "/lib/i18n.js", "/lib/api.js", "/lib/tz.js", "/views/booking.js"],
  not_found: [],
};

const preloads = (route: PageRoute) => ["/app.js", ...MODULES[route]].map((m) => `<link rel="modulepreload" href="${m}">`).join("");

interface EventData {
  host: { slug: string };
  eventType: { slug: string; durations: number[]; defaultDuration: number };
}

/**
 * Starts the first slots request while the app's modules load. It builds the URL the picker asks
 * for on a plain link (this month in the visitor's zone, the default length); a link with its own
 * date, zone or length skips it, and a URL that does not match is never used.
 */
function earlySlots(d: EventData): string {
  const base = `/api/public/hosts/${encodeURIComponent(d.host.slug)}/${encodeURIComponent(d.eventType.slug)}/slots?`;
  const duration = d.eventType.defaultDuration || d.eventType.durations[0];
  return `;(()=>{try{const q=new URLSearchParams(location.search);for(const k of ["start","pick","date","month","tz","duration","single","reschedule"])if(q.has(k))return;const tz=Intl.DateTimeFormat().resolvedOptions().timeZone||"UTC";const p={};for(const x of new Intl.DateTimeFormat("en-CA",{timeZone:tz,year:"numeric",month:"2-digit"}).formatToParts(new Date()))p[x.type]=x.value;const y=+p.year,m=+p.month,mm=String(m).padStart(2,"0"),last=String(new Date(Date.UTC(y,m,0)).getUTCDate()).padStart(2,"0");const url=${scriptJson(base)}+new URLSearchParams({from:y+"-"+mm+"-01",to:y+"-"+mm+"-"+last,tz,duration:${JSON.stringify(String(duration))}});window.__PREFETCH__={url,res:fetch(url,{headers:{accept:"application/json"}})}}catch{}})()`;
}

const https = (u: string | null) => (u && u.startsWith("https://") ? u : null);

export function webRoutes(router: Router): void {
  router
    .on("GET", "/", async (r) => {
      const site = https(r.env.SITE_URL);
      return site ? Response.redirect(site, 302) : missingPage(r);
    })
    .on("GET", "/embed.js", async (r) => {
      const res = await r.env.ASSETS.fetch(r.req);
      const out = new Response(res.body, res);
      out.headers.set("access-control-allow-origin", "*");
      return out;
    })
    .on("GET", "/booking/:token", (r) =>
      page(r, "booking", async () => {
        const data = await bookingAnswer(r.env, r.params.token, r.now);
        return { data, meta: { title: `${data.booking.eventType.title} · Your booking`, description: `Your booking with ${data.booking.host.name}.`, image: null, index: false } };
      }),
    )
    .on("GET", "/s/:token", (r) =>
      page(r, "single", async () => {
        const data = await singleAnswer(r.env, r.params.token);
        return { data, meta: { title: `${data.eventType.title} · ${data.host.name}`, description: data.eventType.description || `Book ${data.eventType.title} with ${data.host.name}.`, image: https(data.host.avatarUrl), index: false } };
      }),
    )
    .on("GET", "/:slug", (r) =>
      page(r, "profile", async () => {
        const data = await hostAnswer(r.env, r.params.slug);
        return { data, meta: { title: `${data.host.name} · Book a time`, description: data.host.welcome || `Book a time with ${data.host.name}.`, image: https(data.host.avatarUrl), index: true } };
      }),
    )
    .on("GET", "/:slug/:eventSlug", (r) =>
      page(r, "event", async () => {
        const { secret, ...data } = await eventAnswer(r.env, r.params.slug, r.params.eventSlug);
        return { data, meta: { title: `${data.eventType.title} · ${data.host.name}`, description: data.eventType.description || `Book ${data.eventType.title} with ${data.host.name}.`, image: https(data.host.avatarUrl), index: !secret } };
      }),
    );
}

/** Any other page path: the shell with the "no longer works" state. */
export function missingPage(r: Route): Promise<Response> {
  return page(r, "not_found", async () => {
    throw notFound();
  });
}
