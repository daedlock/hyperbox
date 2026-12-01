// Cloudflare Turnstile for "Book". The Worker gives the site key in window.__TURNSTILE__ (null in
// dev: no check). The widget runs while the invitee fills the form and shows itself only when
// Cloudflare needs a click; the booking request carries its one-time token.

const SRC = "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit";
let script = null;

function load() {
  script ??= new Promise((resolve, reject) => {
    const s = document.createElement("script");
    s.src = SRC;
    s.async = true;
    s.onload = resolve;
    // A failed load is not kept: the next try loads the script again.
    s.onerror = () => {
      s.remove();
      script = null;
      reject(new Error("Turnstile did not load"));
    };
    document.head.append(s);
  });
  return script;
}

/** Renders the check into `box`. token() waits for a token ("" if the check cannot run). */
export function botCheck(box) {
  const siteKey = window.__TURNSTILE__;
  if (!siteKey) return { token: async () => undefined, reset() {} };
  let id = null;
  let current = null;
  const waiting = [];
  const settle = (value) => {
    current = value;
    for (const resolve of waiting.splice(0)) resolve(value);
  };
  const start = () =>
    load()
      .then(() => {
        id = window.turnstile.render(box, {
          sitekey: siteKey,
          action: "book",
          appearance: "interaction-only",
          callback: settle,
          "expired-callback": () => { current = null; },
          "error-callback": () => settle(""),
        });
      })
      .catch(() => settle(""));
  start();
  return {
    token: () => (current !== null ? Promise.resolve(current) : new Promise((resolve) => waiting.push(resolve))),
    /** A token works once: after each try, the widget makes a new one, or starts again if it never came up. */
    reset() {
      current = null;
      if (id !== null) window.turnstile.reset(id);
      else start();
    },
  };
}
