import { h, icon, clear } from "../lib/dom.js";
import { t, getLocale } from "../lib/i18n.js";
import { listZones, zoneName, zoneCity, formatTime } from "../lib/tz.js";

const MAX_RESULTS = 80;

/** "Time zone" label and a button with the zone's name and its current time; opens a searchable list. */
export function createTzPicker({ timezone, hour12, onChange }) {
  let open = false;
  let tz = timezone;
  let h12 = hour12;
  let query = "";
  let activeIdx = 0;
  let filtered = [];
  let index = null;

  const root = h("div", { class: "tz" });
  const labelId = `tz-label-${Math.random().toString(36).slice(2, 8)}`;
  const listId = `${labelId}-list`;
  const zoneText = h("span");
  const timeText = h("span", { class: "tz-time" });
  const btnText = h("span", { class: "tz-text" }, zoneText, timeText);
  const triggerBtn = h("button", {
    type: "button",
    class: "tz-btn",
    "aria-expanded": "false",
    "aria-haspopup": "listbox",
    "aria-labelledby": `${labelId} ${labelId}-v`,
    onclick: () => (open ? close(true) : openPop()),
  }, icon("globe", 20), btnText, icon("chevDown", 16));
  btnText.id = `${labelId}-v`;

  const searchInput = h("input", {
    type: "text",
    class: "tz-search",
    placeholder: t("searchTz"),
    "aria-label": t("searchTz"),
    role: "combobox",
    "aria-expanded": "true",
    "aria-controls": listId,
    "aria-autocomplete": "list",
    autocomplete: "off",
    spellcheck: false,
    oninput: (e) => {
      query = e.target.value;
      activeIdx = 0;
      renderList();
    },
    onkeydown: onSearchKey,
  });
  const listEl = h("div", { class: "tz-list", role: "listbox", id: listId, "aria-label": t("timeZone") });
  const pop = h("div", { class: "tz-pop", hidden: true },
    h("div", { class: "tz-search-wrap" }, icon("search", 20), searchInput),
    listEl
  );
  root.append(h("span", { class: "tz-label", id: labelId }, t("timeZone")), triggerBtn, pop);

  function nowLabel(zone) {
    return formatTime(new Date().toISOString(), zone, h12, getLocale());
  }

  function updateButton() {
    zoneText.textContent = zoneName(tz, getLocale());
    timeText.textContent = nowLabel(tz);
  }

  function buildIndex() {
    const loc = getLocale();
    index = listZones().map((zone) => {
      const name = zoneName(zone, loc);
      const city = zoneCity(zone);
      return { zone, name, city, hay: `${name} ${city} ${zone}`.toLowerCase().replaceAll("_", " ") };
    });
  }

  function onSearchKey(e) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!filtered.length) return;
      const step = e.key === "ArrowDown" ? 1 : -1;
      activeIdx = (activeIdx + step + filtered.length) % filtered.length;
      syncActive();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (filtered[activeIdx]) select(filtered[activeIdx].zone);
    } else if (e.key === "Escape") {
      e.preventDefault();
      close(true);
    } else if (e.key === "Tab") {
      close(false);
    }
  }

  function renderList() {
    if (!index) buildIndex();
    clear(listEl);
    const q = query.trim().toLowerCase();
    if (q) {
      filtered = index.filter((z) => z.hay.includes(q)).slice(0, MAX_RESULTS);
    } else {
      // The current zone first, then the rest in list order.
      const cur = index.find((z) => z.zone === tz);
      filtered = [cur, ...index.filter((z) => z.zone !== tz)].filter(Boolean).slice(0, MAX_RESULTS);
    }
    if (!filtered.length) {
      listEl.appendChild(h("div", { class: "tz-empty" }, t("noTz")));
      searchInput.removeAttribute("aria-activedescendant");
      return;
    }
    filtered.forEach((z, idx) => {
      const selected = z.zone === tz;
      listEl.appendChild(h("div", {
        id: `${listId}-${idx}`,
        role: "option",
        class: `tz-opt${idx === activeIdx ? " is-active" : ""}`,
        "aria-selected": selected ? "true" : "false",
        onpointerdown: (e) => e.preventDefault(),
        onclick: () => select(z.zone),
        onpointermove: () => {
          if (activeIdx !== idx) {
            activeIdx = idx;
            syncActive(false);
          }
        },
      },
        h("span", { class: "tz-opt-main" },
          h("span", { class: "tz-opt-name" }, z.name),
          h("span", { class: "tz-opt-city" }, z.city)
        ),
        h("span", { class: "tz-opt-time" }, nowLabel(z.zone)),
        selected ? icon("check", 18) : null
      ));
    });
    syncActive(false);
  }

  function syncActive(scroll = true) {
    listEl.querySelectorAll(".tz-opt").forEach((el, i) => {
      el.classList.toggle("is-active", i === activeIdx);
      if (i === activeIdx && scroll) el.scrollIntoView({ block: "nearest" });
    });
    searchInput.setAttribute("aria-activedescendant", `${listId}-${activeIdx}`);
  }

  function select(zone) {
    const changed = zone !== tz;
    tz = zone;
    updateButton();
    close(true);
    if (changed) onChange(zone);
  }

  function onOutside(e) {
    if (!root.contains(e.target)) close(false);
  }

  function openPop() {
    open = true;
    query = "";
    searchInput.value = "";
    activeIdx = 0;
    const r = triggerBtn.getBoundingClientRect();
    const below = window.innerHeight - r.bottom;
    const upward = below < 380 && r.top > below;
    pop.classList.toggle("is-above", upward);
    pop.classList.toggle("is-below", !upward);
    pop.hidden = false;
    triggerBtn.setAttribute("aria-expanded", "true");
    renderList();
    searchInput.focus();
    document.addEventListener("pointerdown", onOutside);
  }

  function close(refocus) {
    if (!open) return;
    open = false;
    pop.hidden = true;
    triggerBtn.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", onOutside);
    if (refocus) triggerBtn.focus();
  }

  // Keep the shown local time current.
  const timer = setInterval(updateButton, 30_000);
  updateButton();

  return {
    el: root,
    setState(newTz, newH12) {
      tz = newTz;
      h12 = newH12;
      updateButton();
      if (open) renderList();
    },
    destroy() {
      clearInterval(timer);
      document.removeEventListener("pointerdown", onOutside);
    },
  };
}
