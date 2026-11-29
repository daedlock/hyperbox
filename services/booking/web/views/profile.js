import { h, icon, avatar, card, locationIconName } from "../lib/dom.js";
import { t, getLocale } from "../lib/i18n.js";
import { formatNumber } from "../lib/tz.js";

function durationText(durations) {
  const loc = getLocale();
  if (!durations?.length) return "";
  return durations.map((d) => (durations.length > 1 ? formatNumber(d, loc) : t("min", { n: formatNumber(d, loc) })))
    .join(" / ") + (durations.length > 1 ? ` ${t("min", { n: "" }).trim()}` : "");
}

/** /:slug: the host and their public event types. */
export function renderProfile({ host, eventTypes, navigate }) {
  const head = h("header", { class: "profile-head" },
    avatar(host, 64),
    h("h1", { class: "profile-name" }, host.name),
    host.welcome ? h("p", { class: "profile-welcome", dir: "auto" }, host.welcome) : null
  );

  if (!eventTypes?.length) {
    return card("card-profile", head, h("p", { class: "empty-inline" }, t("noEvents")));
  }

  const grid = h("ul", { class: "et-grid" });
  for (const et of eventTypes) {
    const href = `/${encodeURIComponent(host.slug)}/${encodeURIComponent(et.slug)}`;
    const firstLoc = et.locations?.[0];
    const locText = et.locations?.length > 1 ? `${firstLoc.label} +${formatNumber(et.locations.length - 1, getLocale())}` : firstLoc?.label;
    grid.appendChild(h("li", null,
      h("a", {
        href,
        class: `et-card cal-${et.color || 1}`,
        onclick: (e) => {
          if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
          e.preventDefault();
          navigate(href);
        },
      },
        h("span", { class: "et-dot", "aria-hidden": "true" }),
        h("span", { class: "et-body" },
          h("span", { class: "et-title", dir: "auto" }, et.title),
          h("span", { class: "et-meta" },
            h("span", null, icon("clock", 16), durationText(et.durations)),
            locText ? h("span", null, icon(locationIconName(firstLoc.kind), 16), locText) : null,
            et.seats > 1 ? h("span", null, icon("users", 16), t("groupEvent")) : null
          )
        ),
        icon("chevRight", 20, "ic et-chev")
      )
    ));
  }

  return card("card-profile", head, grid);
}
