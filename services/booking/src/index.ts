// The Worker: the booking pages, the public and desktop APIs, the cron, and mail events.

import { cron } from "./cron.ts";
import type { MailEvent } from "./email/events.ts";
import { mailEvents } from "./email/events.ts";
import type { Env } from "./env.ts";
import { errorResponse, HttpError, json, notFound } from "./http.ts";
import { Router } from "./router.ts";
import { desktopRoutes } from "./routes/desktop.ts";
import { devRoutes } from "./routes/dev.ts";
import { publicRoutes } from "./routes/public.ts";
import { missingPage, webRoutes } from "./routes/web.ts";

export { HostLock } from "./lock.ts";

const apiRouter = new Router();
publicRoutes(apiRouter);
desktopRoutes(apiRouter);
devRoutes(apiRouter);
// Page paths are free-form (/:slug), so they are matched only outside /api and /__dev.
const pageRouter = new Router();
webRoutes(pageRouter);

const CORS = {
  "access-control-allow-origin": "*",
  "access-control-allow-methods": "GET, POST, OPTIONS",
  "access-control-allow-headers": "content-type",
  "access-control-max-age": "86400",
};

async function handle(req: Request, env: Env, exec: ExecutionContext): Promise<Response> {
  const url = new URL(req.url);
  const api = url.pathname.startsWith("/api/") || url.pathname.startsWith("/__dev/");
  const open = url.pathname.startsWith("/api/public/");
  if (req.method === "OPTIONS" && open) return new Response(null, { status: 204, headers: CORS });
  const method = req.method === "HEAD" ? "GET" : req.method;
  let res: Response;
  try {
    const m = (api ? apiRouter : pageRouter).match(method, url.pathname);
    const r = { req, env, exec, url, params: m?.params ?? {}, now: Date.now() };
    if (m) res = await m.handler(r);
    else if (api) throw notFound("There is nothing here.");
    else if (method === "GET" && !url.pathname.includes(".")) res = await missingPage(r);
    else res = new Response("Not found", { status: 404 });
  } catch (e) {
    if (e instanceof HttpError) res = errorResponse(e);
    else {
      console.error("unhandled", e instanceof Error ? (e.stack ?? e.message) : e);
      res = json({ error: "server_error", message: "Something went wrong. Try again." }, 500);
    }
  }
  if (api) {
    res = new Response(res.body, res);
    res.headers.set("x-content-type-options", "nosniff");
    res.headers.set("referrer-policy", "no-referrer");
    if (open) for (const [k, v] of Object.entries(CORS)) res.headers.set(k, v);
  }
  return req.method === "HEAD" ? new Response(null, res) : res;
}

export default {
  fetch: handle,
  async scheduled(controller, env, exec) {
    exec.waitUntil(cron(env, controller.scheduledTime));
  },
  queue: (batch, env) => mailEvents(env, batch),
} satisfies ExportedHandler<Env, MailEvent>;
