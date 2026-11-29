import {
  h,
  icon,
  clear,
  avatar,
  card,
  fillCard,
  locationIconName,
  renderParagraphs,
  announce,
  isStacked,
  whenLine,
  mailHostButton,
  firstName,
} from "../lib/dom.js";
import { t, getLocale } from "../lib/i18n.js";
import { api } from "../lib/api.js";
import {
  detectZone,
  detectHour12,
  isValidZone,
  formatWhen,
  formatNumber,
  addMinutesIso,
  zoneName,
} from "../lib/tz.js";
import { createPicker } from "./picker.js";

const DEV_HOST = ["127.0.0.1", "localhost"].includes(location.hostname);

/**
 * The event page: who and what on the left, the month and the day's times on the right,
 * then the details form (step 2). Reschedule uses the same card with `reschedule` set.
 */
export function renderEvent({
  host,
  eventType,
  single = null,
  query,
  navigate,
  onBooked,
  onGone,
  reschedule = null,
}) {
  const hideDetails = query.get("hide_details") === "1";
  const durations = eventType.durations?.length ? eventType.durations : [eventType.defaultDuration || 30];
  const qDur = Number(query.get("duration"));
  let duration = durations.includes(qDur) ? qDur : (eventType.defaultDuration || durations[0]);

  const qTz = query.get("tz");
  let tz = isValidZone(qTz) ? qTz : (reschedule?.timezone || detectZone());
  let hour12 = detectHour12(getLocale());

  let step = "pick";
  let chosenStart = null;
  let picker = null;

  const locations = eventType.locations || [];
  const formState = {
    name: query.get("name") || "",
    email: query.get("email") || "",
    guests: [],
    guestsOpen: false,
    guestDraft: "",
    // With more than one place the invitee chooses one; until then the panel shows "Google Meet +2".
    locIndex: locations.length > 1 ? null : 0,
    locValue: "",
    answers: {},
    website: "",
    errors: {},
    formError: null,
  };
  (eventType.questions || []).forEach((q, idx) => {
    const val = query.get(`a${idx + 1}`);
    if (q.kind === "choices") formState.answers[q.id] = val ? val.split(",").map((s) => s.trim()).filter(Boolean) : [];
    else formState.answers[q.id] = val || "";
  });

  const root = card(`card-event cal-${eventType.color || 1}${hideDetails ? " is-no-details" : ""}`);
  const info = hideDetails ? null : h("aside", { class: "ev-info" });
  const main = h("section", { class: "ev-main" });
  fillCard(root, info, main);

  function setOpen(open) {
    root.classList.toggle("is-open", open && step === "pick");
  }

  function durationChips() {
    if (durations.length <= 1) return null;
    const loc = getLocale();
    return h("div", { class: "chips", role: "group", "aria-label": t("duration") },
      durations.map((d) => h("button", {
        type: "button",
        class: "chip",
        "aria-pressed": d === duration ? "true" : "false",
        onclick: () => {
          if (duration === d) return;
          duration = d;
          chosenStart = null;
          renderInfo();
          if (step !== "pick") showPick();
          else renderPickTop();
          picker.refresh();
        },
      }, t("min", { n: formatNumber(d, loc) })))
    );
  }

  function metaRow(iconName, content, cls = "") {
    return h("li", { class: `meta-row${cls ? ` ${cls}` : ""}` }, icon(iconName, 20), h("span", null, content));
  }

  /** The chosen place, or the first one and how many more until the invitee chooses. */
  function chosenLocationRow(loc) {
    if (!locations.length) return null;
    const chosen = formState.locIndex == null ? null : locations[formState.locIndex];
    const shown = chosen || locations[0];
    const text = chosen || locations.length === 1
      ? shown.label
      : `${shown.label} +${formatNumber(locations.length - 1, loc)}`;
    return metaRow(locationIconName(shown.kind), h("span", { dir: "auto" }, text));
  }

  /**
   * Picking: the options (durations, every place). The form step: the facts in reading order,
   * duration, date and time, zone, place. On a step change the rows step in with the other side.
   */
  function renderInfo({ stepIn = false } = {}) {
    if (!info) return;
    clear(info);
    const loc = getLocale();
    const linked = !single && !reschedule && eventType.kind !== "one_off";
    const profileHref = `/${encodeURIComponent(host.slug)}`;
    const hostName = linked
      ? h("a", {
          href: profileHref,
          class: "ev-host-name",
          onclick: (e) => {
            if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
            e.preventDefault();
            navigate(profileHref);
          },
        }, host.name)
      : h("span", { class: "ev-host-name" }, host.name);

    const meta = h("ul", { class: `meta${stepIn ? " step-in" : ""}` });
    const durationText = t("min", { n: formatNumber(duration, loc) });
    if (step === "form" && chosenStart) {
      meta.append(
        metaRow("clock", durationText),
        metaRow("calendar", whenLine(formatWhen(chosenStart, addMinutesIso(chosenStart, duration), tz, hour12, loc)), "is-strong"),
        metaRow("globe", zoneName(tz, loc))
      );
      const place = chosenLocationRow(loc);
      if (place) meta.appendChild(place);
    } else {
      meta.appendChild(durations.length > 1
        ? h("li", { class: "meta-row has-chips" }, icon("clock", 20), durationChips())
        : metaRow("clock", durationText));
      for (const l of locations) meta.appendChild(metaRow(locationIconName(l.kind), h("span", { dir: "auto" }, l.label)));
    }
    if (eventType.seats > 1) meta.appendChild(metaRow("users", t("groupEvent")));
    if (eventType.requiresApproval) meta.appendChild(metaRow("info", t("requiresApproval")));
    if (reschedule) {
      meta.appendChild(h("li", { class: "meta-row is-former" }, icon("calendar", 20),
        h("span", null,
          h("span", { class: "former-label" }, t("formerTime")),
          whenLine(formatWhen(reschedule.start, reschedule.end, tz, hour12, loc), "former-time")
        )
      ));
    }

    info.append(...[
      reschedule?.onBack
        ? h("button", { type: "button", class: "round-btn is-outline ev-back", "aria-label": t("back"), onclick: reschedule.onBack },
            icon("arrowLeft", 20, "ic flip-rtl"))
        : null,
      h("div", { class: "ev-host" }, avatar(host, 48), hostName),
      h("h1", { class: "ev-title", dir: "auto" }, eventType.title),
      meta,
      eventType.description ? h("div", { class: "ev-desc" }, renderParagraphs(eventType.description)) : null
    ].filter(Boolean));
  }

  function renderPickTop() {
    clear(picker.topSlot);
    if (hideDetails && durations.length > 1) picker.topSlot.appendChild(durationChips());
  }

  /** No free times at all: the info panel stays, and the month's place says so with one way forward. */
  function showEmpty() {
    step = "empty";
    setOpen(false);
    clear(main);
    const loc = getLocale();
    const title = Number.isFinite(eventType.horizonDays)
      ? t("noFreeTitleDays", { n: formatNumber(eventType.horizonDays, loc) })
      : t("noFreeTitle");
    main.appendChild(h("div", { class: "ev-empty step-in", role: "status" },
      h("div", { class: "state-icon tone-accent", "aria-hidden": "true" }, icon("calendar", 24)),
      h("h2", { class: "ev-empty-title" }, title),
      host.email ? h("p", { class: "ev-empty-desc" }, t("noFreeDesc", { name: firstName(host.name) })) : null,
      mailHostButton(host)
    ));
  }

  function showPick() {
    step = "pick";
    root.classList.remove("is-form");
    clear(main);
    // Back from the form: the month and the day's times come in together.
    picker.calEl.classList.add("step-in");
    picker.timesEl.classList.add("step-in");
    main.append(picker.calEl, picker.timesEl);
    setOpen(picker.isOpen());
    renderPickTop();
  }

  async function showForm(startIso, currentTz, { reveal = false } = {}) {
    chosenStart = startIso;
    tz = currentTz;
    hour12 = picker.getHour12();
    picker.setBanner(null);
    const { mountBookingForm } = await import("./form.js");
    step = "form";
    root.classList.remove("is-open");
    root.classList.add("is-form");
    renderInfo({ stepIn: true });
    clear(main);
    const formWrap = h("div", { class: "ev-form step-in" });
    main.appendChild(formWrap);
    mountBookingForm({
      container: formWrap,
      host,
      eventType,
      single,
      chosenStart,
      duration,
      tz,
      hour12,
      formState,
      onLocationChange: renderInfo,
      onBack: () => {
        chosenStart = null;
        renderInfo({ stepIn: true });
        showPick();
        picker.timesEl.querySelector(".slot-next[tabindex='0']")?.focus();
      },
      onTaken: () => {
        chosenStart = null;
        renderInfo({ stepIn: true });
        showPick();
        picker.setBanner(t("taken"));
        picker.refresh({ focus: true });
        announce(t("taken"), "assertive");
      },
      onGone,
      onBooked,
    });
    // After "Next" the form starts in view: its header on narrow screens, else the card's top.
    if (reveal && isStacked()) formWrap.scrollIntoView({ block: "start" });
    else if (reveal && root.getBoundingClientRect().top < 0) root.scrollIntoView({ block: "start" });
  }

  picker = createPicker({
    host,
    showSeatsLeft: Boolean(eventType.seats > 1 && eventType.showSeatsLeft),
    initialTz: tz,
    initialHour12: hour12,
    initialDate: query.get("date"),
    initialMonth: query.get("month"),
    initialStart: reschedule ? null : query.get("start"),
    initialPick: DEV_HOST ? query.get("pick") : null,
    nextLabel: reschedule ? t("confirm") : t("next"),
    nextBusyLabel: reschedule ? t("rescheduling") : null,
    onTzChange: (newTz) => {
      tz = newTz;
      renderInfo();
    },
    onHour12Change: (val) => {
      hour12 = val;
      renderInfo();
    },
    onOpenChange: setOpen,
    onStartUnavailable: () => {
      picker.setBanner(t("taken"));
      announce(t("taken"), "assertive");
    },
    onStartPreselected: (start, zone) => showForm(start, zone),
    onEmpty: showEmpty,
    onNext: (start, zone) => (reschedule ? reschedule.submit(start, zone) : showForm(start, zone, { reveal: true })),
    fetchSlots: ({ from, to, tz: reqTz, signal }) =>
      api.getSlots(host.slug, eventType.slug, {
        from,
        to,
        tz: reqTz,
        duration,
        single: single || undefined,
        reschedule: reschedule?.token,
      }, signal),
  });

  renderInfo();
  showPick();
  picker.calEl.classList.remove("step-in");
  picker.timesEl.classList.remove("step-in");

  return {
    el: root,
    setBanner: (msg) => picker.setBanner(msg),
    refresh: (opts) => picker.refresh(opts),
    destroy() {
      picker.destroy();
    },
  };
}
