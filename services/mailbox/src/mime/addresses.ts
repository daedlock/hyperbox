// The address lists of From, To, Cc and Reply-To (RFC 5322 §3.4).

import { oneLine, wordsDecoded } from "./decode.ts";

export interface Address {
  /** Empty when the list gives none. */
  name: string;
  email: string;
}

/** One address with nothing that a header or an envelope could read as more than that. */
export function isAddress(email: string): boolean {
  return email.length <= 254 && /^[^\s\x00-\x1f\x7f<>(),;:"\\@]+@[^\s\x00-\x1f\x7f<>(),;:"\\@]+$/.test(email);
}

/** The addresses in `value`, without comments and group names; null when one of them is no address. */
export function addressList(value: string): Address[] | null {
  const out: Address[] = [];
  let name = "";
  let email: string | null = null;
  const flush = () => {
    const words = oneLine(wordsDecoded(name.trim())).replace(/\s+/g, " ");
    if (email !== null) out.push({ name: words, email });
    else if (words !== "") out.push({ name: "", email: words });
    name = "";
    email = null;
  };
  for (const [token] of value.matchAll(/"(?:[^"\\]|\\.)*"|<[^<>]*>|\((?:[^()\\]|\\.)*\)|[(),;:"<>]|[^(),;:"<>]+/g)) {
    if (/^\(./.test(token)) continue;
    if (/^"./.test(token)) name += token.slice(1, -1).replace(/\\(.)/g, "$1");
    else if (/^<./.test(token) && email === null) email = token.slice(1, -1).trim();
    else if (token === "," || token === ";") flush();
    // The name of a group.
    else if (token === ":" && email === null && !name.includes("@")) name = "";
    else if (/^[^(:"<>]/.test(token) && token !== ")") name += token;
    else return null;
  }
  flush();
  return out.every((a) => isAddress(a.email)) ? out : null;
}
