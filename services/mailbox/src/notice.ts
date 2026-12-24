// The mail that tells the person who did not get a message, or perhaps did not. It is an Email that
// the Worker writes into the Inbox: it goes to nobody, and `Auto-Submitted` says that no person wrote
// it, so it counts as no answer. The subject of the message can come from anywhere, so it is in the
// header as encoded words only.

import { binary } from "./mime/decode.ts";
import type { Fanout, Recipient } from "./store.ts";

/** What happened to these people, and what the person can do. */
const GROUPS: [Recipient["state"], string][] = [
  ["refused", "These people did not get it, because Cloudflare refused to send it to them. Check the addresses, or tell these people in another way:"],
  ["late", "These people did not get it, because Cloudflare did not take it for them for a day. Send it to them again, or tell them in another way:"],
  ["unknown", "Nobody knows if these people got it, because Cloudflare gave no clear answer. Ask them before you send it to them again:"],
];

/** The raw notice for the person at `address` about the recipients of a message. */
export function notice(message: Pick<Fanout, "messageId" | "sentId" | "subject">, recipients: Recipient[], address: string): Uint8Array {
  const ids = [message.messageId, ...(message.sentId === null ? [] : [message.sentId])];
  const title = "Your message may not have reached everyone";
  const head = [
    `From: "Hyperbox mailbox" <${address}>`,
    `To: <${address}>`,
    `Subject: ${encodedWords(message.subject === "" ? title : `${title}: ${message.subject}`)}`,
    `Date: ${new Date().toUTCString().replace("GMT", "+0000")}`,
    `Message-ID: <${crypto.randomUUID()}@${address.slice(address.lastIndexOf("@") + 1)}>`,
    `In-Reply-To: ${ids.at(-1)}`,
    `References: ${ids.join("\r\n ")}`,
    "Auto-Submitted: auto-generated",
    "MIME-Version: 1.0",
    "Content-Type: text/plain; charset=utf-8",
    "Content-Transfer-Encoding: 8bit",
  ];
  const body = [message.subject === "" ? "Your message may not have reached everyone." : `Your message "${message.subject}" may not have reached everyone.`];
  for (const [state, text] of GROUPS) {
    const people = recipients.filter((r) => r.state === state);
    if (people.length > 0) body.push("", text, ...people.map((r) => `- ${r.address}`));
  }
  if (recipients.some((r) => r.state === "sent")) body.push("", "It was sent to everyone else.");
  body.push("", "Hyperbox does not send it to these people again by itself.");
  return new TextEncoder().encode(`${head.join("\r\n")}\r\n\r\n${body.join("\r\n")}\r\n`);
}

/** Text as encoded words (RFC 2047), each of at most 75 characters and with whole characters only. */
function encodedWords(text: string): string {
  const encoder = new TextEncoder();
  const words: string[] = [];
  let word = "";
  for (const character of text) {
    if (encoder.encode(word + character).length > 45) {
      words.push(word);
      word = "";
    }
    word += character;
  }
  return [...words, word].map((w) => `=?utf-8?B?${btoa(binary(encoder.encode(w)))}?=`).join("\r\n ");
}
