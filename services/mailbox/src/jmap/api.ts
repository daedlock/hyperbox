// One JMAP request (RFC 8620 §3): its method calls run in order, and a call can use the results of
// the ones before it (`#ids`) and the objects they made (`#m`).

import type { Env } from "../env.ts";
import { json, mediaType, problem, readText } from "../http.ts";
import type { Store } from "../store.ts";
import { emailNum } from "./ids.ts";
import type { Context, Json } from "./method.ts";
import { isObject, MethodError, unescaped } from "./method.ts";
import { METHODS } from "./methods.ts";
import { CAPABILITIES, MAX_CALLS, MAX_REQUEST, SESSION_STATE } from "./session.ts";

type Invocation = [name: string, args: Json, callId: string];

export async function answer(req: Request, store: Store, env: Env, arm: Context["arm"]): Promise<Response> {
  // The type that no form of another site can send (RFC 8620 §3.1).
  if (mediaType(req.headers.get("content-type")) !== "application/json") return problem(400, "notJSON", "The request is not application/json.");
  const text = await readText(req, MAX_REQUEST);
  if (text === null) return problem(400, "limit", "The request is too large.", { limit: "maxSizeRequest" });
  let body: unknown;
  try {
    body = JSON.parse(text);
  } catch {
    return problem(400, "notJSON", "The request is not JSON.");
  }
  if (!isRequest(body)) return problem(400, "notRequest", "The request is not a JMAP request.");
  if (body.using.some((name) => !Object.hasOwn(CAPABILITIES, name))) return problem(400, "unknownCapability", "The request uses a capability that this server does not have.");
  if (body.methodCalls.length > MAX_CALLS) return problem(400, "limit", "The request has too many calls.", { limit: "maxCallsInRequest" });

  const responses: Invocation[] = [];
  const created = new Map(Object.entries(body.createdIds ?? {}));
  for (const [name, args, callId] of body.methodCalls) {
    const more: Invocation[] = [];
    const ctx: Context = { store, env, created, also: (n, a) => more.push([n, a, callId]), changed: (id, now) => correct(id, now, created, responses), arm };
    try {
      const method = METHODS.get(name);
      if (!method || !body.using.includes(method.capability)) throw new MethodError("unknownMethod");
      responses.push([name, await method.run(resolved(args, responses), ctx), callId], ...more);
    } catch (e) {
      responses.push(["error", errorOf(e, name), callId]);
    }
  }
  // The answers name the bytes of the imports, so from here on a client knows them.
  store.told([...created.values()].map(emailNum).filter((n) => n !== null));
  return json(200, {
    methodResponses: responses,
    ...(body.createdIds ? { createdIds: Object.fromEntries(created) } : {}),
    sessionState: SESSION_STATE,
  });
}

/** A send makes its copy anew after the import of the same request was answered. */
function correct(id: string, now: { id: string }, created: Map<string, string>, responses: Invocation[]): void {
  for (const [creationId, old] of created) if (old === id) created.set(creationId, now.id);
  for (const [name, args] of responses) {
    if (name !== "Email/import" || !isObject(args.created)) continue;
    for (const email of Object.values(args.created) as Json[]) if (email.id === id) Object.assign(email, now);
  }
}

interface JmapRequest {
  using: string[];
  methodCalls: Invocation[];
  createdIds?: Record<string, string>;
}

function isRequest(body: unknown): body is JmapRequest {
  const isString = (v: unknown) => typeof v === "string";
  return (
    isObject(body) &&
    Array.isArray(body.using) &&
    body.using.every(isString) &&
    Array.isArray(body.methodCalls) &&
    body.methodCalls.every((c) => Array.isArray(c) && c.length === 3 && isString(c[0]) && isObject(c[1]) && isString(c[2])) &&
    (body.createdIds === undefined || (isObject(body.createdIds) && Object.values(body.createdIds).every(isString)))
  );
}

function errorOf(e: unknown, name: string): Json {
  if (e instanceof MethodError) return e.message ? { type: e.type, description: e.message } : { type: e.type };
  console.error(`mailbox: ${name}:`, e instanceof Error ? e.message : String(e));
  return { type: "serverFail" };
}

/** `args` with each result reference (RFC 8620 §3.7) replaced by the value it points to. */
function resolved(args: Json, responses: Invocation[]): Json {
  const out: [string, unknown][] = [];
  for (const [key, value] of Object.entries(args)) {
    if (!key.startsWith("#")) {
      out.push([key, value]);
      continue;
    }
    const name = key.slice(1);
    if (Object.hasOwn(args, name)) throw new MethodError("invalidArguments", `${name} is there twice.`);
    const from = isObject(value) ? responses.find((r) => r[2] === value.resultOf && r[0] === value.name) : undefined;
    const path = isObject(value) ? value.path : undefined;
    if (!from || typeof path !== "string" || !/^(\/|$)/.test(path)) throw new MethodError("invalidResultReference");
    out.push([name, pointed(from[1], path.split("/").slice(1))]);
  }
  return Object.fromEntries(out);
}

/** The value at a JSON pointer; `*` is every item of a list, and lists in it are made flat. */
function pointed(value: unknown, path: string[]): unknown {
  if (path.length === 0) return value;
  const [token, ...rest] = path;
  if (Array.isArray(value)) {
    if (token === "*") {
      return value.flatMap((item) => pointed(item, rest));
    }
    if (/^(0|[1-9]\d{0,8})$/.test(token) && Number(token) < value.length) return pointed(value[Number(token)], rest);
  } else if (isObject(value)) {
    const key = unescaped(token);
    if (Object.hasOwn(value, key)) return pointed(value[key], rest);
  }
  throw new MethodError("invalidResultReference");
}
