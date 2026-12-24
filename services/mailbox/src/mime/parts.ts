// The tree of a MIME message: each part's type, encoding and raw body, and the parts of a
// multipart. Hostile bytes give fewer or odd parts, never an error, and a cut-off message says so.

import { unbinary } from "./decode.ts";
import type { Field } from "./fields.ts";
import { first, parameters, parseFields } from "./fields.ts";

const MAX_PARTS = 100;

export interface Entity {
  fields: Field[];
  type: string;
  params: Map<string, string>;
  encoding: string;
  attached: boolean;
  /** One character for each byte. */
  body: string;
}

export function entity(fields: Field[], body: string): Entity {
  const { value, params } = parameters(first(fields, "content-type") ?? "text/plain");
  return {
    fields,
    type: value || "text/plain",
    params,
    encoding: first(fields, "content-transfer-encoding") ?? "",
    attached: parameters(first(fields, "content-disposition") ?? "").value === "attachment",
    body,
  };
}

/** The parts between the boundary lines. Not `whole`: the last one is cut off, or there are more than were read. */
export function children(part: Entity): { parts: Entity[]; whole: boolean } {
  const boundary = part.params.get("boundary");
  const parts: Entity[] = [];
  if (!boundary || boundary.length > 200) return { parts, whole: false };
  const mark = `--${boundary}`;
  let start = -1;
  let at = nextMark(part.body, mark, 0);
  while (parts.length < MAX_PARTS) {
    // The line end before a boundary line is the boundary's.
    if (start >= 0) parts.push(child(at < 0 ? part.body.slice(start) : part.body.slice(start, at).replace(/\r?\n$/, "")));
    if (at < 0) break;
    if (part.body.startsWith("--", at + mark.length)) return { parts, whole: true };
    const line = part.body.indexOf("\n", at);
    if (line < 0) break;
    start = line + 1;
    at = nextMark(part.body, mark, start);
  }
  return { parts, whole: false };
}

/** The next boundary line at or after the line start `from`. A longer boundary that starts the same is another one. */
function nextMark(body: string, mark: string, from: number): number {
  const after = (at: number) => body.indexOf(`\n${mark}`, at) + 1 || -1;
  let at = body.startsWith(mark, from) ? from : after(from);
  while (at >= 0 && !/^(?:--|[ \t\r\n]|$)/.test(body.slice(at + mark.length, at + mark.length + 2))) at = after(at);
  return at;
}

function child(text: string): Entity {
  const end = /^\r?\n|\r?\n\r?\n/.exec(text);
  const head = end ? text.slice(0, end.index) : text;
  return entity(parseFields(unbinary(head)), end ? text.slice(end.index + end[0].length) : "");
}
