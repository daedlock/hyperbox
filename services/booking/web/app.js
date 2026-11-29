import { h, clear, card, stateCard, mailHostButton, firstName, createDelayedLoader, siteLink } from "./lib/dom.js";
import { initI18n, t } from "./lib/i18n.js";
import { api } from "./lib/api.js";

const appEl = document.getElementById("app");
let currentCleanup = null;
let bootConsumed = false;
let embedId = null;

function parseRoute(pathname) {
  const parts = pathname.replace(/\/+$/, "").split("/").filter(Boolean).map(decodeURIComponent);
  if (parts.length === 0) return { kind: "home" };
  if (parts[0] === "s" && parts[1]) return { kind: "single", token: parts[1] };
  if (parts[0] === "booking" && parts[1]) return { kind: "booking", token: parts[1] };
  if (parts.length === 1) return { kind: "profile", slug: parts[0] };
  if (parts.length === 2) return { kind: "event", slug: parts[0], eventSlug: parts[1] };
  return { kind: "not_found" };
}

function consumeBoot() {
  if (bootConsumed) return null;
  bootConsumed = true;
  const b = window.__BOOT__;
  return b && typeof b === "object" ? b : null;
}

function setupEmbed(query) {
  const isEmbed = query.get("embed") === "1";
  document.documentElement.classList.toggle("is-embed", isEmbed);
  if (!isEmbed) return;
  embedId = query.get("embed_id") || null;

  let lastH = 0;
  // The body's scroll height follows the content (and an open time zone list) both ways.
  const postHeight = () => {
    const hVal = Math.ceil(document.body.scrollHeight);
    if (hVal !== lastH) {
      lastH = hVal;
      try {
        window.parent.postMessage({ type: "hyperbox:resize", height: hVal, id: embedId }, "*");
      } catch {}
    }
  };
  if (typeof ResizeObserver === "function") new ResizeObserver(postHeight).observe(appEl);
  new MutationObserver(() => requestAnimationFrame(postHeight)).observe(appEl, { subtree: true, childList: true, attributes: true, attributeFilter: ["hidden", "class"] });
  // A card that moves in (or a panel that slides) changes the scroll height with no resize: post again when it lands.
  appEl.addEventListener("animationend", postHeight);
  appEl.addEventListener("transitionend", postHeight);
  window.addEventListener("load", postHeight);
  requestAnimationFrame(postHeight);
}

function mount(node, cleanup = null) {
  if (currentCleanup) {
    currentCleanup();
    currentCleanup = null;
  }
  currentCleanup = cleanup;
  clear(appEl);
  appEl.append(
    node,
    h("footer", { class: "foot" },
      siteLink({}, `${t("poweredBy")} `, h("strong", null, "Hyperbox"))
    )
  );
}

function setTitle(text) {
  document.title = `${text} · Hyperbox`;
}

function showGone(err, isSingle, host = null) {
  const hObj = host || err?.extra?.host || null;
  const name = firstName(hObj?.name);
  const title = isSingle ? t("linkUsedTitle") : t("linkOffTitle");
  const desc = isSingle
    ? (name ? t("linkUsedDesc", { name }) : t("linkUsedDescGeneric"))
    : (name ? t("linkOffDesc", { name }) : t("linkOffDescGeneric"));
  setTitle(title);
  mount(stateCard({ iconName: "linkOff", tone: "neutral", title, desc, action: mailHostButton(hObj) }));
}

function showError(err, isSingle, retry) {
  if (err?.status === 410 || err?.code === "gone") return showGone(err, isSingle);
  if (err?.status === 404 || err?.code === "not_found") {
    setTitle(t("notFound"));
    return mount(stateCard({ iconName: "search", tone: "neutral", title: t("notFound"), desc: t("notFoundDesc") }));
  }
  setTitle(t("loadErrTitle"));
  mount(stateCard({
    iconName: "wifiOff",
    tone: "neutral",
    title: t("loadErrTitle"),
    desc: t("loadErrDesc"),
    action: h("button", { type: "button", class: "btn btn-action", onclick: retry }, t("retry")),
  }));
}

function navigate(url) {
  history.pushState({}, "", url);
  renderRoute();
  window.scrollTo(0, 0);
}

async function renderRoute() {
  const query = new URLSearchParams(location.search);
  const route = parseRoute(location.pathname);
  const boot = consumeBoot();
  const bootData = boot?.data || null;

  if (boot && (boot.error || bootData?.error)) {
    const e = bootData?.error ? bootData : boot;
    return showError({ status: boot.status || (e.error === "gone" ? 410 : 404), code: e.error, message: e.message, extra: e }, route.kind === "single", () => renderRoute());
  }

  if (route.kind === "home") {
    document.title = "Hyperbox Booking";
    return mount(stateCard({ iconName: "calendar", title: "Hyperbox Booking", desc: t("notFoundDesc") }));
  }
  if (route.kind === "not_found") return showError({ status: 404, code: "not_found" }, false);

  let data = null;
  if (bootData) {
    if (route.kind === "profile" && bootData.host && Array.isArray(bootData.eventTypes)) data = bootData;
    else if ((route.kind === "event" || route.kind === "single") && bootData.host && bootData.eventType) data = bootData;
    else if (route.kind === "booking" && bootData.booking) data = bootData;
  }

  const viewModPromise = route.kind === "profile"
    ? import("./views/profile.js")
    : (route.kind === "event" || route.kind === "single")
      ? import("./views/event.js")
      : import("./views/booking.js");

  if (!data) {
    const delayed = createDelayedLoader(() => {
      mount(card("card-state is-loading", h("span", { class: "spinner", "aria-hidden": "true" })));
      appEl.firstChild.setAttribute("aria-busy", "true");
    }, 300);
    try {
      if (route.kind === "profile") data = await api.getHost(route.slug);
      else if (route.kind === "event") data = await api.getEvent(route.slug, route.eventSlug);
      else if (route.kind === "single") data = await api.getSingle(route.token);
      else if (route.kind === "booking") data = await api.getBooking(route.token);
      delayed.cancel();
    } catch (err) {
      delayed.cancel();
      return showError(err, route.kind === "single", () => renderRoute());
    }
  }

  const viewMod = await viewModPromise;

  if (route.kind === "profile") {
    setTitle(data.host.name);
    mount(viewMod.renderProfile({ host: data.host, eventTypes: data.eventTypes, navigate }));
  } else if (route.kind === "event" || route.kind === "single") {
    document.title = `${data.eventType.title} · ${data.host.name}`;
    const view = viewMod.renderEvent({
      host: data.host,
      eventType: data.eventType,
      single: route.kind === "single" ? (data.single || route.token) : null,
      query,
      navigate,
      onGone: (err, isSingle, host) => showGone(err, isSingle, host),
      onBooked: async (booking) => {
        const nextUrl = `/booking/${encodeURIComponent(booking.token)}${query.get("embed") === "1" ? "?embed=1" : ""}`;
        history.pushState({}, "", nextUrl);
        setTitle(booking.eventType?.title || t("scheduled"));
        const { renderBooking } = await import("./views/booking.js");
        const bView = renderBooking({ booking, navigate });
        mount(bView.el, bView.destroy);
        window.scrollTo(0, 0);
      },
    });
    mount(view.el, view.destroy);
  } else if (route.kind === "booking") {
    setTitle(data.booking.eventType?.title || t("scheduled"));
    const view = viewMod.renderBooking({ booking: data.booking, navigate });
    mount(view.el, view.destroy);
  }
}

(async () => {
  const initQuery = new URLSearchParams(location.search);
  setupEmbed(initQuery);
  await initI18n(initQuery.get("lang"));
  window.addEventListener("popstate", () => renderRoute());
  renderRoute();
})();
