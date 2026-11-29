import { h, icon, avatar, card, locationIconName, isHttpUrl, renderRichText, announce, spinner, firstName, whenLine, withNode } from "../lib/dom.js";
import { t, getLocale } from "../lib/i18n.js";
import { api } from "../lib/api.js";
import { detectZone, detectHour12, formatWhen, zoneName } from "../lib/tz.js";

/** A sentence that names the invitee's address, set apart so it keeps its own direction. */
const withEmail = (text, b) => withNode(text, "email", h("bdi", null, b.email));

const STATUS = {
  confirmed: {
    badge: "check",
    tone: "tone-success",
    title: () => t("scheduled"),
    desc: (_, b) => withEmail(t("scheduledDesc"), b),
  },
  pending: {
    badge: "clock",
    tone: "tone-warning",
    title: (n) => t("pendingTitle", { name: n }),
    desc: (n, b) => withEmail(t("pendingDesc", { name: n }), b),
  },
  canceled: { badge: "x", tone: "tone-neutral", title: () => t("canceledTitle"), desc: () => t("canceledDesc") },
  declined: { badge: "x", tone: "tone-danger", title: () => t("declinedTitle"), desc: (n) => t("declinedDesc", { name: n }) },
};

/** The confirmation page and the manage page (/booking/:token): view, cancel, reschedule. */
export function renderBooking({ booking: initialBooking, navigate }) {
  let booking = initialBooking;
  let mode = "view";
  let cancelReason = "";
  let busy = false;
  let notice = null;
  let errorMsg = null;
  let tooLatePolicy = null;
  let rescheduleView = null;
  let shownMode = null;

  const hour12 = detectHour12(getLocale());
  const root = h("div", { class: "view" });

  const hostFirst = () => firstName(booking.host?.name);
  const displayTz = () => booking.timezone || detectZone();
  const isLive = () => booking.status === "confirmed" || booking.status === "pending";

  function setMode(next, { note = null } = {}) {
    mode = next;
    errorMsg = null;
    notice = note;
    render();
  }

  function header(info) {
    return [
      h("div", { class: "done-avatar" },
        avatar(booking.host, 64),
        h("span", { class: `done-badge ${info.tone}`, "aria-hidden": "true" }, icon(info.badge, 16))
      ),
      h("h1", { class: "done-title" }, info.title(hostFirst())),
      h("p", { class: "done-desc" }, info.desc(hostFirst(), booking)),
    ];
  }

  function row(iconName, content, cls = "") {
    return h("div", { class: `meta-row${cls ? ` ${cls}` : ""}` }, icon(iconName, 20), h("span", null, content));
  }

  function summary({ compact = false } = {}) {
    const loc = getLocale();
    const tz = displayTz();
    const canceled = booking.status === "canceled" || booking.status === "declined";
    const box = h("div", { class: `summary${canceled ? " is-canceled" : ""}` },
      h("div", { class: "summary-title" }, h("span", { class: "et-dot", "aria-hidden": "true" }), h("span", { dir: "auto" }, booking.eventType?.title || "")),
      booking.host?.name ? row("user", booking.host.name) : null,
      row("calendar", whenLine(formatWhen(booking.start, booking.end, tz, hour12, loc))),
      row("globe", zoneName(tz, loc))
    );
    if (compact) return box;

    if (booking.location || booking.place) {
      const kind = booking.location?.kind;
      let where = booking.location?.label || booking.place;
      if (booking.status === "confirmed" && booking.place && isHttpUrl(booking.place)) {
        where = [
          booking.location?.label ? `${booking.location.label} · ` : "",
          h("a", { href: booking.place, target: "_blank", rel: "noopener noreferrer", class: "text-link" }, t("joinMeeting")),
        ];
      } else if (booking.status === "confirmed" && booking.place && booking.place !== booking.location?.label) {
        where = booking.place;
      } else if (booking.status === "pending" && !booking.confirmationNote) {
        where = [booking.location?.label || "", h("span", { class: "place-note" }, t("pendingPlace", { name: hostFirst() }))];
      }
      box.appendChild(row(locationIconName(kind), where));
    }
    if (booking.guests?.length) box.appendChild(row("users", booking.guests.join(", ")));
    if (canceled && booking.cancelReason) {
      const reasonLabel = booking.canceledBy === "host"
        ? t("reasonHost", { name: hostFirst() })
        : booking.canceledBy === "invitee" ? t("reasonYou") : t("reason");
      box.appendChild(h("div", { class: "summary-note", dir: "auto" }, h("span", { class: "summary-label" }, reasonLabel), booking.cancelReason));
    } else if (!canceled && booking.confirmationNote) {
      box.appendChild(h("div", { class: "summary-note", dir: "auto" }, renderRichText(booking.confirmationNote)));
    }
    return box;
  }

  function addToCalendar() {
    const links = booking.calendarLinks || {};
    const ics = links.ics || `/api/public/bookings/${encodeURIComponent(booking.token)}/ics`;
    return h("div", { class: "cal-add" },
      h("p", { class: "cal-add-label" }, t("addToCal")),
      h("div", { class: "cal-add-btns" },
        links.google ? h("a", { href: links.google, target: "_blank", rel: "noopener noreferrer", class: "btn" }, t("googleCal"), icon("ext", 16)) : null,
        links.outlook ? h("a", { href: links.outlook, target: "_blank", rel: "noopener noreferrer", class: "btn" }, t("outlookCal"), icon("ext", 16)) : null,
        h("a", { href: ics, download: `${booking.eventType?.slug || "meeting"}.ics`, class: "btn" }, icon("download", 16), t("icsCal"))
      )
    );
  }

  function footer() {
    if (!isLive()) {
      if (!booking.host?.slug || !booking.eventType?.slug) return null;
      const href = `/${encodeURIComponent(booking.host.slug)}/${encodeURIComponent(booking.eventType.slug)}`;
      return h("div", { class: "done-foot" },
        h("a", {
          href,
          class: "btn btn-outline",
          onclick: (e) => {
            if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
            e.preventDefault();
            navigate(href);
          },
        }, t("bookAgain"))
      );
    }
    const locked = tooLatePolicy || (!booking.canCancel && !booking.canReschedule);
    if (locked) {
      const policy = tooLatePolicy || booking.policy || t("tooLateFallback");
      return h("div", { class: "policy" }, icon("info", 20),
        h("p", null,
          h("span", { class: "policy-text" }, policy), " ",
          booking.host?.email
            ? h("a", { href: `mailto:${booking.host.email}`, class: "text-link" }, t("tooLateEmail", { name: hostFirst() }))
            : null
        )
      );
    }
    const links = [];
    if (booking.canReschedule) links.push(h("button", { type: "button", class: "link-btn", onclick: () => setMode("reschedule") }, t("reschedule")));
    if (booking.canCancel) links.push(h("button", { type: "button", class: "link-btn", onclick: () => setMode("cancel") }, t("cancel")));
    return h("div", { class: "done-foot" },
      `${t("needChange")} `,
      h("span", { class: "done-links" }, links.flatMap((l, i) => (i ? [h("span", { class: "dot-sep", "aria-hidden": "true" }, "·"), l] : [l])))
    );
  }

  function banners() {
    return [
      notice ? h("div", { class: "banner banner-success done-banner", role: "status" }, icon("check", 20), h("span", null, notice)) : null,
      errorMsg ? h("div", { class: "banner banner-error done-banner", role: "alert" }, icon("alert", 20), h("span", null, errorMsg)) : null,
    ];
  }

  function viewCard() {
    const info = STATUS[booking.status] || STATUS.confirmed;
    return card("card-done",
      header(info),
      banners(),
      summary(),
      booking.status === "confirmed" ? addToCalendar() : null,
      footer()
    );
  }

  function cancelCard() {
    const ta = h("textarea", {
      id: "cancel-reason",
      class: "input",
      rows: 3,
      placeholder: t("cancelPlaceholder", { name: hostFirst() }),
      oninput: (e) => { cancelReason = e.target.value; },
    });
    ta.value = cancelReason;
    return card("card-done",
      h("div", { class: "done-avatar" }, avatar(booking.host, 64)),
      h("h1", { class: "done-title" }, t("cancelTitle")),
      h("p", { class: "done-desc" }, t("cancelDesc", { name: hostFirst() })),
      banners(),
      summary({ compact: true }),
      h("div", { class: "cancel-form" },
        h("div", { class: "field" },
          h("label", { class: "field-label", for: "cancel-reason" }, t("cancelReason"), h("span", { class: "opt" }, ` (${t("optional")})`)),
          ta
        ),
        h("div", { class: "cancel-actions" },
          h("button", { type: "button", class: "btn btn-quiet", disabled: busy, onclick: () => setMode("view") }, t("keepMeeting")),
          h("button", { type: "button", class: "btn btn-danger", disabled: busy, "aria-busy": busy ? "true" : null, onclick: doCancel },
            busy ? [spinner(), t("canceling")] : t("confirmCancel"))
        )
      )
    );
  }

  async function doCancel() {
    if (busy) return;
    busy = true;
    errorMsg = null;
    render();
    try {
      const res = await api.cancelBooking(booking.token, cancelReason.trim());
      booking = res.booking;
      busy = false;
      setMode("view");
      announce(t("canceledTitle"));
    } catch (err) {
      busy = false;
      if (err.code === "too_late") {
        tooLatePolicy = err.message || booking.policy || t("tooLateFallback");
        booking = { ...booking, canCancel: false, canReschedule: false };
        setMode("view");
        announce(tooLatePolicy, "assertive");
        return;
      }
      errorMsg = err.message || t("submitErr");
      render();
      announce(errorMsg, "assertive");
    }
  }

  async function rescheduleCard() {
    const { renderEvent } = await import("./event.js");
    const dur = Math.max(5, Math.round((Date.parse(booking.end) - Date.parse(booking.start)) / 60_000));
    const view = renderEvent({
      host: { slug: booking.host.slug, name: booking.host.name, email: booking.host.email, avatarUrl: booking.host.avatarUrl || null },
      eventType: {
        slug: booking.eventType.slug,
        title: booking.eventType.title,
        durations: [dur],
        defaultDuration: dur,
        locations: booking.location ? [booking.location] : [],
        questions: [],
        description: "",
        kind: "standard",
        color: 1,
      },
      query: new URLSearchParams(location.search),
      navigate,
      reschedule: {
        token: booking.token,
        start: booking.start,
        end: booking.end,
        timezone: displayTz(),
        onBack: () => setMode("view"),
        submit: async (start, tz) => {
          try {
            const res = await api.rescheduleBooking(booking.token, { start, timezone: tz });
            booking = res.booking;
            setMode("view", { note: t("rescheduledNote") });
            announce(t("rescheduledNote"));
          } catch (err) {
            if (err.code === "taken") {
              view.setBanner(t("taken"));
              view.refresh({ focus: true });
              announce(t("taken"), "assertive");
            } else if (err.code === "too_late") {
              tooLatePolicy = err.message || booking.policy || t("tooLateFallback");
              booking = { ...booking, canCancel: false, canReschedule: false };
              setMode("view");
              announce(tooLatePolicy, "assertive");
            } else {
              view.setBanner(err.message || t("submitErr"));
            }
          }
        },
      },
    });
    return view;
  }

  async function render() {
    if (rescheduleView) {
      rescheduleView.destroy();
      rescheduleView = null;
    }
    if (mode === "reschedule") {
      const view = await rescheduleCard();
      if (mode !== "reschedule") return view.destroy();
      rescheduleView = view;
      shownMode = mode;
      root.replaceChildren(view.el);
      window.scrollTo(0, 0);
      return;
    }
    const focusId = document.activeElement?.id;
    const el = mode === "cancel" ? cancelCard() : viewCard();
    // Only a new step animates in; a redraw of the same step (busy, errors) stays still.
    if (shownMode === mode) el.classList.add("is-steady");
    shownMode = mode;
    root.replaceChildren(el);
    if (focusId) document.getElementById(focusId)?.focus();
  }

  render();

  return {
    el: root,
    destroy() {
      if (rescheduleView) rescheduleView.destroy();
    },
  };
}
