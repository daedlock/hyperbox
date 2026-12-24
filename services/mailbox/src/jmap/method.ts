// What a method is, and how it reads its arguments. Arguments are the client's JSON: a wrong type
// and an argument that this server does not know are `invalidArguments`, never a guess.

import type { Env } from "../env.ts";
import type { Store } from "../store.ts";
import { ACCOUNT, MAX_OBJECTS_IN_GET, MAX_OBJECTS_IN_SET } from "./session.ts";

export type Json = Record<string, unknown>;

export interface Context {
  store: Store;
  env: Env;
  /** Creation ids of this request and the ids they got: `#m` in a later call is `m`'s. */
  created: Map<string, string>;
  /** One more response to the call, after its own (RFC 8620 §5.3, an implicit call). */
  also(name: string, args: Json): void;
  /** The Email with this id has another id, blob or size since its import: the answers name the ones it has now. */
  changed(id: string, now: { id: string; blobId: string; size: number }): void;
  /** Sets the alarm for the work that is in the store now, so a stop in the middle of the call does not hold it up. */
  arm(): Promise<void>;
}

export interface Method {
  /** The capability that a request names in `using` to call it. */
  capability: string;
  run(args: Json, ctx: Context): Json | Promise<Json>;
}

/** A method-level error (RFC 8620 §3.6.2). */
export class MethodError extends Error {
  type: string;
  constructor(type: string, description?: string) {
    super(description);
    this.type = type;
  }
}

/** A refusal of one object of a `/set` or `/import` (RFC 8620 §5.3). */
export interface SetError {
  type: string;
  description?: string;
  properties?: string[];
  /** Of `tooLarge` and `tooManyRecipients` (RFC 8621 §7.5). */
  maxSize?: number;
  maxRecipients?: number;
}

export function invalid(description: string): MethodError {
  return new MethodError("invalidArguments", description);
}

/** Checks `accountId`, and that every other argument is one of `known`. */
export function check(args: Json, known: string[]): void {
  if (args.accountId !== ACCOUNT) throw new MethodError(typeof args.accountId === "string" ? "accountNotFound" : "invalidArguments");
  for (const name of Object.keys(args)) if (name !== "accountId" && !known.includes(name)) throw invalid(`${name} is not supported.`);
}

export function isObject(value: unknown): value is Json {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** A whole number of at least 0, or `missing` when the argument is absent or null. */
export function count<T>(args: Json, name: string, missing: T): number | T {
  const value = args[name] ?? null;
  if (value === null) return missing;
  if (!Number.isSafeInteger(value) || (value as number) < 0) throw invalid(`${name} must be a whole number of at least 0.`);
  return value as number;
}

export function flag(args: Json, name: string): boolean {
  const value = args[name] ?? false;
  if (typeof value !== "boolean") throw invalid(`${name} must be true or false.`);
  return value;
}

/** An object by id, or empty when the argument is absent or null. */
export function objects(args: Json, name: string): [string, unknown][] {
  const value = args[name] ?? {};
  if (!isObject(value)) throw invalid(`${name} must be an object.`);
  return Object.entries(value);
}

export function strings(args: Json, name: string): string[] | null {
  const value = args[name] ?? null;
  if (value === null) return null;
  if (!Array.isArray(value) || value.some((v) => typeof v !== "string")) throw invalid(`${name} must be a list of strings.`);
  return value;
}

/** The `ids` of a `/get`, each once. */
export function wantedIds(args: Json): string[] | null {
  const ids = strings(args, "ids");
  if (ids && ids.length > MAX_OBJECTS_IN_GET) throw new MethodError("requestTooLarge");
  return ids && [...new Set(ids)];
}

/** The `properties` of a `/get`, always with the id. */
export function wantedProperties(args: Json, known: readonly string[]): Set<string> {
  const properties = strings(args, "properties");
  for (const p of properties ?? []) if (!known.includes(p)) throw invalid(`The property ${p} is not supported.`);
  return new Set(["id", ...(properties ?? known)]);
}

/** `ifInState` of a change, and its number of objects. */
export function checkSet(args: Json, state: string, objectCount: number): void {
  if (objectCount > MAX_OBJECTS_IN_SET) throw new MethodError("requestTooLarge");
  const wanted = args.ifInState ?? null;
  if (wanted !== null && wanted !== state) throw new MethodError("stateMismatch");
}

/** Null for an empty map: no object is in it (RFC 8620 §5.3). */
export function orNull<T>(map: Map<string, T>): Record<string, T> | null {
  return map.size > 0 ? Object.fromEntries(map) : null;
}

/** A token of a JSON pointer (RFC 6901). */
export function unescaped(token: string): string {
  return token.replaceAll("~1", "/").replaceAll("~0", "~");
}
