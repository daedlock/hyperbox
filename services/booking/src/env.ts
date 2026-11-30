import type { HostRow } from "./db.ts";
import type { HostLock } from "./lock.ts";

export interface Env {
  DB: D1Database;
  HOST_LOCK: DurableObjectNamespace<HostLock>;
  ASSETS: Fetcher;
  /** Edge rate limit for page reads: 120 a minute for each client. */
  PAGE_LIMIT?: RateLimit;
  /** Absent until the mail domain is onboarded to Email Sending: mail then waits in the outbox table. */
  EMAIL?: SendEmail;
  /** "dev" stores emails in the outbox table and opens /__dev routes. */
  ENV: string;
  PUBLIC_URL: string;
  MAIL_FROM: string;
  /** Where the service reports a host whose mail it stopped (the owner's abuse alias). */
  ABUSE_ADDRESS: string;
  /** Turnstile on the booking form (src/turnstile.ts): the public site key, and its secret. */
  TURNSTILE_SITE_KEY?: string;
  TURNSTILE_SECRET?: string;
  /**
   * The product's site (`https://<domain>`): where "/" goes and what "Powered by Hyperbox" links
   * to. Empty while there is no domain: "/" is the not-found page and the brand is plain text.
   */
  SITE_URL: string;
  GOOGLE_API_BASE: string;
  GOOGLE_TOKEN_URL: string;
  MASTER_KEY: string;
  GOOGLE_CLIENT_ID: string;
  GOOGLE_CLIENT_SECRET: string;
}

export function isDev(env: Env): boolean {
  return env.ENV === "dev";
}

/** What work for one host carries: the bindings, the host, and one clock for the whole request. */
export interface Ctx {
  env: Env;
  host: HostRow;
  now: number;
  /** Work that may finish after the response (ExecutionContext.waitUntil). */
  defer?: (work: Promise<unknown>) => void;
}
