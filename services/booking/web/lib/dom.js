import { t } from "./i18n.js";

const SVG_NS = "http://www.w3.org/2000/svg";

export function h(tag, props, ...children) {
  const el = document.createElement(tag);
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v == null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
      else if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v);
      else if (k === "dataset" && typeof v === "object") Object.assign(el.dataset, v);
      else if (k in el && k !== "list" && k !== "role" && !k.includes("-")) el[k] = v;
      else el.setAttribute(k, v === true ? "" : String(v));
    }
  }
  appendChildren(el, children);
  return el;
}

function appendChildren(el, children) {
  for (const c of children) {
    if (c == null || c === false || c === true) continue;
    if (Array.isArray(c)) appendChildren(el, c);
    else if (c instanceof Node) el.appendChild(c);
    else el.appendChild(document.createTextNode(String(c)));
  }
}

export function clear(el) {
  while (el.firstChild) el.removeChild(el.firstChild);
}

const PATHS = {
  clock: "M12 7v5l3 2M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z",
  video: "M15.5 10.5l5-3v9l-5-3M3.5 7.5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-8a2 2 0 0 1-2-2v-9z",
  phone: "M21 16.4v2.7a1.8 1.8 0 0 1-2 1.8 17.8 17.8 0 0 1-7.8-2.8 17.5 17.5 0 0 1-5.4-5.4A17.8 17.8 0 0 1 3 4.9 1.8 1.8 0 0 1 4.8 3h2.7a1.8 1.8 0 0 1 1.8 1.5c.1.9.3 1.7.6 2.5a1.8 1.8 0 0 1-.4 1.9L8.3 10.1a14.4 14.4 0 0 0 5.4 5.4l1.2-1.2a1.8 1.8 0 0 1 1.9-.4c.8.3 1.6.5 2.5.6a1.8 1.8 0 0 1 1.7 1.9z",
  pin: "M19.5 10c0 6-7.5 11.5-7.5 11.5S4.5 16 4.5 10a7.5 7.5 0 0 1 15 0zM12 12.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z",
  link: "M10 13.5a4.5 4.5 0 0 0 6.8.5l2.7-2.7a4.5 4.5 0 0 0-6.4-6.4l-1.5 1.5M14 10.5a4.5 4.5 0 0 0-6.8-.5l-2.7 2.7a4.5 4.5 0 0 0 6.4 6.4l1.5-1.5",
  globe: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3a13.8 13.8 0 0 1 3.6 9A13.8 13.8 0 0 1 12 21a13.8 13.8 0 0 1-3.6-9A13.8 13.8 0 0 1 12 3z",
  chevLeft: "M14.5 18l-6-6 6-6",
  chevRight: "M9.5 18l6-6-6-6",
  chevDown: "M6 9.5l6 6 6-6",
  arrowLeft: "M19 12H5M11 18l-6-6 6-6",
  check: "M5 12.5l4.5 4.5L19 7.5",
  x: "M17 7L7 17M7 7l10 10",
  plus: "M12 5v14M5 12h14",
  calendar: "M7 3v3M17 3v3M4 9.5h16M5.5 5h13A1.5 1.5 0 0 1 20 6.5v12a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-12A1.5 1.5 0 0 1 5.5 5z",
  user: "M19 20.5v-1.5a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v1.5M12 11.5a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
  users: "M16 20.5v-1.5a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v1.5M9 11.5a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM22 20.5v-1.5a4 4 0 0 0-3-3.9M15.5 3.6a4 4 0 0 1 0 7.8",
  ext: "M14 4h6v6M20 4l-9 9M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10",
  download: "M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14",
  alert: "M12 8.5v4.5M12 16.5h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z",
  mail: "M4.5 5h15A1.5 1.5 0 0 1 21 6.5v11a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5v-11A1.5 1.5 0 0 1 4.5 5zM21 7l-9 6.5L3 7",
  info: "M12 11v5.5M12 7.5h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z",
  search: "M10.5 18a7.5 7.5 0 1 0 0-15 7.5 7.5 0 0 0 0 15zM21 21l-5.2-5.2",
  wifiOff: "M3 3l18 18M8.5 16.4a5 5 0 0 1 7 0M5 12.9a10 10 0 0 1 4.2-2.4M14.8 10.5A10 10 0 0 1 19 12.9M1.8 9.3A15 15 0 0 1 6 6.6M10.7 5.1A15 15 0 0 1 22.2 9.3M12 20h.01",
  linkOff: "M9 4.5l.8-.8a4.5 4.5 0 0 1 6.4 6.4l-1.1 1.1M15 19.5l-.8.8a4.5 4.5 0 0 1-6.4-6.4l1.1-1.1M3 3l18 18",
};

export function icon(name, size = 20, cls = "ic") {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.75");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", cls);
  const p = document.createElementNS(SVG_NS, "path");
  p.setAttribute("d", PATHS[name] || PATHS.info);
  svg.appendChild(p);
  return svg;
}

export function spinner() {
  return h("span", { class: "spinner", "aria-hidden": "true" });
}

export function locationIconName(kind) {
  if (kind === "meet" || kind === "jitsi") return "video";
  if (kind === "phone_host" || kind === "phone_invitee") return "phone";
  if (kind === "link") return "link";
  return "pin";
}

export function initials(name) {
  const parts = String(name || "?").trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
}

/** A round host photo; the initials show when there is no photo or it fails to load. */
export function avatar(host, size = 48) {
  const wrap = h("span", { class: `avatar avatar-${size}`, "aria-hidden": "true" });
  if (host?.avatarUrl) {
    const img = h("img", {
      src: host.avatarUrl,
      alt: "",
      decoding: "async",
      onerror: () => {
        clear(wrap);
        wrap.textContent = initials(host.name);
      },
    });
    wrap.appendChild(img);
  } else {
    wrap.textContent = initials(host?.name);
  }
  return wrap;
}

/** The product's site from the Worker (`SITE_URL`), or null while there is none. */
export function siteUrl() {
  const site = window.__SITE__;
  return typeof site === "string" && site.startsWith("https://") ? site : null;
}

/** A link to the product's site; plain text while there is none. */
export function siteLink(attrs, ...children) {
  const site = siteUrl();
  return site
    ? h("a", { ...attrs, href: site, target: "_blank", rel: "noopener noreferrer" }, ...children)
    : h("span", null, ...children);
}

function ribbon() {
  return h("div", { class: "ribbon" },
    siteLink({ "aria-label": t("poweredByHyperbox") },
      h("span", { class: "ribbon-small" }, t("poweredBy")),
      h("span", { class: "ribbon-brand" }, "Hyperbox")
    )
  );
}

/** The page card. Views put their content in it with fillCard, which keeps the corner ribbon. */
export function card(cls, ...children) {
  const el = h("main", { class: `card ${cls}` });
  fillCard(el, ...children);
  return el;
}

export function fillCard(el, ...children) {
  clear(el);
  appendChildren(el, children);
  el.appendChild(ribbon());
}

/** One centered card for errors and empty pages: an icon in a soft circle, a title, one sentence, one action. */
export function stateCard({ iconName, tone = "accent", title, desc = null, action = null }) {
  return card("card-state",
    h("div", { class: `state-icon tone-${tone}`, "aria-hidden": "true" }, icon(iconName, 24)),
    h("h1", { class: "state-title" }, title),
    desc ? h("p", { class: "state-desc" }, desc) : null,
    action ? h("div", { class: "state-action" }, action) : null
  );
}

export function mailHostButton(host) {
  if (!host?.email) return null;
  return h("a", { href: `mailto:${host.email}`, class: "btn btn-outline" }, icon("mail", 18), t("emailHost", { name: firstName(host.name) }));
}

/** The date, then the time on its own line. The date breaks only after the weekday; the time never breaks. */
export function whenLine({ date, time }, cls = "") {
  const datePieces = date.flatMap((piece, i) => (i ? [" ", h("span", null, piece)] : [h("span", null, piece)]));
  return h("span", { class: `when${cls ? ` ${cls}` : ""}` }, h("span", { class: "when-date" }, datePieces), " ", h("span", { class: "when-time" }, time));
}

/** A translated sentence with one node in place of {key}, e.g. an email address in <bdi>. */
export function withNode(text, key, node) {
  const [before, after = ""] = text.split(`{${key}}`);
  return [before, node, after];
}

export function firstName(name) {
  return String(name || "").trim().split(/\s+/)[0] || "";
}

/** Render plain text with safe https/http link detection and preserved line breaks. */
export function renderRichText(text) {
  const frag = document.createDocumentFragment();
  if (!text) return frag;
  const lines = String(text).split(/\r?\n/);
  const urlRe = /(https?:\/\/[^\s<>()]+)/g;
  lines.forEach((line, idx) => {
    if (idx > 0) frag.appendChild(document.createElement("br"));
    let last = 0;
    let m;
    while ((m = urlRe.exec(line)) !== null) {
      if (m.index > last) frag.appendChild(document.createTextNode(line.slice(last, m.index)));
      let raw = m[1];
      let trail = "";
      while (/[.,;:!?)]$/.test(raw)) {
        trail = raw.slice(-1) + trail;
        raw = raw.slice(0, -1);
      }
      try {
        const u = new URL(raw);
        if (u.protocol === "https:" || u.protocol === "http:") {
          frag.appendChild(h("a", { href: u.href, target: "_blank", rel: "noopener noreferrer", class: "text-link" }, linkText(u)));
        } else {
          frag.appendChild(document.createTextNode(raw));
        }
      } catch {
        frag.appendChild(document.createTextNode(raw));
      }
      if (trail) frag.appendChild(document.createTextNode(trail));
      last = m.index + m[1].length;
    }
    if (last < line.length) frag.appendChild(document.createTextNode(line.slice(last)));
  });
  return frag;
}

/** "hyperbox.email/pricing" for https://hyperbox.email/pricing/ */
function linkText(u) {
  const path = u.pathname === "/" ? "" : u.pathname.replace(/\/$/, "");
  return `${u.host.replace(/^www\./, "")}${path}${u.search}`;
}

/** Each non-empty line of the text as its own paragraph. */
export function renderParagraphs(text, cls = null) {
  return String(text || "").split(/\r?\n/).map((line) => line.trim()).filter(Boolean)
    .map((line) => h("p", { class: cls, dir: "auto" }, renderRichText(line)));
}

export function isHttpUrl(str) {
  try {
    const u = new URL(String(str || ""));
    return u.protocol === "https:" || u.protocol === "http:";
  } catch {
    return false;
  }
}

export function isValidEmail(str) {
  return /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(String(str || "").trim());
}

export function announce(msg, priority = "polite") {
  const el = document.getElementById(priority === "assertive" ? "live-assertive" : "live-polite");
  if (!el) return;
  el.textContent = "";
  requestAnimationFrame(() => {
    el.textContent = msg;
  });
}

export function prefersReducedMotion() {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}

/** True when the page uses the one-column layout (phones and narrow embeds). */
export function isStacked() {
  return window.matchMedia?.("(max-width: 959px)").matches ?? false;
}

/** Shows a skeleton only if work takes longer than delayMs (default 300ms). */
export function createDelayedLoader(onShow, delayMs = 300) {
  let shown = false;
  const id = setTimeout(() => {
    shown = true;
    onShow();
  }, delayMs);
  return {
    cancel() {
      clearTimeout(id);
    },
    get shown() {
      return shown;
    },
  };
}
