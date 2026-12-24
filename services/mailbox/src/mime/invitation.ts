// The one kind of message that can go to several people as several messages: an invitation, its
// update, its cancellation or an answer (iMIP, RFC 6047).

import type { Entity } from "./parts.ts";
import { children } from "./parts.ts";

/** `mixed`, `alternative`, `related`, and the part: no program writes it deeper. */
const MAX_DEPTH = 4;

/**
 * True when a calendar part with a METHOD is a part of what the message says, not a file in it. One
 * in a signed message does not count: what is signed is not looked into.
 */
export function isInvitation(part: Entity, depth = 0): boolean {
  if (part.attached) return false;
  if (part.type === "text/calendar") return Boolean(part.params.get("method"));
  if (depth === MAX_DEPTH || !/^multipart\/(?:mixed|alternative|related)$/.test(part.type)) return false;
  return children(part).parts.some((inner) => isInvitation(inner, depth + 1));
}
