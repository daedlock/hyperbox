import { h, icon, clear, announce, createDelayedLoader, spinner, isStacked, prefersReducedMotion, mailHostButton } from "../lib/dom.js";
import { t, getLocale, isRtl } from "../lib/i18n.js";
import {
  todayKey,
  parseDateStr,
  parseMonthStr,
  monthRange,
  addMonths,
  addDaysStr,
  firstDayOfWeek,
  formatMonthYear,
  monthYearParts,
  weekdayLabels,
  formatDayHeading,
  formatFullDate,
  formatNumber,
  formatTime,
  dateKeyInZone,
  pad,
} from "../lib/tz.js";
import { createTzPicker } from "./tzpicker.js";

/**
 * The month calendar (calEl) and the list of times for the chosen day (timesEl).
 * The event card places the two side by side, or one under the other on narrow screens.
 */
export function createPicker({
  fetchSlots,
  host,
  showSeatsLeft = false,
  initialTz,
  initialHour12,
  initialDate = null,
  initialMonth = null,
  initialStart = null,
  initialPick = null,
  nextLabel = t("next"),
  nextBusyLabel = null,
  onTzChange = null,
  onHour12Change = null,
  onOpenChange = null,
  onNext,
  onStartUnavailable = null,
  onStartPreselected = null,
  onEmpty = null,
}) {
  let tz = initialTz;
  let hour12 = initialHour12;
  let today = todayKey(tz);

  let [viewYear, viewMonth] = parseDateStr(today);
  const startAt = initialStart || initialPick;
  if (startAt && !Number.isNaN(Date.parse(startAt))) {
    [viewYear, viewMonth] = parseDateStr(dateKeyInZone(startAt, tz));
  } else if (parseDateStr(initialDate)) {
    [viewYear, viewMonth] = parseDateStr(initialDate);
  } else if (parseMonthStr(initialMonth)) {
    [viewYear, viewMonth] = parseMonthStr(initialMonth);
  }
  if (isBeforeThisMonth(viewYear, viewMonth)) [viewYear, viewMonth] = parseDateStr(today);

  let monthDays = new Map();
  let nextDate = null;
  let selectedDate = null;
  let selectedSlots = [];
  let pickedStart = null;
  let focusedDate = null;
  let loading = false;
  let errorMsg = null;
  let notice = null;
  let busy = false;
  let firstLoad = true;
  let pendingStart = initialStart;
  let pendingPick = initialStart ? null : initialPick;
  let pendingDate = initialDate;
  let abortCtrl = null;
  let destroyed = false;
  let rows = [];
  let activeRow = 0;

  const uid = Math.random().toString(36).slice(2, 8);
  const monthId = `cal-month-${uid}`;
  const timesHeadId = `times-head-${uid}`;

  /* ----- Calendar column ----- */
  const calEl = h("div", { class: "ev-cal" });
  const topSlot = h("div");
  const bannerSlot = h("div", { class: "pick-banner" });
  const pickHead = h("div", { class: "pick-head" }, h("h2", { class: "pick-title" }, t("selectDateTime")), topSlot, bannerSlot);
  const monthLabel = h("h3", { class: "cal-month", id: monthId, "aria-live": "polite" });
  const prevBtn = h("button", {
    type: "button",
    class: "round-btn",
    "aria-label": t("prevMonth"),
    onclick: () => shiftMonth(-1),
  }, icon("chevLeft", 20, "ic flip-rtl"));
  const nextBtn = h("button", {
    type: "button",
    class: "round-btn",
    "aria-label": t("nextMonth"),
    onclick: () => shiftMonth(1),
  }, icon("chevRight", 20, "ic flip-rtl"));
  const gridEl = h("div", { class: "cal-grid", role: "grid", "aria-labelledby": monthId });
  const overlay = h("div", { class: "cal-empty", hidden: true });
  const tzPicker = createTzPicker({
    timezone: tz,
    hour12,
    onChange: (newTz) => {
      tz = newTz;
      today = todayKey(tz);
      if (onTzChange) onTzChange(tz);
      loadMonth({ revalidate: true });
    },
  });
  calEl.append(
    pickHead,
    h("div", { class: "cal-nav" }, prevBtn, monthLabel, nextBtn),
    h("div", { class: "cal-body" }, gridEl, overlay),
    tzPicker.el
  );

  /* ----- Times column ----- */
  const dayShort = h("span", { class: "times-day-short" });
  const dayLong = h("span", { class: "times-day-long" });
  const timesDay = h("h3", { class: "times-day", id: timesHeadId }, dayShort, dayLong);
  // A language with short labels ("12", "24") names the formats in full for screen readers.
  const h12Btn = h("button", { type: "button", "aria-label": t("hour12Name") || null, onclick: () => setHour12(true) }, t("hour12"));
  const h24Btn = h("button", { type: "button", "aria-label": t("hour24Name") || null, onclick: () => setHour12(false) }, t("hour24"));
  const listEl = h("div", {
    class: "times-list",
    role: "list",
    "aria-labelledby": timesHeadId,
    onscroll: () => updateFade(),
    onanimationend: (e) => { if (e.target === listEl) listEl.classList.remove("step-in"); },
  });
  const hintEl = h("p", { class: "times-hint", "aria-hidden": "true" }, t("pickDayHint"));
  const timesEl = h("div", { class: "ev-times" },
    hintEl,
    h("div", { class: "ev-times-inner" },
      h("div", { class: "times-head" },
        timesDay,
        h("div", { class: "seg", role: "group", "aria-label": t("timeFormat") }, h12Btn, h24Btn)
      ),
      listEl
    )
  );

  // The times header sits on the month row's line, however tall the title, chips and banner are.
  const headObserver = typeof ResizeObserver === "function"
    ? new ResizeObserver(([entry]) => {
        const height = entry.borderBoxSize?.[0]?.blockSize ?? pickHead.offsetHeight;
        timesEl.style.setProperty("--pick-head-h", `${height}px`);
      })
    : null;
  headObserver?.observe(pickHead);

  function isBeforeThisMonth(y, m) {
    const [ty, tm] = parseDateStr(today);
    return y < ty || (y === ty && m < tm);
  }

  function isInView(dateStr) {
    const p = parseDateStr(dateStr);
    return Boolean(p) && p[0] === viewYear && p[1] === viewMonth;
  }

  function setHour12(val) {
    if (hour12 === val) return;
    hour12 = val;
    tzPicker.setState(tz, hour12);
    if (onHour12Change) onHour12Change(hour12);
    renderTimes();
  }

  function shiftMonth(delta, focusDate = null) {
    const [ny, nm] = addMonths(viewYear, viewMonth, delta);
    if (isBeforeThisMonth(ny, nm)) return;
    viewYear = ny;
    viewMonth = nm;
    loadMonth({ focusDate });
  }

  function jumpTo(dateStr) {
    const p = parseDateStr(dateStr);
    if (!p) return;
    viewYear = p[0];
    viewMonth = p[1];
    pendingDate = dateStr;
    loadMonth({ focusDate: dateStr });
  }

  async function loadMonth({ focusDate = null, revalidate = false, focusDay = false } = {}) {
    if (abortCtrl) abortCtrl.abort();
    abortCtrl = new AbortController();
    const { signal } = abortCtrl;
    const { from, to } = monthRange(viewYear, viewMonth);

    loading = true;
    monthDays = new Map();
    nextDate = null;
    if (revalidate && selectedDate && !isInView(selectedDate)) closeDay();
    renderCalendar();
    if (focusDate) focusGridCell(focusDate);

    const delayed = createDelayedLoader(() => {
      if (!destroyed && loading) gridEl.classList.add("is-loading");
    }, 300);

    try {
      const data = await fetchSlots({ from, to, tz, signal });
      if (destroyed || signal.aborted) return;
      delayed.cancel();
      loading = false;
      if (errorMsg) {
        errorMsg = null;
        renderBanner();
      }
      for (const d of data.days || []) {
        if (d.slots && d.slots.length) monthDays.set(d.date, d.slots);
      }
      nextDate = data.next || null;

      const wasFirst = firstLoad;
      firstLoad = false;
      if (wasFirst && monthDays.size === 0) {
        if (!nextDate && onEmpty) {
          onEmpty();
          return;
        }
        // Nothing free in the first month: open on the month of the next free day, with no day selected.
        if (nextDate && !pendingStart && !pendingPick) {
          [viewYear, viewMonth] = parseDateStr(nextDate);
          loadMonth();
          return;
        }
      }

      if (pendingStart || pendingPick) {
        const wanted = pendingStart || pendingPick;
        const isStart = Boolean(pendingStart);
        pendingStart = null;
        pendingPick = null;
        pendingDate = null;
        const key = dateKeyInZone(wanted, tz);
        const match = (monthDays.get(key) || []).find((s) => Date.parse(s.start) === Date.parse(wanted));
        if (match) {
          openDay(key, { speak: false, scroll: !isStart });
          pick(match.start, { focus: false });
          if (isStart && onStartPreselected) onStartPreselected(match.start, tz);
          return;
        }
        if (isStart && onStartUnavailable) onStartUnavailable();
      }

      if (pendingDate) {
        const d = pendingDate;
        pendingDate = null;
        if (monthDays.has(d)) {
          openDay(d, { speak: true, scroll: false, focus: Boolean(focusDate) });
          return;
        }
      } else if (revalidate && selectedDate) {
        if (monthDays.has(selectedDate)) {
          selectedSlots = monthDays.get(selectedDate);
          if (pickedStart && !selectedSlots.some((s) => s.start === pickedStart)) pickedStart = null;
          renderTimes();
        } else {
          closeDay();
        }
      }

      renderCalendar();
      if (focusDate) focusGridCell(focusDate);
      else if (focusDay) focusRovingDay();
    } catch (err) {
      if (destroyed || signal.aborted) return;
      delayed.cancel();
      loading = false;
      firstLoad = false;
      errorMsg = t("networkErr");
      const retryHadFocus = bannerSlot.contains(document.activeElement);
      renderBanner();
      renderCalendar();
      if (retryHadFocus) bannerSlot.querySelector("button")?.focus();
    }
  }

  function focusGridCell(dateStr) {
    const btn = gridEl.querySelector(`button[data-date="${dateStr}"]`);
    if (btn && !gridEl.inert) btn.focus();
    else if (gridEl.inert) overlay.querySelector("button, a")?.focus();
  }

  /** The selected day, else the day that holds the grid's tab stop. */
  function focusRovingDay() {
    const btn = gridEl.querySelector("button.is-selected") || gridEl.querySelector('button[tabindex="0"]');
    if (btn && !gridEl.inert) btn.focus();
  }

  function onGridKeyDown(e, dateStr) {
    const rtl = isRtl();
    let delta = 0;
    const weekStart = firstDayOfWeek(getLocale());
    const [y, m, d] = parseDateStr(dateStr);
    const col = (new Date(Date.UTC(y, m - 1, d)).getUTCDay() - weekStart + 7) % 7;
    switch (e.key) {
      case "ArrowRight": delta = rtl ? -1 : 1; break;
      case "ArrowLeft": delta = rtl ? 1 : -1; break;
      case "ArrowDown": delta = 7; break;
      case "ArrowUp": delta = -7; break;
      case "Home": delta = -col; break;
      case "End": delta = 6 - col; break;
      case "PageDown":
      case "PageUp": {
        e.preventDefault();
        const step = e.key === "PageDown" ? 1 : -1;
        const [ny, nm] = addMonths(viewYear, viewMonth, step);
        const days = monthRange(ny, nm).daysInMonth;
        shiftMonth(step, `${ny}-${pad(nm)}-${pad(Math.min(d, days))}`);
        return;
      }
      case "Enter":
      case " ":
        e.preventDefault();
        if (monthDays.has(dateStr)) openDay(dateStr, { focusTime: true });
        return;
      default:
        return;
    }
    e.preventDefault();
    const target = addDaysStr(dateStr, delta);
    const tp = parseDateStr(target);
    if (!tp) return;
    if (tp[0] !== viewYear || tp[1] !== viewMonth) {
      if (isBeforeThisMonth(tp[0], tp[1])) return;
      viewYear = tp[0];
      viewMonth = tp[1];
      focusedDate = target;
      loadMonth({ focusDate: target });
    } else {
      focusedDate = target;
      renderCalendar();
      focusGridCell(target);
    }
  }

  function openDay(dateStr, { speak = true, scroll = true, focus = false, focusTime = false } = {}) {
    const wasOpen = Boolean(selectedDate);
    const otherDay = wasOpen && selectedDate !== dateStr;
    selectedDate = dateStr;
    focusedDate = dateStr;
    selectedSlots = monthDays.get(dateStr) || [];
    pickedStart = null;
    activeRow = 0;
    renderCalendar();
    renderTimes();
    if (otherDay) replayStepIn(listEl);
    if (!wasOpen && onOpenChange) onOpenChange(true);
    if (focusTime && rows.length) rows[0].timeBtn.focus({ preventScroll: true });
    else if (focus) focusGridCell(dateStr);
    if (speak) {
      const date = formatDayHeading(dateStr, getLocale());
      const n = selectedSlots.length;
      announce(n === 1 ? t("oneTimeOn", { date }) : t("timesOn", { n: formatNumber(n, getLocale()), date }));
    }
    if (scroll && isStacked()) {
      requestAnimationFrame(() => timesEl.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "start" }));
    }
  }

  function closeDay() {
    const wasOpen = Boolean(selectedDate);
    selectedDate = null;
    selectedSlots = [];
    pickedStart = null;
    if (wasOpen && onOpenChange) onOpenChange(false);
  }

  function renderCalendar() {
    const loc = getLocale();
    clear(monthLabel);
    monthLabel.append(...monthYearParts(viewYear, viewMonth, loc)
      .map((part) => (part.type === "year" ? h("span", { class: "cal-year" }, part.value) : part.value)));
    prevBtn.disabled = isBeforeThisMonth(...addMonths(viewYear, viewMonth, -1));
    gridEl.classList.remove("is-loading");
    clear(gridEl);

    const weekStart = firstDayOfWeek(loc);
    const { daysInMonth, firstDow } = monthRange(viewYear, viewMonth);
    const lead = (firstDow - weekStart + 7) % 7;
    const monthKey = `${viewYear}-${pad(viewMonth)}`;
    const firstAvail = [...monthDays.keys()].sort()[0];
    const tabTarget = [focusedDate, selectedDate, firstAvail, today, `${monthKey}-01`]
      .find((d) => d && d.startsWith(monthKey) && Number(d.slice(8)) <= daysInMonth);

    const headRow = h("div", { class: "cal-row", role: "row" });
    for (const wd of weekdayLabels(loc, weekStart)) {
      headRow.appendChild(h("div", { class: "cal-wd", role: "columnheader", "aria-label": wd.long }, h("span", { "aria-hidden": "true" }, wd.short)));
    }
    gridEl.appendChild(headRow);

    const weeks = Math.ceil((lead + daysInMonth) / 7);
    for (let r = 0; r < weeks; r++) {
      const row = h("div", { class: "cal-row", role: "row" });
      for (let c = 0; c < 7; c++) {
        const dayNum = r * 7 + c - lead + 1;
        if (dayNum < 1 || dayNum > daysInMonth) {
          row.appendChild(h("div", { class: "cal-cell", role: "gridcell" }));
          continue;
        }
        const dateStr = `${monthKey}-${pad(dayNum)}`;
        const avail = monthDays.has(dateStr);
        const selected = selectedDate === dateStr;
        const isToday = today === dateStr;
        const label = formatFullDate(dateStr, "UTC", loc);
        const btn = h("button", {
          type: "button",
          class: `cal-day${avail ? " is-avail" : ""}${selected ? " is-selected" : ""}${isToday ? " is-today" : ""}`,
          "data-date": dateStr,
          tabindex: dateStr === tabTarget ? "0" : "-1",
          "aria-disabled": avail ? null : "true",
          "aria-current": isToday ? "date" : null,
          "aria-label": label,
          onclick: () => {
            focusedDate = dateStr;
            if (avail) openDay(dateStr);
          },
          onkeydown: (e) => onGridKeyDown(e, dateStr),
        }, formatNumber(dayNum, loc));
        row.appendChild(h("div", { class: "cal-cell", role: "gridcell", "aria-selected": selected ? "true" : "false" }, btn));
      }
      gridEl.appendChild(row);
    }
    renderOverlay();
  }

  /** Plays the step-in again on an element that stays in the page. */
  function replayStepIn(el) {
    el.classList.remove("step-in");
    void el.offsetWidth;
    el.classList.add("step-in");
  }

  /**
   * The hint shows until a day opens, while a day of the month can open or a failed load can be tried again.
   * A load keeps its state.
   */
  function syncHint() {
    if (loading) return;
    const shown = !selectedDate && (monthDays.size > 0 || Boolean(errorMsg));
    hintEl.classList.toggle("is-shown", shown);
    if (shown) hintEl.removeAttribute("aria-hidden");
    else hintEl.setAttribute("aria-hidden", "true");
  }

  /** A month with no free times: a note over the dimmed month, which leaves the accessibility tree while dim. */
  function renderOverlay() {
    syncHint();
    clear(overlay);
    const empty = !loading && !errorMsg && monthDays.size === 0;
    overlay.hidden = !empty;
    gridEl.classList.toggle("is-dim", empty);
    gridEl.inert = empty;
    if (empty) gridEl.setAttribute("aria-hidden", "true");
    else gridEl.removeAttribute("aria-hidden");
    if (!empty) return;
    overlay.appendChild(h("div", { class: "cal-empty-box", role: "status" },
      h("span", null, t("noTimesMonth", { month: formatMonthYear(viewYear, viewMonth, getLocale()) })),
      nextDate
        ? h("button", { type: "button", class: "btn btn-outline btn-sm", onclick: () => jumpTo(nextDate) }, t("viewNext"), icon("chevRight", 16, "ic flip-rtl"))
        : mailHostButton(host)
    ));
  }

  /** One banner above the month: a failed load (with "Try again"), else a note such as a taken time. */
  function renderBanner() {
    clear(bannerSlot);
    pickHead.classList.toggle("has-banner", Boolean(errorMsg || notice));
    if (errorMsg) {
      const retry = h("button", {
        type: "button",
        class: "link-btn",
        onclick: () => loadMonth({ revalidate: true, focusDay: bannerSlot.contains(document.activeElement) }),
      }, t("retry"));
      bannerSlot.appendChild(h("div", { class: "banner banner-error", role: "alert" },
        icon("alert", 20), h("span", null, errorMsg), retry));
    } else if (notice) {
      bannerSlot.appendChild(h("div", { class: "banner banner-error", role: "alert" }, icon("alert", 20), h("span", null, notice)));
    }
  }

  function slotLabel(slot) {
    return formatTime(slot.start, tz, hour12, getLocale());
  }

  function seatsLabel(slot) {
    if (!showSeatsLeft || typeof slot.seatsLeft !== "number") return null;
    return slot.seatsLeft === 1 ? t("oneSpotLeft") : t("spotsLeft", { n: formatNumber(slot.seatsLeft, getLocale()) });
  }

  function renderTimes() {
    const loc = getLocale();
    h12Btn.setAttribute("aria-pressed", hour12 ? "true" : "false");
    h24Btn.setAttribute("aria-pressed", hour12 ? "false" : "true");
    dayShort.textContent = selectedDate ? formatDayHeading(selectedDate, loc, true) : "";
    dayLong.textContent = selectedDate ? formatDayHeading(selectedDate, loc) : "";
    clear(listEl);
    rows = selectedSlots.map((slot, idx) => {
      const label = slotLabel(slot);
      const seats = seatsLabel(slot);
      const timeBtn = h("button", {
        type: "button",
        class: "slot",
        "aria-pressed": "false",
        onclick: () => pick(slot.start),
        onkeydown: (e) => onSlotKeyDown(e, idx),
      }, h("span", null, label), seats ? h("span", { class: "slot-seats" }, seats) : null);
      const nextBtnEl = h("button", {
        type: "button",
        class: "slot-next",
        "aria-label": t("nextFor", { time: label }),
        onclick: () => confirm(slot.start),
        onkeydown: (e) => onSlotKeyDown(e, idx),
      }, h("span", null, nextLabel));
      const row = h("div", { class: "slot-row", role: "listitem" }, timeBtn, nextBtnEl);
      return { start: slot.start, row, timeBtn, nextBtn: nextBtnEl, busy: false };
    });
    listEl.append(...rows.map((r) => r.row));
    if (activeRow >= rows.length) activeRow = 0;
    syncPicked();
    requestAnimationFrame(updateFade);
  }

  /** The times are one tab stop: arrows move between them, Escape puts a picked time back. */
  function onSlotKeyDown(e, idx) {
    let target = null;
    switch (e.key) {
      case "ArrowDown": target = Math.min(idx + 1, rows.length - 1); break;
      case "ArrowUp": target = Math.max(idx - 1, 0); break;
      case "Home": target = 0; break;
      case "End": target = rows.length - 1; break;
      case "Escape":
        if (!pickedStart) return;
        e.preventDefault();
        pickedStart = null;
        activeRow = idx;
        syncPicked();
        rows[idx].timeBtn.focus();
        return;
      default:
        return;
    }
    e.preventDefault();
    activeRow = target;
    syncPicked();
    rows[target].timeBtn.focus();
    rows[target].row.scrollIntoView({ block: "nearest" });
  }

  function pick(start, { focus = true } = {}) {
    pickedStart = start;
    const idx = rows.findIndex((x) => x.start === start);
    if (idx >= 0) activeRow = idx;
    syncPicked();
    const r = rows[idx];
    if (!r) return;
    if (!focus) return;
    r.nextBtn.focus({ preventScroll: true });
    r.row.scrollIntoView({ block: "nearest", behavior: prefersReducedMotion() ? "auto" : "smooth" });
  }

  function syncPicked() {
    rows.forEach((r, idx) => {
      const on = r.start === pickedStart;
      r.row.classList.toggle("is-picked", on);
      r.timeBtn.setAttribute("aria-pressed", on ? "true" : "false");
      r.timeBtn.tabIndex = idx === activeRow ? 0 : -1;
      r.nextBtn.tabIndex = on ? 0 : -1;
      r.nextBtn.disabled = on && busy;
      if (on) r.nextBtn.removeAttribute("aria-hidden");
      else r.nextBtn.setAttribute("aria-hidden", "true");
      // The label stays the same node, so it can fade in after the button starts to grow.
      if (r.busy !== (on && busy)) {
        r.busy = on && busy;
        r.nextBtn.replaceChildren(...(r.busy ? [spinner(), h("span", null, nextBusyLabel || nextLabel)] : [h("span", null, nextLabel)]));
      }
    });
  }

  async function confirm(start) {
    if (busy) return;
    busy = true;
    syncPicked();
    try {
      await onNext(start, tz);
    } finally {
      if (!destroyed) {
        busy = false;
        syncPicked();
      }
    }
  }

  function updateFade() {
    const more = listEl.scrollHeight - listEl.scrollTop - listEl.clientHeight > 4;
    listEl.classList.toggle("has-more", more);
  }

  function setBanner(msg) {
    notice = msg;
    renderBanner();
  }

  renderCalendar();
  renderTimes();
  loadMonth();

  return {
    calEl,
    timesEl,
    topSlot,
    setBanner,
    isOpen: () => Boolean(selectedDate),
    /** Loads the month again; with focus, the selected (or roving) day takes focus after the load. */
    refresh({ focus = false } = {}) {
      pickedStart = null;
      loadMonth({ revalidate: true, focusDay: focus });
    },
    getTimezone: () => tz,
    getHour12: () => hour12,
    destroy() {
      destroyed = true;
      if (abortCtrl) abortCtrl.abort();
      headObserver?.disconnect();
      tzPicker.destroy();
    },
  };
}
