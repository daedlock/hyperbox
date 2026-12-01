import { h, icon, spinner, locationIconName, isValidEmail, announce, isStacked } from "../lib/dom.js";
import { t, getLocale } from "../lib/i18n.js";
import { api } from "../lib/api.js";
import { formatShortDate, formatTimeRange, addMinutesIso, zoneName } from "../lib/tz.js";
import { botCheck } from "../lib/turnstile.js";

/** A group carries aria-invalid too; focus goes to its first control. */
const FIRST_INVALID = ":not(fieldset)[aria-invalid='true']";
const needsValue = (loc) => loc && (loc.kind === "phone_invitee" || loc.kind === "ask");
/** An empty required question says what to do: choose for a list of options, answer for a text. */
const emptyAnswerMsg = (q) => (["choice", "choices", "select"].includes(q.kind) ? t("errChoose") : t("errAnswer"));

/** Step 2: name, email, guests, place and the host's questions, then "Book meeting". */
export function mountBookingForm({
  container,
  host,
  eventType,
  single,
  chosenStart,
  duration,
  tz,
  hour12,
  formState,
  onLocationChange,
  onBack,
  onTaken,
  onGone,
  onBooked,
}) {
  let submitting = false;
  // The Turnstile widget lives in one box that render() keeps: a moved or new frame starts the check again.
  const botBox = h("div", { class: "bot-check" });
  const bot = botCheck(botBox);
  const locs = eventType.locations || [];
  const maxGuests = eventType.allowGuests ? eventType.maxGuests || 0 : 0;
  const chosenLoc = () => (formState.locIndex == null ? null : locs[formState.locIndex]);

  function validate() {
    const errs = {};
    if (!formState.name.trim()) errs.name = t("errName");
    if (!isValidEmail(formState.email)) errs.email = t("errEmail");
    if (locs.length > 1 && formState.locIndex == null) errs.locChoice = t("errLocation");
    if (needsValue(chosenLoc()) && !formState.locValue.trim()) {
      errs.location = chosenLoc().kind === "phone_invitee" ? t("errPhone") : t("errAnswer");
    }
    for (const q of eventType.questions || []) {
      if (!q.required) continue;
      const val = formState.answers[q.id];
      const empty = q.kind === "choices" ? !Array.isArray(val) || !val.length : !String(val || "").trim();
      if (empty) errs[`q_${q.id}`] = emptyAnswerMsg(q);
    }
    formState.errors = errs;
    return Object.keys(errs).length === 0;
  }

  function addGuestsFromDraft({ rerender = true } = {}) {
    const raw = formState.guestDraft.trim();
    if (!raw) return true;
    for (const part of raw.split(/[\s,;]+/).filter(Boolean)) {
      if (!isValidEmail(part)) {
        formState.errors.guests = t("errEmail");
        if (rerender) render({ focus: "#f-guest" });
        return false;
      }
      if (formState.guests.length >= maxGuests) {
        formState.errors.guests = t("errGuestMax", { max: maxGuests });
        if (rerender) render({ focus: "#f-guest" });
        return false;
      }
      const low = part.toLowerCase();
      if (!formState.guests.includes(low)) formState.guests.push(low);
    }
    formState.guestDraft = "";
    delete formState.errors.guests;
    if (rerender) render({ focus: "#f-guest" });
    return true;
  }

  async function onSubmit(e) {
    e.preventDefault();
    if (submitting) return;
    formState.formError = null;
    const guestsOk = addGuestsFromDraft({ rerender: false });
    const ok = validate() && guestsOk;
    if (!guestsOk) formState.errors.guests = formState.errors.guests || t("errEmail");
    if (!ok) {
      render({ focus: FIRST_INVALID });
      announce(Object.values(formState.errors)[0], "assertive");
      return;
    }

    submitting = true;
    render();

    const place = chosenLoc();
    const location = place
      ? (needsValue(place) ? { kind: place.kind, value: formState.locValue.trim() } : { kind: place.kind })
      : undefined;

    const answers = {};
    for (const q of eventType.questions || []) {
      const val = formState.answers[q.id];
      if (q.kind === "choices") {
        if (val?.length) answers[q.id] = val;
      } else if (String(val || "").trim()) {
        answers[q.id] = String(val).trim();
      }
    }

    try {
      const book = (turnstileToken) => api.createBooking({
        host: host.slug,
        eventType: eventType.slug,
        start: chosenStart,
        duration,
        timezone: tz,
        name: formState.name.trim(),
        email: formState.email.trim(),
        ...(formState.guests.length ? { guests: formState.guests } : {}),
        ...(Object.keys(answers).length ? { answers } : {}),
        ...(location ? { location } : {}),
        ...(single ? { single } : {}),
        website: formState.website,
        ...(turnstileToken !== undefined ? { turnstileToken } : {}),
      });
      // A refused check (no token: the script did not load or the widget failed) gets one more try
      // with a new widget before the person sees an error.
      let booking;
      try {
        ({ booking } = await book(await bot.token()));
      } catch (err) {
        if (err.code !== "bot_check") throw err;
        bot.reset();
        ({ booking } = await book(await bot.token()));
      }
      try {
        if (window.parent && window.parent !== window) {
          window.parent.postMessage({ type: "hyperbox:booked", token: booking.token }, "*");
        }
      } catch {}
      if (booking.redirect) {
        try { window.top.location.assign(booking.redirect); } catch { window.location.assign(booking.redirect); }
        return;
      }
      onBooked(booking);
    } catch (err) {
      submitting = false;
      bot.reset();
      if (err.status === 409 || err.code === "taken") return onTaken();
      if (err.status === 410 || err.code === "gone") return onGone(err, Boolean(single), host);
      if (err.status === 422 && err.field) {
        const key = err.field.startsWith("answers.")
          ? `q_${err.field.slice(8)}`
          : (eventType.questions?.some((q) => q.id === err.field) ? `q_${err.field}` : err.field);
        formState.errors[key] = err.message || t("submitErr");
        render({ focus: FIRST_INVALID });
        announce(formState.errors[key], "assertive");
        return;
      }
      formState.formError = err.status === 429 ? t("rateLimited") : err.code === "bot_check" ? t("botCheck") : (err.message || t("submitErr"));
      render({ focus: ".form-error" });
    }
  }

  function errorLine(id, msg) {
    return msg ? h("p", { id, class: "field-err" }, icon("alert", 16), h("span", null, msg)) : null;
  }

  /** The label in its own direction, with the asterisk after its last word (an English label on an Arabic page too). */
  function labelText(text, required) {
    return h("span", { dir: "auto" }, text, required ? h("span", { class: "req", "aria-hidden": "true" }, "*") : null);
  }

  function label(forId, text, required) {
    return h("label", { class: "field-label", for: forId }, labelText(text, required));
  }

  function field({ id, text, required, error, control, shell = control, hint = null }) {
    const errId = `${id}-err`;
    const hintId = hint ? `${id}-hint` : null;
    control.setAttribute("aria-required", required ? "true" : "false");
    if (error) control.setAttribute("aria-invalid", "true");
    const described = [error ? errId : null, hintId].filter(Boolean).join(" ");
    if (described) control.setAttribute("aria-describedby", described);
    return h("div", { class: "field" },
      label(id, text, required),
      shell,
      hint ? h("p", { id: hintId, class: "field-hint" }, hint) : null,
      errorLine(errId, error)
    );
  }

  function textInput({ id, type = "text", autocomplete = "off", value, onInput }) {
    return h("input", {
      id, type, class: "input", autocomplete, value,
      oninput: (e) => onInput(e.target.value),
    });
  }

  /** The places are cards with an icon each; a host's own questions are plain rows. */
  function choiceGroup({ id, legend, required, error, options, multi, isChecked, onToggle, iconFor = null }) {
    const errId = `${id}-err`;
    const kind = iconFor ? "choice-card" : "choice-row";
    return h("fieldset", {
      class: "field",
      "aria-describedby": error ? errId : null,
      "aria-invalid": error ? "true" : null,
      "data-required": required ? "true" : null,
    },
      h("legend", { class: "field-label" }, labelText(legend, required)),
      h("div", { class: `choice-list${iconFor ? "" : " is-plain"}` }, options.map((opt, idx) => {
        const checked = isChecked(opt, idx);
        return h("label", { class: `choice ${kind}${checked ? " is-checked" : ""}` },
          h("input", {
            type: multi ? "checkbox" : "radio",
            name: id,
            checked,
            "aria-invalid": error ? "true" : null,
            onchange: (e) => onToggle(opt, idx, e.target.checked),
          }),
          iconFor ? icon(iconFor(opt), 20) : null,
          h("span", { dir: "auto" }, typeof opt === "string" ? opt : opt.label)
        );
      })),
      errorLine(errId, error)
    );
  }

  function render({ focus = null } = {}) {
    for (const node of [...container.childNodes]) if (node !== botBox) node.remove();
    const loc = getLocale();

    const head = h("div", { class: "form-head" },
      h("button", { type: "button", class: "round-btn is-outline", "aria-label": t("back"), onclick: onBack, disabled: submitting },
        icon("arrowLeft", 20, "ic flip-rtl")),
      h("h2", null, t("enterDetails"))
    );

    // Where the info panel is not beside the form (phones, hidden details), the chosen time sits under
    // the heading; a tap goes back to the times.
    const day = formatShortDate(chosenStart, tz, loc);
    const range = formatTimeRange(chosenStart, addMinutesIso(chosenStart, duration), tz, hour12, loc);
    const zone = zoneName(tz, loc);
    const when = h("button", {
      type: "button",
      class: "form-when",
      onclick: onBack,
      disabled: submitting,
      "aria-label": `${t("changeTime")}: ${day} · ${range}, ${zone}`,
    },
      icon("calendar", 20),
      h("span", { class: "form-when-text" },
        h("span", { class: "form-when-line" }, h("span", null, day), h("span", null, range)),
        h("span", { class: "form-when-zone" }, zone)
      )
    );

    const form = h("form", { class: "book-form", novalidate: true, onsubmit: onSubmit });

    if (formState.formError) {
      form.appendChild(h("div", { class: "banner banner-error form-error", role: "alert", tabindex: "-1" }, icon("alert", 20), h("span", null, formState.formError)));
    }

    form.appendChild(field({
      id: "f-name", text: t("name"), required: true, error: formState.errors.name,
      control: textInput({
        id: "f-name", autocomplete: "name", value: formState.name,
        onInput: (v) => { formState.name = v; },
      }),
    }));

    form.appendChild(field({
      id: "f-email", text: t("email"), required: true, error: formState.errors.email,
      control: textInput({
        id: "f-email", type: "email", autocomplete: "email", value: formState.email,
        onInput: (v) => { formState.email = v; },
      }),
    }));

    if (maxGuests > 0) {
      if (!formState.guestsOpen && !formState.guests.length) {
        form.appendChild(h("button", {
          type: "button",
          class: "btn btn-outline btn-sm guests-btn",
          onclick: () => {
            formState.guestsOpen = true;
            render({ focus: "#f-guest" });
          },
        }, t("addGuests")));
      } else {
        const err = formState.errors.guests;
        const full = formState.guests.length >= maxGuests;
        const input = h("input", {
          id: "f-guest",
          type: "email",
          autocomplete: "off",
          placeholder: formState.guests.length ? "" : t("guestPlaceholder"),
          disabled: full,
          value: formState.guestDraft,
          "aria-invalid": err ? "true" : null,
          "aria-describedby": `f-guest-hint${err ? " f-guest-err" : ""}`,
          oninput: (e) => { formState.guestDraft = e.target.value; },
          onkeydown: (e) => {
            if (e.key === "Enter" || e.key === "," || e.key === ";") {
              e.preventDefault();
              addGuestsFromDraft();
            } else if (e.key === "Backspace" && !e.target.value && formState.guests.length) {
              formState.guests.pop();
              render({ focus: "#f-guest" });
            }
          },
          onblur: () => { if (formState.guestDraft.trim()) addGuestsFromDraft({ rerender: true }); },
        });
        form.appendChild(h("div", { class: "field" },
          h("label", { class: "field-label", for: "f-guest" }, t("guests")),
          h("div", {
            class: `input chip-input${err ? " is-invalid" : ""}`,
            onclick: (e) => { if (e.target === e.currentTarget) input.focus(); },
          },
            formState.guests.map((g) => h("span", { class: "guest-chip" },
              h("span", null, g),
              h("button", {
                type: "button",
                "aria-label": t("removeGuest", { email: g }),
                onclick: () => {
                  formState.guests = formState.guests.filter((x) => x !== g);
                  delete formState.errors.guests;
                  render({ focus: "#f-guest" });
                },
              }, icon("x", 16))
            )),
            input
          ),
          h("p", { id: "f-guest-hint", class: "field-hint" }, t("guestHint", { max: maxGuests })),
          errorLine("f-guest-err", err)
        ));
      }
    }

    const activeLoc = chosenLoc();
    if (locs.length > 1) {
      form.appendChild(choiceGroup({
        id: "f-location",
        legend: t("location"),
        required: true,
        error: formState.errors.locChoice,
        options: locs,
        multi: false,
        isChecked: (_, idx) => idx === formState.locIndex,
        iconFor: (l) => locationIconName(l.kind),
        onToggle: (_, idx) => {
          formState.locIndex = idx;
          formState.locValue = "";
          delete formState.errors.locChoice;
          delete formState.errors.location;
          onLocationChange();
          render({ focus: `input[name="f-location"]:checked` });
        },
      }));
    }

    if (needsValue(activeLoc)) {
      const isPhone = activeLoc.kind === "phone_invitee";
      form.appendChild(field({
        id: "f-loc", text: isPhone ? t("yourPhone") : t("whereMeet"), required: true, error: formState.errors.location,
        control: textInput({
          id: "f-loc", type: isPhone ? "tel" : "text", autocomplete: isPhone ? "tel" : "off", value: formState.locValue,
          onInput: (v) => { formState.locValue = v; },
        }),
      }));
    }

    for (const q of eventType.questions || []) {
      const id = `f-q-${q.id}`;
      const errKey = `q_${q.id}`;
      const err = formState.errors[errKey];
      const setAnswer = (v) => { formState.answers[q.id] = v; };

      if (q.kind === "line" || q.kind === "phone") {
        form.appendChild(field({
          id, text: q.label, required: q.required, error: err,
          control: textInput({
            id, type: q.kind === "phone" ? "tel" : "text", autocomplete: q.kind === "phone" ? "tel" : "off",
            value: formState.answers[q.id] || "", onInput: setAnswer,
          }),
        }));
      } else if (q.kind === "text") {
        const ta = h("textarea", { id, class: "input", rows: 3, oninput: (e) => setAnswer(e.target.value) });
        ta.value = formState.answers[q.id] || "";
        form.appendChild(field({ id, text: q.label, required: q.required, error: err, control: ta }));
      } else if (q.kind === "select") {
        const sel = h("select", { id, class: "input", onchange: (e) => setAnswer(e.target.value) },
          h("option", { value: "" }, t("selectOption")),
          (q.options || []).map((o) => h("option", { value: o, selected: formState.answers[q.id] === o }, o))
        );
        form.appendChild(field({
          id, text: q.label, required: q.required, error: err, control: sel,
          shell: h("div", { class: "select-wrap" }, sel, icon("chevDown", 20)),
        }));
      } else if (q.kind === "choice" || q.kind === "choices") {
        const multi = q.kind === "choices";
        form.appendChild(choiceGroup({
          id,
          legend: q.label,
          required: q.required,
          error: err,
          options: q.options || [],
          multi,
          isChecked: (o) => (multi ? (formState.answers[q.id] || []).includes(o) : formState.answers[q.id] === o),
          onToggle: (o, _, checked) => {
            if (multi) {
              const next = new Set(formState.answers[q.id] || []);
              if (checked) next.add(o);
              else next.delete(o);
              formState.answers[q.id] = [...next];
            } else {
              formState.answers[q.id] = o;
            }
            delete formState.errors[errKey];
            render({ focus: `input[name="${id}"]:${multi ? "focus" : "checked"}` });
          },
        }));
      }
    }

    form.appendChild(h("div", { class: "hp-field", "aria-hidden": "true" },
      h("label", null, "Website",
        h("input", {
          type: "text", name: "website", tabindex: "-1", autocomplete: "off", value: formState.website,
          oninput: (e) => { formState.website = e.target.value; },
        })
      )
    ));

    form.appendChild(h("div", { class: "form-actions" },
      h("button", { type: "submit", class: "btn btn-action", disabled: submitting, "aria-busy": submitting ? "true" : null },
        submitting ? [spinner(), t("scheduling")] : (eventType.requiresApproval ? t("requestSchedule") : t("schedule"))
      )
    ));

    if (botBox.parentNode === container) botBox.before(head, when, form);
    else container.append(head, when, form, botBox);
    if (focus) container.querySelector(focus)?.focus();
  }

  /** The first required control left empty (a prefill can fill some), else the submit button. */
  function firstToFill() {
    for (const el of container.querySelectorAll("[aria-required='true'], fieldset[data-required]")) {
      if (el.tagName === "FIELDSET") {
        if (!el.querySelector("input:checked")) return el.querySelector("input");
      } else if (!el.value.trim()) {
        return el;
      }
    }
    return container.querySelector("button[type='submit']");
  }

  render();
  if (!isStacked()) {
    // Focus waits for the form's step-in, so the focus edge does not fade in while the form slides.
    // A control the invitee already chose in the meantime keeps the focus.
    const focusFirst = () => {
      if (!container.contains(document.activeElement)) firstToFill()?.focus({ preventScroll: true });
    };
    if (container.getAnimations().length) {
      container.addEventListener("animationend", function onEnd(e) {
        if (e.target !== container) return;
        container.removeEventListener("animationend", onEnd);
        focusFirst();
      });
    } else {
      focusFirst();
    }
  }
}
