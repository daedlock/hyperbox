export class ApiError extends Error {
  constructor(status, code, message, field = null, extra = null) {
    super(message || code || `HTTP ${status}`);
    this.status = status;
    this.code = code || "unknown";
    this.field = field;
    this.extra = extra;
  }
}

/** The first slots answer, which the page started before the app loaded (see the Worker's web.ts). */
function takePrefetch(url) {
  const p = window.__PREFETCH__;
  if (!p || p.url !== url) return null;
  window.__PREFETCH__ = null;
  return p.res;
}

async function req(url, opts = {}) {
  let res;
  try {
    res = await (takePrefetch(url) || fetch(url, {
      ...opts,
      headers: {
        accept: "application/json",
        ...(opts.body ? { "content-type": "application/json" } : {}),
        ...(opts.headers || {}),
      },
    }));
  } catch {
    throw new ApiError(0, "network", "");
  }
  const text = await res.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {}
  if (!res.ok) {
    throw new ApiError(
      res.status,
      json?.error || (res.status === 410 ? "gone" : res.status === 404 ? "not_found" : "error"),
      json?.message || "",
      json?.field || null,
      json
    );
  }
  return json;
}

const enc = encodeURIComponent;

export const api = {
  getHost(slug) {
    return req(`/api/public/hosts/${enc(slug)}`);
  },
  getEvent(slug, eventSlug) {
    return req(`/api/public/hosts/${enc(slug)}/${enc(eventSlug)}`);
  },
  getSingle(token) {
    return req(`/api/public/single/${enc(token)}`);
  },
  getSlots(slug, eventSlug, params, signal) {
    const q = new URLSearchParams();
    for (const [k, v] of Object.entries(params)) {
      if (v != null && v !== "") q.set(k, String(v));
    }
    return req(`/api/public/hosts/${enc(slug)}/${enc(eventSlug)}/slots?${q}`, { signal });
  },
  createBooking(body) {
    return req("/api/public/bookings", { method: "POST", body: JSON.stringify(body) });
  },
  getBooking(token) {
    return req(`/api/public/bookings/${enc(token)}`);
  },
  cancelBooking(token, reason) {
    return req(`/api/public/bookings/${enc(token)}/cancel`, {
      method: "POST",
      body: JSON.stringify(reason ? { reason } : {}),
    });
  },
  rescheduleBooking(token, { start, timezone }) {
    return req(`/api/public/bookings/${enc(token)}/reschedule`, {
      method: "POST",
      body: JSON.stringify({ start, timezone }),
    });
  },
};
