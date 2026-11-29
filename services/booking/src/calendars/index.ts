import type { Env } from "../env.ts";
import type { ConnectionSecret } from "../validate.ts";
import { caldavClient } from "./caldav.ts";
import { googleClient } from "./google.ts";
import type { CalendarClient } from "./types.ts";

/** The client for one connection. `zone` places all-day and floating events (the host's zone). */
export function calendarClient(env: Env, secret: ConnectionSecret, account: string, zone: string): CalendarClient {
  if (secret.kind === "google") {
    return googleClient(
      { apiBase: env.GOOGLE_API_BASE, tokenUrl: env.GOOGLE_TOKEN_URL, clientId: env.GOOGLE_CLIENT_ID, clientSecret: env.GOOGLE_CLIENT_SECRET },
      secret,
      zone,
    );
  }
  return caldavClient(secret, { zone, self: account.includes("@") ? account : null });
}
