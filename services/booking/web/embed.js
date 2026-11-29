(() => {
  if (window.Hyperbox) return;

  const frames = new Map();
  let seq = 0;
  let dialogEl = null;
  let lastFocus = null;

  function buildUrl(rawUrl, extra = {}) {
    const u = new URL(rawUrl, location.href);
    u.searchParams.set("embed", "1");
    for (const [k, v] of Object.entries(extra)) {
      if (v != null && v !== "") u.searchParams.set(k, String(v));
    }
    return u;
  }

  function ensureStyles() {
    if (document.getElementById("hb-embed-css")) return;
    const style = document.createElement("style");
    style.id = "hb-embed-css";
    style.textContent = `
      .hb-badge{position:fixed;right:20px;bottom:20px;z-index:2147483000;display:inline-flex;align-items:center;gap:8px;height:40px;padding:0 16px;border:1px solid rgba(255,255,255,.12);border-radius:10px;background:#f0f0f2;color:#111114;font:500 14px/1 system-ui,-apple-system,sans-serif;cursor:pointer;box-shadow:0 6px 20px rgba(0,0,0,.22);transition:transform 120ms cubic-bezier(.2,0,0,1),background 120ms}
      .hb-badge:hover{transform:translateY(-1px);background:#fff}
      .hb-badge:focus-visible{outline:2px solid #8a8ff8;outline-offset:2px}
      @media(prefers-color-scheme:light){.hb-badge{background:#18181b;color:#fff;border-color:rgba(0,0,0,.1)}.hb-badge:hover{background:#09090b}}
      .hb-overlay{position:fixed;inset:0;z-index:2147483001;display:flex;align-items:center;justify-content:center;padding:16px;background:rgba(12,12,16,.56)}
      .hb-dialog{position:relative;width:min(1060px,100%);max-height:calc(100vh - 32px);border-radius:14px;overflow:hidden;background:#1a1a1e;border:1px solid rgba(255,255,255,.08);box-shadow:0 20px 50px rgba(0,0,0,.45);display:flex;flex-direction:column}
      @media(prefers-color-scheme:light){.hb-dialog{background:#fff;border-color:rgba(0,0,0,.09)}}
      .hb-close{position:absolute;top:10px;right:10px;z-index:2;width:32px;height:32px;border-radius:8px;border:1px solid rgba(127,127,138,.28);background:rgba(28,28,34,.85);color:#f4f4f6;cursor:pointer;display:grid;place-items:center;font-size:18px;line-height:1}
      @media(prefers-color-scheme:light){.hb-close{background:rgba(255,255,255,.92);color:#18181b}}
      .hb-close:focus-visible{outline:2px solid #8a8ff8;outline-offset:2px}
      .hb-frame{width:100%;border:0;display:block;min-height:480px}
      .hb-dialog .hb-frame{height:min(760px,calc(100vh - 32px));overflow:auto}
    `;
    document.head.appendChild(style);
  }

  window.addEventListener("message", (e) => {
    const d = e.data;
    if (!d || d.type !== "hyperbox:resize" || typeof d.height !== "number") return;
    for (const entry of frames.values()) {
      if (entry.iframe.contentWindow === e.source && e.origin === entry.origin) {
        entry.iframe.style.height = `${Math.max(320, Math.ceil(d.height))}px`;
        break;
      }
    }
  });

  function inline(target, rawUrl, opts = {}) {
    const container = typeof target === "string" ? document.querySelector(target) : target;
    if (!container || !rawUrl) return null;
    ensureStyles();
    const id = `hb_${++seq}`;
    const u = buildUrl(rawUrl, {
      embed_id: id,
      hide_details: opts.hideDetails ? "1" : undefined,
    });
    const iframe = document.createElement("iframe");
    iframe.className = "hb-frame";
    iframe.src = u.href;
    iframe.title = opts.title || "Hyperbox Booking";
    iframe.loading = "lazy";
    iframe.style.height = `${opts.minHeight || 620}px`;
    container.innerHTML = "";
    container.appendChild(iframe);
    frames.set(id, { iframe, origin: u.origin });
    return iframe;
  }

  function close() {
    if (!dialogEl) return;
    dialogEl.remove();
    dialogEl = null;
    document.removeEventListener("keydown", onEsc);
    if (lastFocus && typeof lastFocus.focus === "function") lastFocus.focus();
    lastFocus = null;
  }

  function onEsc(e) {
    if (e.key === "Escape") close();
  }

  function open(rawUrl, opts = {}) {
    if (!rawUrl) return;
    ensureStyles();
    close();
    lastFocus = document.activeElement;

    const u = buildUrl(rawUrl, { hide_details: opts.hideDetails ? "1" : undefined });
    const overlay = document.createElement("div");
    overlay.className = "hb-overlay";
    overlay.setAttribute("role", "dialog");
    overlay.setAttribute("aria-modal", "true");
    overlay.setAttribute("aria-label", opts.title || "Hyperbox Booking");
    overlay.addEventListener("click", (e) => {
      if (e.target === overlay) close();
    });

    const box = document.createElement("div");
    box.className = "hb-dialog";

    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "hb-close";
    closeBtn.setAttribute("aria-label", "Close");
    closeBtn.textContent = "×";
    closeBtn.addEventListener("click", close);

    const iframe = document.createElement("iframe");
    iframe.className = "hb-frame";
    iframe.src = u.href;
    iframe.title = opts.title || "Hyperbox Booking";

    box.append(closeBtn, iframe);
    overlay.appendChild(box);
    document.body.appendChild(overlay);
    dialogEl = overlay;
    closeBtn.focus();
    document.addEventListener("keydown", onEsc);
  }

  function badge({ url, text = "Book a time", hideDetails = false } = {}) {
    if (!url) return null;
    ensureStyles();
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "hb-badge";
    btn.textContent = text;
    btn.addEventListener("click", () => open(url, { hideDetails }));
    document.body.appendChild(btn);
    return btn;
  }

  function init() {
    document.querySelectorAll("[data-hyperbox-inline]").forEach((el) => {
      if (el.dataset.hbInit) return;
      el.dataset.hbInit = "1";
      inline(el, el.getAttribute("data-hyperbox-inline"), {
        hideDetails: el.getAttribute("data-hyperbox-hide-details") === "1",
      });
    });

    document.querySelectorAll("[data-hyperbox-popup]").forEach((el) => {
      if (el.dataset.hbInit) return;
      el.dataset.hbInit = "1";
      el.addEventListener("click", (e) => {
        e.preventDefault();
        open(el.getAttribute("data-hyperbox-popup") || el.getAttribute("href"), {
          hideDetails: el.getAttribute("data-hyperbox-hide-details") === "1",
        });
      });
    });

    const script = document.currentScript || document.querySelector("script[data-hyperbox-badge]");
    if (script && script.getAttribute("data-hyperbox-badge") && !script.dataset.hbInit) {
      script.dataset.hbInit = "1";
      badge({
        url: script.getAttribute("data-hyperbox-badge"),
        text: script.getAttribute("data-hyperbox-text") || "Book a time",
        hideDetails: script.getAttribute("data-hyperbox-hide-details") === "1",
      });
    }
  }

  window.Hyperbox = { inline, badge, open, close, init };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
