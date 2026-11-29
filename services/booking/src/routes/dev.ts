// Local development only (ENV=dev): the emails the service would have sent.

import { isDev } from "../env.ts";
import { json, notFound } from "../http.ts";
import type { Router } from "../router.ts";

export function devRoutes(router: Router): void {
  router.on("GET", "/__dev/outbox", async (r) => {
    if (!isDev(r.env)) throw notFound();
    const to = r.url.searchParams.get("to");
    const { results } = await r.env.DB.prepare(`SELECT * FROM outbox ${to ? "WHERE to_addr = ?" : ""} ORDER BY id DESC LIMIT 500`)
      .bind(...(to ? [to] : []))
      .all<{ id: number; at: number; to_addr: string; from_name: string; reply_to: string | null; subject: string; text: string; html: string; attachments: string }>();
    return json({
      emails: results.map((m) => ({
        id: m.id,
        at: new Date(m.at).toISOString(),
        to: m.to_addr,
        fromName: m.from_name,
        replyTo: m.reply_to,
        subject: m.subject,
        text: m.text,
        html: m.html,
        attachments: JSON.parse(m.attachments),
      })),
    });
  });
}
