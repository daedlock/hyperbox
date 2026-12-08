// The analytics gate behind t.hyperbox.email (docs/adr/0026). The app sends a gzipped batch of
// events; this Worker keeps only what schema.json allows, adds the country that Cloudflare read
// from the request, and passes the batch to PostHog (EU). The IP address goes nowhere. Once a day
// it also sends the download count of each release file on GitHub. README.md has the API.

import { check, MAX_EVENTS } from "./schema.ts";

export interface Env {
  POSTHOG_KEY: string;
  POSTHOG_HOST: string;
  /** Batches for each client address: 30 a minute. */
  IP_LIMIT?: RateLimit;
}

/** The largest batch, gzipped and unpacked: 100 small events are far smaller. */
export const MAX_GZIP = 64 * 1024;
export const MAX_JSON = 512 * 1024;
const RELEASES = "https://api.github.com/repos/daedlock/hyperbox/releases?per_page=10";

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    try {
      if (url.pathname === "/batch" && req.method === "POST") return await batch(req, env);
      return status(404);
    } catch (e) {
      console.error("telemetry:", e instanceof Error ? e.message : String(e));
      return status(500);
    }
  },

  async scheduled(_: ScheduledController, env: Env, ctx: ExecutionContext): Promise<void> {
    ctx.waitUntil(releaseDownloads(env));
  },
};

async function batch(req: Request, env: Env): Promise<Response> {
  const ip = req.headers.get("cf-connecting-ip") ?? "unknown";
  if (env.IP_LIMIT && !(await env.IP_LIMIT.limit({ key: ip })).success) return status(429);
  const body = await read(req);
  if (body === undefined) return status(413);
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    return status(400);
  }
  const checked = check(parsed, Date.now());
  if (!checked) return status(400);
  if (checked.events.length === 0) return status(204);
  const country = (req as Request & { cf?: { country?: string } }).cf?.country;
  const events = checked.events.flatMap((e) => {
    const event = {
      event: e.event,
      distinct_id: checked.id,
      timestamp: new Date(e.at).toISOString(),
      properties: {
        ...checked.common,
        ...e.props,
        source: "app",
        ...(country && /^[A-Z]{2}$/.test(country) ? { $geoip_country_code: country } : {}),
        $geoip_disable: true,
        $process_person_profile: false,
      },
    };
    const issue = exception(e.event, e.props);
    return issue ? [event, { ...event, event: "$exception", properties: { ...event.properties, ...issue } }] : [event];
  });
  const sent = await posthog(env, events);
  // The app sends the batch again later only when PostHog could not take it now.
  return status(sent ? 204 : 503);
}

/** The body, unpacked when gzipped, or undefined when it is too large. */
async function read(req: Request): Promise<string | undefined> {
  if (Number(req.headers.get("content-length") ?? "0") > MAX_GZIP) return undefined;
  const packed = new Uint8Array(await req.arrayBuffer());
  if (packed.length > MAX_GZIP) return undefined;
  if (req.headers.get("content-encoding") !== "gzip") return packed.length > MAX_JSON ? undefined : new TextDecoder().decode(packed);
  const stream = new Blob([packed]).stream().pipeThrough(new DecompressionStream("gzip"));
  const reader = stream.getReader();
  const parts: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > MAX_JSON) {
      await reader.cancel();
      return undefined;
    }
    parts.push(value);
  }
  return new TextDecoder().decode(concat(parts, size));
}

function concat(parts: Uint8Array[], size: number): Uint8Array {
  const out = new Uint8Array(size);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

async function posthog(env: Env, batch: unknown[]): Promise<boolean> {
  const answer = await fetch(`https://${env.POSTHOG_HOST}/batch/`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ api_key: env.POSTHOG_KEY, batch }),
  });
  if (!answer.ok) console.error("telemetry: PostHog answered", answer.status);
  return answer.ok;
}

type Release = { tag_name?: string; draft?: boolean; assets?: { name?: string; download_count?: number }[] };

/** One `release_downloads` event per release file: its count so far. */
export async function releaseDownloads(env: Env): Promise<void> {
  const answer = await fetch(RELEASES, {
    headers: { accept: "application/vnd.github+json", "user-agent": "hyperbox-telemetry" },
  });
  if (!answer.ok) {
    console.error("telemetry: GitHub answered", answer.status);
    return;
  }
  const releases = (await answer.json()) as Release[];
  const now = new Date().toISOString();
  const events = releases
    .filter((r) => !r.draft && r.tag_name)
    .flatMap((r) =>
      (r.assets ?? [])
        .filter((a) => a.name && typeof a.download_count === "number")
        .map((a) => ({
          event: "release_downloads",
          distinct_id: "github-releases",
          timestamp: now,
          properties: { release: r.tag_name, file: a.name, count: a.download_count, source: "github", $process_person_profile: false },
        })),
    );
  for (let i = 0; i < events.length; i += MAX_EVENTS) await posthog(env, events.slice(i, i + MAX_EVENTS));
}

function status(code: number): Response {
  return new Response(null, { status: code, headers: { "cache-control": "no-store" } });
}

/**
 * A crash, a hang or a QML error as PostHog Error Tracking takes it (`$exception`), beside the
 * app's own event: its kind, where in Hyperbox's source it happened (a file and line, never a
 * message or a path on the person's computer), and a fingerprint that groups the same place.
 */
export function exception(event: string, props: Record<string, unknown>): Record<string, unknown> | undefined {
  const frame = (filename: string, lineno: number | undefined, lang: string) => ({
    platform: "custom", lang, filename, ...(lineno ? { lineno } : {}), function: "", in_app: true, resolved: true,
  });
  let type: string, value: string, frames: object[] = [], fingerprint: string;
  if (event === "app.crashed") {
    const place = typeof props.panic_at === "string" ? props.panic_at : undefined;
    const [file, line] = place ? place.split(":") : [];
    type = place ? "Panic" : "Crash";
    value = place ? `Hyperbox panicked at ${place}` : `Hyperbox ended without a clean quit (screen: ${props.screen ?? "unknown"})`;
    if (file) frames = [frame(file, Number(line), "rust")];
    fingerprint = `crash:${place ?? props.screen ?? "unknown"}`;
  } else if (event === "app.hung") {
    type = "Hang";
    value = `The GUI thread did not answer for ${props.seconds ?? "?"} s (screen: ${props.screen ?? "unknown"})`;
    fingerprint = `hang:${props.screen ?? "unknown"}`;
  } else if (event === "app.ui.qml.failed" && typeof props.file === "string") {
    type = "QmlError";
    value = `QML error at ${props.file}:${props.line ?? "?"}`;
    frames = [frame(props.file, Number(props.line), "javascript")];
    fingerprint = `qml:${props.file}:${props.line ?? ""}`;
  } else {
    return undefined;
  }
  return {
    $exception_list: [{
      type,
      value,
      mechanism: { handled: event !== "app.crashed", synthetic: false },
      ...(frames.length ? { stacktrace: { type: "resolved", frames } } : {}),
    }],
    $exception_fingerprint: fingerprint,
    $exception_level: event === "app.ui.qml.failed" ? "error" : "fatal",
  };
}

