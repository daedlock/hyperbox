// Method and path matching with ":name" segments.

import type { Env } from "./env.ts";

export interface Route {
  req: Request;
  env: Env;
  exec: ExecutionContext;
  url: URL;
  params: Record<string, string>;
  now: number;
}

export type Handler = (r: Route) => Promise<Response>;

interface Entry {
  method: string;
  parts: string[];
  handler: Handler;
}

export class Router {
  #entries: Entry[] = [];

  on(method: string, pattern: string, handler: Handler): this {
    this.#entries.push({ method, parts: pattern.split("/").filter(Boolean), handler });
    return this;
  }

  match(method: string, path: string): { handler: Handler; params: Record<string, string> } | null {
    const segments = path.split("/").filter(Boolean);
    for (const e of this.#entries) {
      if (e.method !== method || e.parts.length !== segments.length) continue;
      const params: Record<string, string> = {};
      let ok = true;
      for (let i = 0; ok && i < segments.length; i++) {
        const want = e.parts[i];
        if (want.startsWith(":")) {
          try {
            params[want.slice(1)] = decodeURIComponent(segments[i]);
          } catch {
            ok = false;
          }
        } else ok = want === segments[i];
      }
      if (ok) return { handler: e.handler, params };
    }
    return null;
  }
}
