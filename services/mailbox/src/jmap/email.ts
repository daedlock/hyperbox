// The Email methods (RFC 8621 §4). The store keeps the state and the order; this file reads the
// arguments and writes the answers.

import { objectKey } from "../blobs.ts";
import { describe, HEAD_BYTES } from "../message.ts";
import { messageId } from "../mime/fields.ts";
import type { Email, Filter, Store } from "../store.ts";
import { emailId, emailNum, secondsOf, seqOf, stateOf, threadId, utcDate } from "./ids.ts";
import type { Context, Json, SetError } from "./method.ts";
import { check, checkSet, count, flag, invalid, isObject, MethodError, objects, orNull, strings, unescaped, wantedIds, wantedProperties } from "./method.ts";
import { ACCOUNT, MAX_OBJECTS_IN_GET } from "./session.ts";

const PROPERTIES = ["id", "blobId", "threadId", "mailboxIds", "keywords", "size", "receivedAt", "headers", "preview"];
/** The most ids in one page of a query. */
const MAX_PAGE = 500;
const MAX_KEYWORDS = 100;

export function get(args: Json, { store }: Context): Json {
  check(args, ["ids", "properties"]);
  const properties = wantedProperties(args, PROPERTIES);
  const ids = wantedIds(args);
  // All of a mailbox is more than one answer holds; a client finds its ids with a query.
  if (!ids) throw new MethodError("requestTooLarge");
  const nums = ids.map(emailNum).filter((n) => n !== null);
  const list = store.emails(nums, properties.has("headers") || properties.has("preview"));
  if (["blobId", "size", "headers"].some((name) => properties.has(name))) store.told(nums);
  const found = new Set(list.map((e) => emailId(e.num)));
  return {
    accountId: ACCOUNT,
    state: stateOf(store),
    list: list.map((e) => emailOf(e, properties)),
    notFound: ids.filter((id) => !found.has(id)),
  };
}

function emailOf(email: Email, properties: Set<string>): Json {
  const all: Json = {
    id: emailId(email.num),
    blobId: email.blob,
    threadId: threadId(email.thread),
    mailboxIds: trueFor(email.mailboxes),
    keywords: trueFor(email.keywords),
    size: email.size,
    receivedAt: utcDate(email.received),
    headers: properties.has("headers") ? headersOf(email.headers) : [],
    preview: email.preview,
  };
  return Object.fromEntries(Object.entries(all).filter(([name]) => properties.has(name)));
}

function trueFor(keys: string[]): Record<string, true> {
  return Object.fromEntries(keys.map((k) => [k, true]));
}

/** The stored section as `EmailHeader` objects with their raw values. */
function headersOf(section: string): { name: string; value: string }[] {
  if (section === "") return [];
  return section.split(/\r\n(?![ \t])/).map((field) => {
    const colon = field.indexOf(":");
    return { name: field.slice(0, colon), value: field.slice(colon + 1) };
  });
}

export function query(args: Json, { store }: Context): Json {
  check(args, ["filter", "sort", "position", "anchor", "anchorOffset", "limit", "calculateTotal", "collapseThreads"]);
  const filter = filterOf(args.filter ?? {});
  checkSort(args.sort ?? []);
  if (flag(args, "collapseThreads")) throw invalid("collapseThreads is not supported.");
  const asked = count(args, "limit", null);
  const limit = Math.min(asked ?? MAX_PAGE, MAX_PAGE);
  const position = count(args, "position", 0);
  const anchor = args.anchor ?? null;
  let nums: number[] | null;
  if (anchor === null) {
    nums = store.page(filter, { position }, limit);
  } else {
    const num = emailNum(anchor);
    nums = num === null ? null : store.page(filter, { anchor: num, offset: count(args, "anchorOffset", 0) }, limit);
  }
  if (!nums) throw new MethodError("anchorNotFound");
  return {
    accountId: ACCOUNT,
    queryState: stateOf(store),
    canCalculateChanges: false,
    // The position after an anchor is a count of every Email before it, on each page: a first sync
    // would read the mailbox many times over. The client pages by anchor and does not use it.
    ...(anchor === null ? { position } : {}),
    ids: nums.map(emailId),
    // A page shorter than this is the last one, so the client must know a limit it did not ask for.
    ...(limit === asked ? {} : { limit }),
    ...(flag(args, "calculateTotal") ? { total: store.total(filter) } : {}),
  };
}

function filterOf(filter: unknown): Filter {
  if (!isObject(filter)) throw invalid("filter must be an object.");
  const out: Filter = {};
  for (const [name, value] of Object.entries(filter)) {
    if (name === "inMailbox") {
      if (typeof value !== "string") throw invalid("inMailbox must be an id.");
      out.mailbox = value;
    } else if (name === "after" || name === "before") {
      const seconds = secondsOf(value);
      if (seconds === null) throw invalid(`${name} must be a UTC date.`);
      out[name] = seconds;
    } else {
      throw new MethodError("unsupportedFilter");
    }
  }
  return out;
}

/** Newest first is the one order, and the default. */
function checkSort(sort: unknown): void {
  if (!Array.isArray(sort)) throw invalid("sort must be a list.");
  if (sort.length === 0) return;
  const [by] = sort;
  if (sort.length > 1 || !isObject(by) || by.property !== "receivedAt" || by.isAscending !== false) throw new MethodError("unsupportedSort");
}

export function changes(args: Json, { store }: Context): Json {
  check(args, ["sinceState", "maxChanges"]);
  if (typeof args.sinceState !== "string") throw invalid("sinceState must be a state.");
  const max = count(args, "maxChanges", MAX_OBJECTS_IN_GET);
  if (max === 0) throw invalid("maxChanges must be more than 0.");
  const since = seqOf(store, args.sinceState);
  if (since === null) throw new MethodError("cannotCalculateChanges");
  const found = store.changes(since, Math.min(max, MAX_OBJECTS_IN_GET));
  return {
    accountId: ACCOUNT,
    oldState: args.sinceState,
    newState: stateOf(store, found.seq),
    hasMoreChanges: found.more,
    created: found.created.map(emailId),
    updated: found.updated.map(emailId),
    destroyed: found.destroyed.map(emailId),
  };
}

export function set(args: Json, { store, created }: Context): Json {
  check(args, ["ifInState", "create", "update", "destroy"]);
  const [creates, updates] = [objects(args, "create"), objects(args, "update")];
  const real = (id: string) => (id.startsWith("#") ? (created.get(id.slice(1)) ?? id) : id);
  const destroys = [...new Set((strings(args, "destroy") ?? []).map(real))];
  const oldState = stateOf(store);
  checkSet(args, oldState, creates.length + updates.length + destroys.length);

  const notCreated = new Map<string, SetError>();
  const updated = new Map<string, null>();
  const notUpdated = new Map<string, SetError>();
  const destroyed: string[] = [];
  const notDestroyed = new Map<string, SetError>();
  for (const [id] of creates) notCreated.set(id, { type: "forbidden", description: "An Email is made from an upload with Email/import." });
  for (const [given, patch] of updates) {
    const id = real(given);
    const refusal: SetError | null = destroys.includes(id) ? { type: "willDestroy" } : updateEmail(store, id, patch);
    if (refusal) notUpdated.set(id, refusal);
    else updated.set(id, null);
  }
  for (const id of destroys) {
    const num = emailNum(id);
    if (num !== null && store.destroy(num)) destroyed.push(id);
    else notDestroyed.set(id, { type: "notFound" });
  }
  return {
    accountId: ACCOUNT,
    oldState,
    newState: stateOf(store),
    created: null,
    notCreated: orNull(notCreated),
    updated: orNull(updated),
    notUpdated: orNull(notUpdated),
    destroyed: destroyed.length > 0 ? destroyed : null,
    notDestroyed: orNull(notDestroyed),
  };
}

/** Changes the mailboxes and keywords of one Email by a patch (RFC 8620 §5.3); null when it is done. */
export function updateEmail(store: Store, id: string, patch: unknown): SetError | null {
  const num = emailNum(id);
  const [email] = num === null ? [] : store.emails([num], false);
  if (!email) return { type: "notFound" };
  if (!isObject(patch)) return { type: "invalidPatch" };
  const sets = { mailboxIds: new Set(email.mailboxes), keywords: new Set(email.keywords) };
  for (const [path, value] of Object.entries(patch)) {
    const [property, key, ...rest] = path.split("/").map(unescaped);
    if ((property !== "mailboxIds" && property !== "keywords") || rest.length > 0) return badProperty(path);
    if (key === undefined) {
      const whole = trueKeys(value);
      if (!whole || Object.keys(patch).some((p) => p.startsWith(`${property}/`))) return badProperty(path);
      sets[property] = whole;
    } else if (value === true) {
      sets[property].add(key);
    } else if (value === null) {
      sets[property].delete(key);
      sets[property].delete(key.toLowerCase());
    } else {
      return badProperty(path);
    }
  }
  const checked = checkedSets(store, sets.mailboxIds, sets.keywords);
  if ("type" in checked) return checked;
  store.update(email.num, checked.mailboxes, checked.keywords);
  return null;
}

function badProperty(...properties: string[]): SetError {
  return { type: "invalidProperties", properties };
}

/** The keys of an object whose every value is `true`, or null. */
function trueKeys(value: unknown): Set<string> | null {
  return isObject(value) && Object.values(value).every((v) => v === true) ? new Set(Object.keys(value)) : null;
}

/** An Email is in at least one mailbox that is there; a keyword is lowercase (RFC 8621 §4.1.1). */
function checkedSets(store: Store, mailboxes: Set<string>, keywords: Set<string>): { mailboxes: Set<string>; keywords: Set<string> } | SetError {
  const known = new Set(store.folders().map((f) => f.id));
  if (mailboxes.size === 0 || [...mailboxes].some((m) => !known.has(m))) return badProperty("mailboxIds");
  if ([...keywords].some((k) => !/^[!#$&'+,\-./0-9:;<=>?@A-Z[^_`a-z|}~]{1,255}$/.test(k))) return badProperty("keywords");
  if (keywords.size > MAX_KEYWORDS) return { type: "tooManyKeywords" };
  return { mailboxes, keywords: new Set([...keywords].map((k) => k.toLowerCase())) };
}

export async function importEmails(args: Json, ctx: Context): Promise<Json> {
  check(args, ["ifInState", "emails"]);
  const { store, created } = ctx;
  const emails = objects(args, "emails");
  const oldState = stateOf(store);
  checkSet(args, oldState, emails.length);
  const made = new Map<string, Json>();
  const notCreated = new Map<string, SetError>();
  for (const [creationId, wanted] of emails) {
    const result = await importEmail(ctx, wanted);
    if (typeof result !== "number") {
      notCreated.set(creationId, result);
      continue;
    }
    const [email] = store.emails([result], false);
    created.set(creationId, emailId(result));
    made.set(creationId, { id: emailId(result), blobId: email.blob, threadId: threadId(email.thread), size: email.size });
  }
  return { accountId: ACCOUNT, oldState, newState: stateOf(store), created: orNull(made), notCreated: orNull(notCreated) };
}

/** Makes an Email from a blob; its number, or why there is none. */
async function importEmail({ store, env }: Context, wanted: unknown): Promise<number | SetError> {
  if (!isObject(wanted) || typeof wanted.blobId !== "string") return badProperty("blobId");
  const { blobId: blob, receivedAt = null } = wanted;
  const mailboxes = trueKeys(wanted.mailboxIds);
  const keywords = trueKeys(wanted.keywords ?? {});
  if (!mailboxes) return badProperty("mailboxIds");
  if (!keywords) return badProperty("keywords");
  const checked = checkedSets(store, mailboxes, keywords);
  if ("type" in checked) return checked;
  const received = receivedAt === null ? Math.floor(Date.now() / 1000) : secondsOf(receivedAt);
  if (received === null) return badProperty("receivedAt");
  if (store.blobSize(blob) === null) return { type: "blobNotFound" };

  let start: Uint8Array;
  try {
    const object = await env.MAIL.get(objectKey(blob), { range: { offset: 0, length: HEAD_BYTES } });
    if (!object) throw new Error("a blob has no object in R2");
    start = new Uint8Array(await object.arrayBuffer());
  } catch (e) {
    console.error("mailbox: Email/import:", e instanceof Error ? e.message : String(e));
    return { type: "serverFail" };
  }
  const message = describe(start);
  if (message.fields.length === 0) return { type: "invalidEmail" };
  const id = messageId(message.fields);
  // A client that lost the answer sends the same message again, with new bytes. It is the Email that
  // was sent or is on its way, not a second one. After an unknown end a new try is a new Email.
  const send = id !== null && checked.keywords.has("$draft") ? store.sendBy(id) : null;
  if (send && send.state !== "unknown" && store.emails([send.email], false).length > 0) return send.email;
  // The upload can expire while R2 answers: the store looks again.
  return store.import({ blob, received, ...message, ...checked, draftId: checked.keywords.has("$draft") ? id : null }) ?? { type: "blobNotFound" };
}
