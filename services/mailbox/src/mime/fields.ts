// The header section of a message or of a part: where it ends, and its fields. Mail bytes are
// hostile: nothing here throws, and each scan is one pass.

import { binary, unbinary } from "./decode.ts";

export interface Field {
  name: string;
  /** The raw value: the space after the colon and the folds (CRLF) stay. */
  value: string;
}

/** The most fields read from one header section. */
const MAX_FIELDS = 5000;
/** The longest value read for its parameters. */
const MAX_VALUE = 4096;

/** Finds the empty line that ends a header section, over any split into chunks. */
export class HeaderEnd {
  // A line that is empty so far; a section can be empty, so the first line counts too.
  #empty = true;
  #cr = false;

  /** The offset in `chunk` of the first byte after the empty line, or -1 when it is not there. */
  feed(chunk: Uint8Array): number {
    let i = 0;
    while (i < chunk.length) {
      if (this.#empty) {
        const b = chunk[i];
        if (b === 10) return i + 1;
        if (b === 13 && !this.#cr) {
          this.#cr = true;
          i++;
          continue;
        }
        this.#empty = false;
      }
      const lf = chunk.indexOf(10, i);
      if (lf < 0) return -1;
      i = lf + 1;
      this.#empty = true;
      this.#cr = false;
    }
    return -1;
  }
}

/** The header section and the body. With no empty line all of it is header. */
export function split(bytes: Uint8Array): { head: Uint8Array; body: Uint8Array } {
  const end = new HeaderEnd().feed(bytes);
  return end < 0 ? { head: bytes, body: new Uint8Array() } : { head: bytes.subarray(0, end), body: bytes.subarray(end) };
}

/** The fields, in order. A line that is no field is left out; control characters are spaces. */
export function parseFields(head: Uint8Array): Field[] {
  const fields: Field[] = [];
  let lines: string[] | null = null;
  const close = () => {
    if (lines) fields[fields.length - 1].value = lines.join("\r\n");
  };
  for (const raw of headerText(head).split("\n")) {
    const line = raw.replace(/\r$/, "").replace(/[\x00-\x08\x0b-\x1f\x7f]/g, " ");
    if (line === "") continue;
    if (line[0] === " " || line[0] === "\t") {
      // A fold of white space only would read as the end of the section.
      if (lines && line.trim() !== "") lines.push(line);
      continue;
    }
    close();
    lines = null;
    if (fields.length === MAX_FIELDS) break;
    const colon = line.indexOf(":");
    const name = line.slice(0, Math.max(colon, 0)).trimEnd();
    if (!/^[!-9;-~]+$/.test(name)) continue;
    fields.push({ name, value: "" });
    lines = [line.slice(colon + 1)];
  }
  close();
  return fields;
}

/** Header bytes are UTF-8 (RFC 6532), or the one-byte text of an old program. */
function headerText(head: Uint8Array): string {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(head);
  } catch {
    return new TextDecoder("windows-1252").decode(head);
  }
}

/** The unfolded value of the first field `name`, or null. */
export function first(fields: Field[], name: string): string | null {
  return values(fields, name)[0] ?? null;
}

/** The unfolded values of every field `name`. */
export function values(fields: Field[], name: string): string[] {
  return fields.filter((f) => f.name.toLowerCase() === name).map((f) => f.value.replace(/\r\n/g, "").trim());
}

/** The message ids (`<…>`) in the first field `name`. */
export function messageIds(fields: Field[], name: string): string[] {
  return first(fields, name)?.match(/<[^<>\s]{1,900}>/g) ?? [];
}

/** The message's own Message-ID, or null when it has none that a reply could name. */
export function messageId(fields: Field[]): string | null {
  return messageIds(fields, "message-id")[0] ?? null;
}

/** The header section with the first field `name` replaced by `value`, or with null taken away, and no other field `name`. */
export function rewritten(head: Uint8Array, name: string, value: string | null): Uint8Array {
  let line = value === null ? "" : `${name}: ${value}\r\n`;
  const text = binary(head).replace(new RegExp(`^${name}[ \\t]*:[^\\n]*\\n?(?:[ \\t][^\\n]*\\n?)*`, "gim"), () => {
    const out = line;
    line = "";
    return out;
  });
  return unbinary(text);
}

/** `text/plain; charset="utf-8"` as its lowercase value and its parameters. */
export function parameters(value: string): { value: string; params: Map<string, string> } {
  const params = new Map<string, string>();
  value = value.slice(0, MAX_VALUE);
  const end = value.indexOf(";");
  const rest = end < 0 ? "" : value.slice(end + 1);
  for (const m of rest.matchAll(/([^\s=;"]{1,100})=(?:"((?:[^"\\]|\\.)*)"|([^\s;"]*))/g)) {
    const name = m[1].toLowerCase();
    if (!params.has(name)) params.set(name, m[2] !== undefined ? m[2].replace(/\\(.)/g, "$1") : m[3]);
  }
  return { value: (end < 0 ? value : value.slice(0, end)).trim().toLowerCase(), params };
}
