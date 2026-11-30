// Text that people typed (host names, event titles, custom texts, messages, invitee answers) goes
// into mail to addresses that anyone can type. Mail clients turn addresses into links, so a host
// could send a phishing link from the service's domain. plain() keeps the words but breaks every
// link: the scheme goes, and the dots of a domain become "[.]" ("evil.example" → "evil[.]example").
// Only the service's own links (manage, reschedule, book again) and the meeting place stay links.

// Characters that hide inside a link and change nothing a reader sees.
const INVISIBLE = /[­​-‏‪-‮⁠-⁤﻿]/g;
// Dots that clients read as the dot of a domain (ideographic, fullwidth, halfwidth).
const DOTS = /[。．｡]/g;
const SCHEME = /\b(?:https?|ftp|mailto|file|data|javascript|tel|sms):\/{0,3}/gi;
// Labels joined by dots that end in a top-level name of two or more letters: a domain, also inside
// a URL or an address. Digits only after the last dot ("10.30") is no domain.
const DOMAIN = /(?:[\p{L}\p{N}_-]+\.)+(?:\p{L}[\p{L}\p{N}-]*\p{L}|xn--[a-z0-9-]+)/giu;

export function plain(s: string): string {
  return s
    .normalize("NFKC")
    .replace(INVISIBLE, "")
    .replace(DOTS, ".")
    .replace(SCHEME, "")
    .replace(DOMAIN, (d) => d.replace(/\./g, "[.]"));
}
