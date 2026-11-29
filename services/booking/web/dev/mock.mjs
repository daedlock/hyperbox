import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(__dirname, "..");
const PORT = Number(process.env.PORT || 8787);

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".json": "application/json; charset=utf-8",
  ".ics": "text/calendar; charset=utf-8",
};

const HOST = {
  slug: "hossam",
  name: "Hossam Saraya",
  email: "hossam@hyperbox.email",
  avatarUrl: null,
  welcome: "Pick a time that works for you. Everything shows in your local time zone.",
  timezone: "Europe/Berlin",
  brandColor: null,
};

const EVENT_TYPES = [
  {
    slug: "intro-call",
    title: "Intro call",
    description: "A quick conversation about your project, goals, and how we might work together.\nLearn more at https://hyperbox.email before we meet.",
    durations: [15, 30, 60],
    defaultDuration: 30,
    color: 1,
    secret: false,
    kind: "standard",
    horizonDays: 60,
    locations: [
      { kind: "meet", label: "Google Meet" },
      { kind: "phone_invitee", label: "Phone call · Hossam calls you" },
      { kind: "ask", label: "Your choice of place" },
    ],
    questions: [
      { id: "q1", label: "What would you like to discuss?", kind: "line", required: true },
      { id: "q2", label: "Any context or links to share ahead of time?", kind: "text", required: false },
      { id: "q3", label: "Team size", kind: "choice", required: true, options: ["Just me", "2–10", "11–50", "50+"] },
      { id: "q4", label: "Topics to cover", kind: "choices", required: false, options: ["Product", "Design", "Engineering", "Pricing"] },
      { id: "q5", label: "How did you hear about me?", kind: "select", required: false, options: ["Referral", "Email", "Website", "Other"] },
      { id: "q6", label: "Backup phone number", kind: "phone", required: false },
    ],
    allowGuests: true,
    maxGuests: 5,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: false,
    confirmationNote: "Looking forward to talking! Reply to the confirmation email if anything comes up.",
  },
  {
    slug: "office-hours",
    title: "Design office hours",
    description: "Small-group session for critiques, architecture reviews, and Q&A. Bring a link or prototype.",
    durations: [45],
    defaultDuration: 45,
    color: 2,
    secret: false,
    kind: "standard",
    horizonDays: 60,
    locations: [{ kind: "jitsi", label: "Jitsi video" }],
    questions: [
      { id: "q1", label: "What are you bringing to review?", kind: "line", required: true },
    ],
    allowGuests: false,
    maxGuests: 0,
    seats: 5,
    showSeatsLeft: true,
    requiresApproval: false,
    confirmationNote: "We start right on the hour. Join a couple minutes early to test audio.",
  },
  {
    slug: "advisory",
    title: "Advisory session",
    description: "Deep-dive 60-minute working session. Requests are reviewed before confirmation.",
    durations: [60],
    defaultDuration: 60,
    color: 3,
    secret: false,
    kind: "standard",
    horizonDays: 60,
    locations: [{ kind: "meet", label: "Google Meet" }],
    questions: [
      { id: "q1", label: "Brief agenda", kind: "text", required: true },
    ],
    allowGuests: true,
    maxGuests: 3,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: true,
    confirmationNote: "Once confirmed, the Google Meet link will appear here and in your email.",
  },
  {
    slug: "coffee",
    title: "Coffee in Berlin",
    description: "Unlisted link for folks in town. Grab a flat white and catch up.",
    durations: [30],
    defaultDuration: 30,
    color: 4,
    secret: true,
    kind: "standard",
    horizonDays: 60,
    locations: [{ kind: "address", label: "Bonanza Coffee, Adalbertstraße 70, Berlin" }],
    questions: [],
    allowGuests: true,
    maxGuests: 2,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: false,
    confirmationNote: "Look for me near the window table.",
  },
  {
    slug: "quick-sync",
    title: "Quick sync (one-off)",
    description: "A few hand-picked times for a one-time sync. This link closes once booked.",
    durations: [20],
    defaultDuration: 20,
    color: 1,
    secret: true,
    kind: "one_off",
    horizonDays: 60,
    locations: [{ kind: "meet", label: "Google Meet" }],
    questions: [],
    allowGuests: false,
    maxGuests: 0,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: false,
    confirmationNote: "",
  },
  {
    slug: "no-slots",
    title: "Strategy session",
    description: "A focused hour to plan your next quarter. Demo meeting with no free times in the next 60 days.",
    durations: [30],
    defaultDuration: 30,
    color: 2,
    secret: true,
    kind: "standard",
    horizonDays: 60,
    locations: [{ kind: "meet", label: "Google Meet" }],
    questions: [],
    allowGuests: false,
    maxGuests: 0,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: false,
    confirmationNote: "",
  },
  {
    slug: "next-month",
    title: "Next-month availability",
    description: "Demo meeting with no free times this month, jumping to next month.",
    durations: [30],
    defaultDuration: 30,
    color: 3,
    secret: true,
    kind: "standard",
    horizonDays: 60,
    locations: [{ kind: "meet", label: "Google Meet" }],
    questions: [],
    allowGuests: false,
    maxGuests: 0,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: false,
    confirmationNote: "",
  },
  {
    slug: "redirect-demo",
    title: "Redirect after booking",
    description: "Demo meeting that redirects after booking.",
    durations: [15],
    defaultDuration: 15,
    color: 4,
    secret: true,
    kind: "standard",
    horizonDays: 60,
    locations: [{ kind: "meet", label: "Google Meet" }],
    questions: [],
    allowGuests: false,
    maxGuests: 0,
    seats: 1,
    showSeatsLeft: false,
    requiresApproval: false,
    confirmationNote: "",
    redirect: "/hossam?booked=1",
  },
];

const singleTokens = new Map([
  ["fresh-link", { eventSlug: "intro-call", used: false }],
  ["used-link", { eventSlug: "intro-call", used: true }],
]);

let oneOffBooked = false;

function publicEvent(et) {
  const { secret, confirmationNote, redirect, ...pub } = et;
  return pub;
}

function pad(n) {
  return String(n).padStart(2, "0");
}

function addDaysUtc(baseDate, days) {
  const d = new Date(Date.UTC(baseDate.getUTCFullYear(), baseDate.getUTCMonth(), baseDate.getUTCDate() + days));
  return d;
}

function isoDateUtc(d) {
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
}

function dateKeyInZone(ms, tz) {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone: tz,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(new Date(ms));
  const m = {};
  for (const p of parts) m[p.type] = p.value;
  return `${m.year}-${m.month}-${m.day}`;
}

function icsStamp(iso) {
  return new Date(iso).toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "");
}

function buildCalendarLinks(token, title, start, end, place) {
  const s = icsStamp(start);
  const e = icsStamp(end);
  const q = new URLSearchParams({ action: "TEMPLATE", text: title, dates: `${s}/${e}`, location: place || "" });
  const o = new URLSearchParams({ subject: title, startdt: start, enddt: end, location: place || "" });
  return {
    google: `https://calendar.google.com/calendar/render?${q}`,
    outlook: `https://outlook.live.com/calendar/0/deeplink/compose?${o}`,
    ics: `/api/public/bookings/${encodeURIComponent(token)}/ics`,
  };
}

function makeSeedTime(daysAhead, hourUtc) {
  const d = addDaysUtc(new Date(), daysAhead);
  return new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), hourUtc, 0, 0)).toISOString();
}

const bookings = new Map();

function seedBookings() {
  const s1 = makeSeedTime(3, 14);
  const e1 = new Date(Date.parse(s1) + 30 * 60_000).toISOString();
  bookings.set("demo-confirmed", {
    token: "demo-confirmed",
    status: "confirmed",
    start: s1,
    end: e1,
    timezone: "Europe/Berlin",
    host: { name: HOST.name, slug: HOST.slug, email: HOST.email, timezone: HOST.timezone },
    eventType: { title: "Intro call", slug: "intro-call" },
    name: "Lina Haddad",
    email: "lina@example.com",
    guests: ["sam@example.com"],
    answers: { q1: "Q1 roadmap walkthrough" },
    location: { kind: "meet", label: "Google Meet" },
    place: "https://meet.google.com/abc-defg-hij",
    canCancel: true,
    canReschedule: true,
    policy: "",
    cancelReason: "",
    redirect: null,
    confirmationNote: "Looking forward to talking! Reply to the confirmation email if anything comes up.",
    calendarLinks: buildCalendarLinks("demo-confirmed", "Intro call · Hossam Saraya", s1, e1, "https://meet.google.com/abc-defg-hij"),
  });

  const s2 = makeSeedTime(4, 15);
  const e2 = new Date(Date.parse(s2) + 60 * 60_000).toISOString();
  bookings.set("demo-pending", {
    token: "demo-pending",
    status: "pending",
    start: s2,
    end: e2,
    timezone: "America/New_York",
    host: { name: HOST.name, slug: HOST.slug, email: HOST.email, timezone: HOST.timezone },
    eventType: { title: "Advisory session", slug: "advisory" },
    name: "Omar Nasser",
    email: "omar@example.com",
    guests: [],
    answers: { q1: "System design review" },
    location: { kind: "meet", label: "Google Meet" },
    place: "",
    canCancel: true,
    canReschedule: false,
    policy: "",
    cancelReason: "",
    redirect: null,
    confirmationNote: "Once confirmed, the Google Meet link will appear here and in your email.",
    calendarLinks: buildCalendarLinks("demo-pending", "Advisory session · Hossam Saraya", s2, e2, ""),
  });

  const s3 = makeSeedTime(1, 10);
  const e3 = new Date(Date.parse(s3) + 60 * 60_000).toISOString();
  bookings.set("demo-locked", {
    token: "demo-locked",
    status: "confirmed",
    start: s3,
    end: e3,
    timezone: "Europe/Berlin",
    host: { name: HOST.name, slug: HOST.slug, email: HOST.email, timezone: HOST.timezone },
    eventType: { title: "Advisory session", slug: "advisory" },
    name: "Clara Weber",
    email: "clara@example.com",
    guests: [],
    answers: {},
    location: { kind: "meet", label: "Google Meet" },
    place: "https://meet.google.com/xyz-uvwx-yz",
    canCancel: false,
    canReschedule: false,
    policy: "Changes need 24 hours' notice.",
    cancelReason: "",
    redirect: null,
    confirmationNote: "",
    calendarLinks: buildCalendarLinks("demo-locked", "Advisory session · Hossam Saraya", s3, e3, "https://meet.google.com/xyz-uvwx-yz"),
  });

  const s4 = makeSeedTime(5, 13);
  const e4 = new Date(Date.parse(s4) + 30 * 60_000).toISOString();
  bookings.set("demo-canceled", {
    token: "demo-canceled",
    status: "canceled",
    start: s4,
    end: e4,
    timezone: "Europe/Berlin",
    host: { name: HOST.name, slug: HOST.slug, email: HOST.email, timezone: HOST.timezone },
    eventType: { title: "Intro call", slug: "intro-call" },
    name: "Nadia Mansour",
    email: "nadia@example.com",
    guests: [],
    answers: {},
    location: { kind: "meet", label: "Google Meet" },
    place: "",
    canCancel: false,
    canReschedule: false,
    policy: "",
    cancelReason: "Something urgent came up on my end.",
    canceledBy: "host",
    redirect: null,
    confirmationNote: "",
    calendarLinks: buildCalendarLinks("demo-canceled", "Intro call · Hossam Saraya", s4, e4, ""),
  });
}

seedBookings();


// Generate deterministic realistic slots for a date range
function generateSlots(et, { from, to, tz, duration }) {
  if (et.slug === "no-slots") return { timezone: tz, days: [], next: null };

  const now = new Date();
  const minTime = now.getTime() + 2 * 3600_000;
  const maxDate = addDaysUtc(now, 60);

  // Next-month event: starts on 1st of next month
  let startFloor = now;
  if (et.slug === "next-month") {
    startFloor = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + 1, 1, 0, 0, 0));
  }

  // One-off: only 2 fixed dates (2 and 4 days ahead)
  if (et.kind === "one_off") {
    const fixed = [makeSeedTime(2, 10), makeSeedTime(2, 14), makeSeedTime(4, 11), makeSeedTime(4, 15)];
    const byDate = new Map();
    for (const iso of fixed) {
      const k = dateKeyInZone(Date.parse(iso), tz);
      if (k >= from && k <= to) {
        if (!byDate.has(k)) byDate.set(k, []);
        byDate.get(k).push({ start: iso });
      }
    }
    const nextIso = fixed.find((iso) => dateKeyInZone(Date.parse(iso), tz) > to);
    return {
      timezone: tz,
      days: [...byDate.entries()].sort().map(([date, slots]) => ({ date, slots })),
      next: nextIso ? dateKeyInZone(Date.parse(nextIso), tz) : null,
    };
  }

  const [fy, fm, fd] = from.split("-").map(Number);
  const [ty, tm, td] = to.split("-").map(Number);
  const rangeStart = new Date(Date.UTC(fy, fm - 1, fd - 1));
  const rangeEnd = new Date(Date.UTC(ty, tm - 1, td + 1));

  const hoursUtc = et.slug === "office-hours"
    ? [10, 14, 16]
    : (duration >= 60 ? [9, 11, 13, 15] : [9, 10, 11, 13, 14, 15, 16]);

  const byDate = new Map();
  for (let d = new Date(rangeStart); d <= rangeEnd; d = addDaysUtc(d, 1)) {
    const dow = d.getUTCDay();
    if (dow === 0 || dow === 6) continue;
    if (d < new Date(Date.UTC(startFloor.getUTCFullYear(), startFloor.getUTCMonth(), startFloor.getUTCDate()))) continue;
    if (d > maxDate) continue;

    for (let i = 0; i < hoursUtc.length; i++) {
      const h = hoursUtc[i];
      const slotMs = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), h, 0, 0);
      if (slotMs < minTime) continue;
      const key = dateKeyInZone(slotMs, tz);
      if (key < from || key > to) continue;
      if (!byDate.has(key)) byDate.set(key, []);
      const entry = { start: new Date(slotMs).toISOString() };
      if (et.seats > 1 && et.showSeatsLeft) {
        entry.seatsLeft = [3, 1, 5][(d.getUTCDate() + i) % 3];
      }
      byDate.get(key).push(entry);
    }
  }

  let next = null;
  const afterTo = new Date(Date.UTC(ty, tm - 1, td + 1));
  const probeStart = afterTo > startFloor ? afterTo : startFloor;
  for (let d = new Date(probeStart); d <= maxDate; d = addDaysUtc(d, 1)) {
    const dow = d.getUTCDay();
    if (dow === 0 || dow === 6) continue;
    const key = isoDateUtc(d);
    if (key > to) {
      next = key;
      break;
    }
  }

  return {
    timezone: tz,
    days: [...byDate.entries()].sort().map(([date, slots]) => ({ date, slots })),
    next,
  };
}

function isAlwaysTakenSlot(iso) {
  const d = new Date(iso);
  return d.getUTCHours() === 11 && d.getUTCMinutes() === 0;
}

function sendJson(res, status, data) {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    "content-type": "application/json; charset=utf-8",
    "access-control-allow-origin": "*",
    "access-control-allow-headers": "content-type",
    "access-control-allow-methods": "GET,POST,OPTIONS",
  });
  res.end(body);
}

function readJson(req) {
  return new Promise((resolve, reject) => {
    let buf = "";
    req.on("data", (c) => {
      buf += c;
      if (buf.length > 256_000) reject(new Error("Body too large"));
    });
    req.on("end", () => {
      try {
        resolve(buf ? JSON.parse(buf) : {});
      } catch {
        reject(new Error("Invalid JSON"));
      }
    });
    req.on("error", reject);
  });
}

function escHtml(s) {
  return String(s || "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function renderShell({ title, description, boot, status = 200, noboot = false }) {
  const tpl = fs.readFileSync(path.join(WEB_DIR, "index.html"), "utf8");
  const head = [
    `<title>${escHtml(title)}</title>`,
    `<meta property="og:title" content="${escHtml(title)}">`,
    description ? `<meta property="og:description" content="${escHtml(description)}">` : "",
  ].filter(Boolean).join("\n  ");
  const bootScript = noboot
    ? ""
    : `<script>window.__BOOT__=${JSON.stringify(boot).replace(/</g, "\\u003c")};</script>`;
  return {
    status,
    html: tpl.replace("<!--HEAD-->", head).replace("<!--BOOT-->", bootScript),
  };
}

function makeIcs(b) {
  return [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//Hyperbox//Booking//EN",
    "BEGIN:VEVENT",
    `UID:${b.token}@book.hyperbox.email`,
    `DTSTAMP:${icsStamp(new Date().toISOString())}`,
    `DTSTART:${icsStamp(b.start)}`,
    `DTEND:${icsStamp(b.end)}`,
    `SUMMARY:${b.eventType.title} (${b.host.name})`,
    b.place ? `LOCATION:${b.place}` : "",
    `X-HYPERBOX-BOOKING-ID:${b.token}`,
    "END:VEVENT",
    "END:VCALENDAR",
  ].filter(Boolean).join("\r\n") + "\r\n";
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host || `localhost:${PORT}`}`);
  const pathname = url.pathname;

  if (req.method === "OPTIONS") {
    res.writeHead(204, {
      "access-control-allow-origin": "*",
      "access-control-allow-headers": "content-type",
      "access-control-allow-methods": "GET,POST,OPTIONS",
    });
    res.end();
    return;
  }

  // Optional artificial latency (?delay=ms) to test 300ms delayed skeletons
  const delay = Number(url.searchParams.get("delay") || 0);
  if (delay > 0 && delay <= 5000) {
    await new Promise((r) => setTimeout(r, delay));
  }

  // ---- PUBLIC API ----
  if (pathname.startsWith("/api/public/")) {
    const parts = pathname.slice("/api/public/".length).split("/").filter(Boolean).map(decodeURIComponent);

    // GET /api/public/hosts/:slug
    if (req.method === "GET" && parts[0] === "hosts" && parts.length === 2) {
      const slug = parts[1];
      if (slug === "off") return sendJson(res, 410, { error: "gone", message: "This link no longer works.", host: HOST });
      if (slug !== HOST.slug) return sendJson(res, 404, { error: "not_found", message: "Host not found." });
      return sendJson(res, 200, {
        host: HOST,
        eventTypes: EVENT_TYPES.filter((e) => !e.secret).map(publicEvent),
      });
    }

    // GET /api/public/hosts/:slug/:eventSlug
    if (req.method === "GET" && parts[0] === "hosts" && parts.length === 3) {
      const [, slug, eventSlug] = parts;
      if (slug === "off") return sendJson(res, 410, { error: "gone", message: "This link no longer works.", host: HOST });
      if (slug !== HOST.slug) return sendJson(res, 404, { error: "not_found", message: "Host not found." });
      const et = EVENT_TYPES.find((e) => e.slug === eventSlug);
      if (!et) return sendJson(res, 404, { error: "not_found", message: "Meeting not found." });
      if (et.kind === "one_off" && oneOffBooked) {
        return sendJson(res, 410, { error: "gone", message: "This link no longer works.", host: HOST });
      }
      return sendJson(res, 200, { host: HOST, eventType: publicEvent(et) });
    }

    // GET /api/public/hosts/:slug/:eventSlug/slots
    if (req.method === "GET" && parts[0] === "hosts" && parts.length === 4 && parts[3] === "slots") {
      const [, slug, eventSlug] = parts;
      if (slug !== HOST.slug) return sendJson(res, 404, { error: "not_found", message: "Host not found." });
      const et = EVENT_TYPES.find((e) => e.slug === eventSlug);
      if (!et) return sendJson(res, 404, { error: "not_found", message: "Meeting not found." });
      const from = url.searchParams.get("from") || isoDateUtc(new Date());
      const to = url.searchParams.get("to") || isoDateUtc(addDaysUtc(new Date(), 30));
      const tz = url.searchParams.get("tz") || "UTC";
      const duration = Number(url.searchParams.get("duration") || et.defaultDuration);
      return sendJson(res, 200, generateSlots(et, { from, to, tz, duration }));
    }

    // GET /api/public/single/:token
    if (req.method === "GET" && parts[0] === "single" && parts.length === 2) {
      const tok = singleTokens.get(parts[1]);
      if (!tok) return sendJson(res, 404, { error: "not_found", message: "Link not found." });
      if (tok.used) return sendJson(res, 410, { error: "gone", message: `This link was used. Ask ${HOST.name} for a new one.`, host: HOST });
      const et = EVENT_TYPES.find((e) => e.slug === tok.eventSlug);
      return sendJson(res, 200, { host: HOST, eventType: publicEvent(et), single: parts[1] });
    }

    // POST /api/public/bookings
    if (req.method === "POST" && parts[0] === "bookings" && parts.length === 1) {
      let body;
      try {
        body = await readJson(req);
      } catch {
        return sendJson(res, 400, { error: "bad_request", message: "Invalid JSON." });
      }
      if (body.website) return sendJson(res, 400, { error: "bad_request", message: "Rejected." });
      if (!body.name?.trim()) return sendJson(res, 422, { error: "invalid", field: "name", message: "Enter your name." });
      if (!body.email?.includes("@")) return sendJson(res, 422, { error: "invalid", field: "email", message: "Enter a valid email address." });

      const et = EVENT_TYPES.find((e) => e.slug === body.eventType);
      if (!et) return sendJson(res, 404, { error: "not_found", message: "Meeting not found." });
      if (et.kind === "one_off" && oneOffBooked) {
        return sendJson(res, 410, { error: "gone", message: "This link no longer works.", host: HOST });
      }
      if (body.single) {
        const st = singleTokens.get(body.single);
        if (!st || st.used) return sendJson(res, 410, { error: "gone", message: `This link was used. Ask ${HOST.name} for a new one.`, host: HOST });
      }
      if (isAlwaysTakenSlot(body.start)) {
        return sendJson(res, 409, { error: "taken", message: "This time was just taken. Pick another time." });
      }

      if (body.single) singleTokens.get(body.single).used = true;
      if (et.kind === "one_off") oneOffBooked = true;

      const token = crypto.randomBytes(9).toString("base64url");
      const dur = Number(body.duration || et.defaultDuration);
      const end = new Date(Date.parse(body.start) + dur * 60_000).toISOString();
      const chosenLoc = et.locations.find((l) => l.kind === body.location?.kind) || et.locations[0] || null;
      const status = et.requiresApproval ? "pending" : "confirmed";
      let place = "";
      if (status === "confirmed" && chosenLoc) {
        if (chosenLoc.kind === "meet") place = `https://meet.google.com/${token.slice(0, 3)}-${token.slice(3, 7)}-${token.slice(7, 10)}`;
        else if (chosenLoc.kind === "jitsi") place = `https://meet.jit.si/hyperbox-${token}`;
        else if (chosenLoc.kind === "phone_invitee" || chosenLoc.kind === "ask") place = body.location?.value || "";
        else place = chosenLoc.label;
      }

      const booking = {
        token,
        status,
        start: body.start,
        end,
        timezone: body.timezone || "UTC",
        host: { name: HOST.name, slug: HOST.slug, email: HOST.email, timezone: HOST.timezone },
        eventType: { title: et.title, slug: et.slug },
        name: body.name.trim(),
        email: body.email.trim(),
        guests: Array.isArray(body.guests) ? body.guests : [],
        answers: body.answers || {},
        location: chosenLoc,
        place,
        canCancel: true,
        canReschedule: !et.requiresApproval,
        policy: "",
        cancelReason: "",
        redirect: et.redirect || null,
        confirmationNote: et.confirmationNote || "",
        calendarLinks: buildCalendarLinks(token, `${et.title} · ${HOST.name}`, body.start, end, place),
      };
      bookings.set(token, booking);
      return sendJson(res, 201, { booking });
    }

    // GET /api/public/bookings/:token
    if (req.method === "GET" && parts[0] === "bookings" && parts.length === 2) {
      const b = bookings.get(parts[1]);
      if (!b) return sendJson(res, 404, { error: "not_found", message: "Booking not found." });
      return sendJson(res, 200, { booking: b });
    }

    // GET /api/public/bookings/:token/ics
    if (req.method === "GET" && parts[0] === "bookings" && parts.length === 3 && parts[2] === "ics") {
      const b = bookings.get(parts[1]);
      if (!b) return sendJson(res, 404, { error: "not_found", message: "Booking not found." });
      res.writeHead(200, {
        "content-type": "text/calendar; charset=utf-8",
        "content-disposition": `attachment; filename="${b.eventType.slug}.ics"`,
      });
      res.end(makeIcs(b));
      return;
    }

    // POST /api/public/bookings/:token/cancel
    if (req.method === "POST" && parts[0] === "bookings" && parts.length === 3 && parts[2] === "cancel") {
      const b = bookings.get(parts[1]);
      if (!b) return sendJson(res, 404, { error: "not_found", message: "Booking not found." });
      if (!b.canCancel) return sendJson(res, 422, { error: "too_late", message: b.policy || "Changes need 24 hours' notice." });
      const body = await readJson(req).catch(() => ({}));
      b.status = "canceled";
      b.canCancel = false;
      b.canReschedule = false;
      b.cancelReason = body.reason || "";
      b.canceledBy = "invitee";
      return sendJson(res, 200, { booking: b });
    }

    // POST /api/public/bookings/:token/reschedule
    if (req.method === "POST" && parts[0] === "bookings" && parts.length === 3 && parts[2] === "reschedule") {
      const b = bookings.get(parts[1]);
      if (!b) return sendJson(res, 404, { error: "not_found", message: "Booking not found." });
      if (!b.canReschedule) return sendJson(res, 422, { error: "too_late", message: b.policy || "Changes need 24 hours' notice." });
      const body = await readJson(req).catch(() => ({}));
      if (isAlwaysTakenSlot(body.start)) {
        return sendJson(res, 409, { error: "taken", message: "This time was just taken. Pick another time." });
      }
      const dur = Date.parse(b.end) - Date.parse(b.start);
      b.start = body.start;
      b.end = new Date(Date.parse(body.start) + dur).toISOString();
      if (body.timezone) b.timezone = body.timezone;
      b.calendarLinks = buildCalendarLinks(b.token, `${b.eventType.title} · ${b.host.name}`, b.start, b.end, b.place);
      return sendJson(res, 200, { booking: b });
    }

    return sendJson(res, 404, { error: "not_found", message: "Unknown API endpoint." });
  }

  // ---- STATIC ASSETS ----
  const safePath = path.normalize(pathname).replace(/^(\.\.[/\\])+/, "");
  const filePath = path.join(WEB_DIR, safePath);
  if (pathname !== "/" && filePath.startsWith(WEB_DIR) && fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
    const ext = path.extname(filePath);
    res.writeHead(200, { "content-type": MIME[ext] || "application/octet-stream" });
    fs.createReadStream(filePath).pipe(res);
    return;
  }

  // ---- HTML ROUTES (with __BOOT__ injection) ----
  if (pathname === "/") {
    res.writeHead(302, { location: "/hossam" });
    res.end();
    return;
  }

  const noboot = url.searchParams.get("noboot") === "1";
  const parts = pathname.replace(/\/+$/, "").split("/").filter(Boolean).map(decodeURIComponent);
  let page;

  if (parts[0] === "s" && parts[1]) {
    const tok = singleTokens.get(parts[1]);
    if (!tok) {
      page = renderShell({ title: "Not found · Hyperbox", boot: { route: "single", status: 404, data: { error: "not_found" } }, status: 404, noboot });
    } else if (tok.used) {
      page = renderShell({
        title: "Link used · Hyperbox",
        boot: { route: "single", status: 410, data: { error: "gone", message: `This link was used. Ask ${HOST.name} for a new one.`, host: HOST } },
        status: 410,
        noboot,
      });
    } else {
      const et = EVENT_TYPES.find((e) => e.slug === tok.eventSlug);
      page = renderShell({
        title: `${et.title} · ${HOST.name}`,
        description: et.description,
        boot: { route: "single", data: { host: HOST, eventType: publicEvent(et), single: parts[1] } },
        noboot,
      });
    }
  } else if (parts[0] === "booking" && parts[1]) {
    const b = bookings.get(parts[1]);
    page = b
      ? renderShell({ title: `${b.eventType.title} · Hyperbox`, boot: { route: "booking", data: { booking: b } }, noboot })
      : renderShell({ title: "Not found · Hyperbox", boot: { route: "booking", status: 404, data: { error: "not_found" } }, status: 404, noboot });
  } else if (parts.length === 1) {
    const slug = parts[0];
    if (slug === "off") {
      page = renderShell({ title: "Link off · Hyperbox", boot: { route: "profile", status: 410, data: { error: "gone", host: HOST } }, status: 410, noboot });
    } else if (slug === HOST.slug) {
      page = renderShell({
        title: `${HOST.name} · Hyperbox`,
        description: HOST.welcome,
        boot: { route: "profile", data: { host: HOST, eventTypes: EVENT_TYPES.filter((e) => !e.secret).map(publicEvent) } },
        noboot,
      });
    } else {
      page = renderShell({ title: "Not found · Hyperbox", boot: { route: "profile", status: 404, data: { error: "not_found" } }, status: 404, noboot });
    }
  } else if (parts.length === 2) {
    const [slug, eventSlug] = parts;
    const et = slug === HOST.slug ? EVENT_TYPES.find((e) => e.slug === eventSlug) : null;
    if (slug === "off" || (et && et.kind === "one_off" && oneOffBooked)) {
      page = renderShell({ title: "Link off · Hyperbox", boot: { route: "event", status: 410, data: { error: "gone", host: HOST } }, status: 410, noboot });
    } else if (et) {
      page = renderShell({
        title: `${et.title} · ${HOST.name}`,
        description: et.description,
        boot: { route: "event", data: { host: HOST, eventType: publicEvent(et) } },
        noboot,
      });
    } else {
      page = renderShell({ title: "Not found · Hyperbox", boot: { route: "event", status: 404, data: { error: "not_found" } }, status: 404, noboot });
    }
  } else {
    page = renderShell({ title: "Not found · Hyperbox", boot: { route: "not_found", status: 404, data: { error: "not_found" } }, status: 404, noboot });
  }

  res.writeHead(page.status, { "content-type": "text/html; charset=utf-8" });
  res.end(page.html);
});

server.listen(PORT, "127.0.0.1", () => {
  console.log(`Hyperbox Booking mock server running at http://127.0.0.1:${PORT}`);
  console.log(`  Profile:        http://127.0.0.1:${PORT}/hossam`);
  console.log(`  Event:          http://127.0.0.1:${PORT}/hossam/intro-call`);
  console.log(`  Group event:    http://127.0.0.1:${PORT}/hossam/office-hours`);
  console.log(`  Approval event: http://127.0.0.1:${PORT}/hossam/advisory`);
  console.log(`  Secret event:   http://127.0.0.1:${PORT}/hossam/coffee`);
  console.log(`  One-off event:  http://127.0.0.1:${PORT}/hossam/quick-sync`);
  console.log(`  No free times:  http://127.0.0.1:${PORT}/hossam/no-slots`);
  console.log(`  Next month:     http://127.0.0.1:${PORT}/hossam/next-month`);
  console.log(`  Single-use ok:  http://127.0.0.1:${PORT}/s/fresh-link`);
  console.log(`  Single-use 410: http://127.0.0.1:${PORT}/s/used-link`);
  console.log(`  Link off 410:   http://127.0.0.1:${PORT}/off`);
  console.log(`  Booking ok:     http://127.0.0.1:${PORT}/booking/demo-confirmed`);
  console.log(`  Booking wait:   http://127.0.0.1:${PORT}/booking/demo-pending`);
  console.log(`  Booking locked: http://127.0.0.1:${PORT}/booking/demo-locked`);
  console.log(`  Booking cancel: http://127.0.0.1:${PORT}/booking/demo-canceled`);
  console.log(`  Embed demo:     http://127.0.0.1:${PORT}/dev/embed-demo.html`);
});
