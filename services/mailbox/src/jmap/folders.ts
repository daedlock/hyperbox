// The folders as JMAP Mailboxes (RFC 8621 §2). The set is fixed: no method makes or renames one.

import type { Folder, Store } from "../store.ts";
import { stateOf } from "./ids.ts";
import type { Context, Json } from "./method.ts";
import { check, count, flag, isObject, MethodError, wantedIds, wantedProperties } from "./method.ts";
import { ACCOUNT } from "./session.ts";

const PROPERTIES = ["id", "name", "parentId", "role", "sortOrder", "totalEmails", "unreadEmails", "totalThreads", "unreadThreads", "myRights", "isSubscribed"];
const COUNTS = ["totalEmails", "unreadEmails", "totalThreads", "unreadThreads"];

export function getMailboxes(args: Json, { store }: Context): Json {
  check(args, ["ids", "properties"]);
  const properties = wantedProperties(args, PROPERTIES);
  const folders = store.folders();
  const ids = wantedIds(args) ?? folders.map((f) => f.id);
  const found = ids.map((id) => folders.find((f) => f.id === id));
  return {
    accountId: ACCOUNT,
    // The counts are part of a Mailbox, so it changes with the mail in it.
    state: stateOf(store),
    list: found.filter((f) => f !== undefined).map((f) => mailboxOf(f, properties, store)),
    notFound: ids.filter((_, i) => found[i] === undefined),
  };
}

function mailboxOf(folder: Folder, properties: Set<string>, store: Store): Json {
  // A count reads every Email of the folder, so only a client that asks for one pays for it.
  const counts = COUNTS.some((c) => properties.has(c)) ? store.counts(folder.id) : null;
  const all: Json = {
    id: folder.id,
    name: folder.name,
    parentId: null,
    role: folder.role,
    sortOrder: folder.place,
    totalEmails: counts?.emails,
    unreadEmails: counts?.unread,
    totalThreads: counts?.threads,
    unreadThreads: counts?.unreadThreads,
    myRights: {
      mayReadItems: true, mayAddItems: true, mayRemoveItems: true, maySetSeen: true, maySetKeywords: true,
      mayCreateChild: false, mayRename: false, mayDelete: false, maySubmit: true,
    },
    isSubscribed: true,
  };
  return Object.fromEntries(Object.entries(all).filter(([name]) => properties.has(name)));
}

export function queryMailboxes(args: Json, { store }: Context): Json {
  check(args, ["filter", "sort", "position", "limit", "calculateTotal"]);
  const filter = args.filter ?? {};
  if (!isObject(filter) || Object.keys(filter).some((k) => k !== "role")) throw new MethodError("unsupportedFilter");
  if (Array.isArray(args.sort) && args.sort.length > 0) throw new MethodError("unsupportedSort");
  const ids = store.folders().filter((f) => filter.role === undefined || f.role === filter.role).map((f) => f.id);
  const position = count(args, "position", 0);
  return {
    accountId: ACCOUNT,
    // The list of folders itself: it stays the same while mail comes between two pages.
    queryState: `${store.epoch}-${ids.length}`,
    canCalculateChanges: false,
    position,
    ids: ids.slice(position, position + count(args, "limit", ids.length)),
    ...(flag(args, "calculateTotal") ? { total: ids.length } : {}),
  };
}
