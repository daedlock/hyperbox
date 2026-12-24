import { test } from "node:test";
import assert from "node:assert/strict";
import { ADDRESS, header, mail, World } from "./fakes/world.ts";
import type { Json } from "./fakes/world.ts";

const { addressList } = await import("../src/mime/addresses.ts");
const { wordsDecoded } = await import("../src/mime/decode.ts");

const LINA = "lina@example.com";
const OMAR = "omar@example.com";

function own(more: Record<string, string | null> = {}, body?: string): string {
  return mail("Lunch", { From: `Ada <${ADDRESS}>`, To: `Lina <${LINA}>, ${OMAR}`, ...more }, body);
}

/** What Email Sending got for a message to several people. */
async function left(raw: string | Uint8Array, to = [LINA, OMAR]): Promise<Json> {
  const world = new World();
  const result = await world.send(raw, to);
  assert.ok(result !== "unconfirmed" && "sent" in result, JSON.stringify(result));
  assert.equal(world.outbox.left.length, 1);
  assert.deepEqual(world.outbox.left[0].recipients.toSorted(), to.toSorted());
  const [copy] = await world.emails();
  assert.equal(header(copy, "message-id"), world.outbox.left[0].id);
  return world.outbox.left[0].mail as Json;
}

test("no control character of an encoded word goes on in the subject or a name", async () => {
  const word = (text: string) => `=?utf-8?B?${Buffer.from(text).toString("base64")}?=`;
  const mailed = await left(own({ Subject: word("Hi\r\nBcc: victim@example.net\0"), To: `${word("Lina\r\nX: y\0z")} <${LINA}>, ${OMAR}` }));
  assert.equal(mailed.subject, "Hi Bcc: victim@example.net ");
  assert.deepEqual(mailed.to, [{ name: "Lina X: y z", email: LINA }, OMAR]);
});

async function refused(raw: string | Uint8Array, to = [LINA, OMAR]): Promise<void> {
  const world = new World();
  assert.deepEqual(await world.send(raw, to), { refused: "invalidEmail" }, raw.toString());
  assert.equal(world.outbox.left.length, 0);
}

function multipart(kind: string, ...parts: string[]): string {
  const mark = `=_${kind}`;
  return `Content-Type: multipart/${kind}; boundary="${mark}"\r\n\r\n${parts.map((p) => `--${mark}\r\n${p}\r\n`).join("")}--${mark}--\r\n`;
}

/** A message whose body is one part, with that part's own header fields. */
function whole(part: string, more: Record<string, string | null> = {}): string {
  const raw = own({ ...more, "MIME-Version": "1.0" });
  return `${raw.slice(0, raw.indexOf("\r\n\r\n") + 2)}${part}`;
}

const PLAIN = "Content-Type: text/plain; charset=\"utf-8\"\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nCaf=C3=A9 at 12, =\r\n=E2=82=AC 5";
const HTML = `Content-Type: text/html; charset="utf-8"\r\nContent-Transfer-Encoding: base64\r\n\r\n${Buffer.from("<p>Café <img src=\"cid:pic@h\"></p>").toString("base64")}`;
const PIXELS = Uint8Array.from({ length: 600 }, (_, i) => (i * 7) % 256);
const base64 = (bytes: Uint8Array | string) => Buffer.from(bytes).toString("base64").replace(/.{76}/g, "$&\r\n");
const PICTURE = `Content-Type: image/png\r\nContent-ID: <pic@h>\r\nContent-Disposition: inline; filename="pic.png"\r\nContent-Transfer-Encoding: base64\r\n\r\n${base64(PIXELS)}`;
const FILE = `Content-Type: application/pdf\r\nContent-Disposition: attachment; filename="a b.pdf"\r\nContent-Transfer-Encoding: base64\r\n\r\n${base64(PIXELS)}`;

test("several recipients: To, Cc and Bcc in their fields with names, the threading headers, and one Message-ID for all", async () => {
  const mailed = await left(own({
    To: "\"Haddad, Lina\" <LINA@example.com>,\r\n =?utf-8?B?T23DqXI=?= <omar@example.com>",
    Cc: "eve@example.com",
    "Reply-To": "Desk <desk@example.com>",
    Subject: "=?utf-8?Q?Gr=C3=BC=C3?=\r\n =?utf-8?Q?=9Fe_you?= all",
    "In-Reply-To": "<q@example.com>",
    References: "<p@example.com>\r\n <q@example.com>",
    "X-Priority": "1",
    "User-Agent": "Hyperbox",
  }), ["LINA@example.com", OMAR, "eve@example.com", "blind@example.com"]);
  assert.deepEqual(mailed, {
    from: { name: "Ada", email: ADDRESS },
    to: [{ name: "Haddad, Lina", email: "LINA@example.com" }, { name: "Omér", email: OMAR }],
    cc: ["eve@example.com"],
    bcc: ["blind@example.com"],
    replyTo: { name: "Desk", email: "desk@example.com" },
    subject: "Grüße you all",
    text: "Text of Lunch.\r\n",
    headers: { "In-Reply-To": "<q@example.com>", References: "<p@example.com> <q@example.com>", "X-Priority": "1" },
  });
});

test("only Bcc: no address shows, also when the message still has the field", async () => {
  for (const To of [null, "undisclosed-recipients:;"]) {
    const mailed = await left(own({ To, Bcc: `${LINA}, ${OMAR}` }));
    assert.deepEqual([mailed.to, mailed.cc, mailed.bcc], [undefined, undefined, [LINA, OMAR]]);
    assert.ok(!JSON.stringify(mailed.headers).includes("lina"));
  }
});

test("an address that is in To and in Cc gets one mail", async () => {
  const mailed = await left(own({ To: LINA, Cc: `Lina <${LINA.toUpperCase()}>, ${OMAR}, ${OMAR}` }));
  assert.deepEqual([mailed.to, mailed.cc], [[LINA], [OMAR]]);
});

test("text, HTML, an inline picture and files go as they are, files as bytes", async () => {
  const picture = { filename: "pic.png", type: "image/png", disposition: "inline", contentId: "pic@h", content: PIXELS };
  const file = { filename: "a b.pdf", type: "application/pdf", disposition: "attachment", content: PIXELS };
  const eml = "From: sam@example.com\r\nSubject: Old\r\n\r\nGr\u00fc\u00dfe";
  const forms: [string, Json][] = [
    // As Hyperbox writes it (crates/mime/src/build.rs).
    [multipart("mixed", multipart("alternative", PLAIN, multipart("related", HTML, PICTURE)), FILE), { attachments: [picture, file] }],
    // As other programs do.
    [multipart("mixed", multipart("related", multipart("alternative", PLAIN, HTML), PICTURE), FILE), { attachments: [picture, file] }],
    [multipart("mixed", multipart("alternative", PLAIN, HTML), PICTURE.replace("inline", "attachment")), { attachments: [picture] }],
    [multipart("alternative", PLAIN, HTML), {}],
    [multipart("mixed", PLAIN, FILE), { attachments: [file], html: undefined }],
    [multipart("mixed", PLAIN, PICTURE), { attachments: [{ ...file, filename: "pic.png", type: "image/png" }], html: undefined }],
    [multipart("mixed", PLAIN, `Content-Type: message/rfc822; name="old.eml"\r\nContent-Transfer-Encoding: 8bit\r\n\r\n${eml}`), { html: undefined, attachments: [{ filename: "old.eml", type: "message/rfc822", disposition: "attachment", content: new Uint8Array(Buffer.from(eml, "latin1")) }] }],
    [HTML, { text: undefined }],
  ];
  for (const [part, want] of forms) {
    const mailed = await left(Buffer.from(whole(part), "latin1"));
    const got = { text: mailed.text, html: mailed.html, attachments: mailed.attachments?.map((a: Json) => ({ ...a, content: new Uint8Array(a.content) })) };
    assert.deepEqual(got, { text: "Café at 12, € 5", html: "<p>Café <img src=\"cid:pic@h\"></p>", attachments: undefined, ...want }, part);
  }
});

test("a file of 18 MB keeps its bytes", async () => {
  const bytes = new Uint8Array(18 << 20).map((_, i) => (i * 31) >> 3);
  const mailed = await left(whole(multipart("mixed", PLAIN, FILE.slice(0, FILE.indexOf("\r\n\r\n") + 4) + base64(bytes))));
  assert.ok(Buffer.from(bytes).equals(mailed.attachments[0].content));
});

test("an empty message still leaves: Email Sending needs some text", async () => {
  assert.equal((await left(whole("Content-Type: text/plain\r\n\r\n"))).text, "\r\n");
  const mailed = await left(whole(multipart("mixed", "Content-Type: text/plain\r\n\r\n", FILE), { Subject: null }));
  assert.deepEqual([mailed.text, mailed.subject, mailed.attachments.length], ["\r\n", "", 1]);
});

test("file names and types from each way to write them", async () => {
  const names: [string, string, string][] = [
    ["application/pdf", "attachment; filename*=utf-8''Gr%C3%BC%C3%9Fe%20a.pdf", "Grüße a.pdf"],
    ["application/pdf", "attachment; filename*0*=utf-8''Gr%C3; filename*1*=%BC%C3%9Fe; filename*2=\" 100%25.pdf\"", "Grüße 100%25.pdf"],
    ["application/pdf", "attachment; filename*=iso-8859-1'de'Gr%FC%DFe.pdf", "Grüße.pdf"],
    ["application/pdf", "attachment; filename=\"=?utf-8?B?R3LDvMOfZQ==?=.pdf\"", "Grüße.pdf"],
    ["application/pdf", "attachment; filename=\"say \\\"hi\\\".pdf\"", "say \"hi\".pdf"],
    ["application/pdf; name=\"b.pdf\"", "attachment", "b.pdf"],
    ["application/pdf", "attachment", "attachment"],
  ];
  for (const [type, disposition, want] of names) {
    const mailed = await left(whole(multipart("mixed", PLAIN, `Content-Type: ${type}\r\nContent-Disposition: ${disposition}\r\n\r\nx`)));
    assert.deepEqual([mailed.attachments[0].filename, mailed.attachments[0].type], [want, "application/pdf"]);
  }
  const typed = async (type: string) => (await left(whole(multipart("mixed", PLAIN, `Content-Type: ${type}\r\nContent-Disposition: attachment\r\n\r\nx`)))).attachments[0].type;
  assert.equal(await typed("text/calendar; charset=\"UTF-8\"; method=REPLY; name=\"i.ics\""), "text/calendar; method=REPLY; charset=UTF-8");
  assert.equal(await typed("nonsense"), "application/octet-stream");
});

test("too many references: the first and the newest stay, in 2048 bytes", async () => {
  const ids = Array.from({ length: 100 }, (_, i) => `<${String(i).padStart(30, "0")}@example.com>`);
  const { headers } = await left(own({ References: ids.join("\r\n ") }));
  const kept = headers.References.split(" ");
  assert.ok(headers.References.length <= 2048 && headers.References.length > 2000);
  assert.deepEqual(kept, [ids[0], ...ids.slice(1 - kept.length)]);
});

test("a message with no faithful form is refused, and never sent damaged", async () => {
  const signature = "Content-Type: application/pgp-signature; name=\"signature.asc\"\r\n\r\nx";
  const calendar = "Content-Type: text/calendar\r\n\r\nBEGIN:VCALENDAR";
  const encoded = (encoding: string, body: string) => `Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: ${encoding}\r\n\r\n${body}`;
  for (const part of [
    multipart("signed", PLAIN, signature),
    multipart("encrypted", signature, FILE),
    multipart("report", PLAIN, FILE),
    "Content-Type: application/pkcs7-mime; name=\"smime.p7m\"\r\nContent-Transfer-Encoding: base64\r\n\r\neA==",
    multipart("mixed", multipart("signed", PLAIN, signature), FILE),
    multipart("alternative", PLAIN, HTML, calendar),
    multipart("alternative", HTML, PLAIN),
    multipart("mixed", PLAIN, "Content-Type: text/plain\r\n\r\nA second text."),
    multipart("mixed", PLAIN, multipart("mixed", FILE)),
    multipart("mixed", FILE, PLAIN),
    multipart("mixed", "Content-Type: text/plain\r\nContent-Disposition: attachment; filename=\"a.txt\"\r\n\r\nx", FILE),
    Array.from({ length: 5 }, (_, i) => i).reduce((inner, i) => multipart(i % 2 ? "alternative" : "related", inner).replaceAll(/=_(alternative|related)(?!\d)/g, `=_$1${i}`), HTML),
    multipart("related", PLAIN, PICTURE),
    multipart("related", multipart("mixed", HTML, FILE), PICTURE),
    multipart("mixed", ...Array.from({ length: 120 }, () => PLAIN)),
    // Cut off, or broken: what is missing is not known.
    multipart("mixed", PLAIN, FILE).replace("--=_mixed--\r\n", ""),
    multipart("mixed"),
    "Content-Type: multipart/mixed\r\n\r\nno boundary",
    encoded("base64", "Q2Fm*w6k="),
    encoded("base64", "Q2Fmw"),
    encoded("base64", "Q2Fm=w6k"),
    encoded("quoted-printable", "50 =G0"),
    encoded("x-uuencode", "x"),
    encoded("8bit", "Gr\u00fc\u00dfe"),
    "Content-Type: text/plain; charset=x-none\r\n\r\nx",
    multipart("mixed", PLAIN, FILE.replace(/$/, "*")),
  ]) await refused(Buffer.from(whole(part), "latin1"));
  await refused(own({ To: `${LINA}, ${OMAR}, stranger@example.com` }));
  await refused(own({ To: `${LINA}, ${OMAR}, not an address` }));
  await refused(own({ "Reply-To": "a@example.com, b@example.com" }));
});

test("one recipient takes any form: a signed message leaves as it is", async () => {
  const world = new World();
  const raw = whole(multipart("signed", PLAIN, "Content-Type: application/pgp-signature\r\n\r\nx"));
  assert.ok("sent" in (await world.send(raw, [LINA]) as Json));
  assert.ok(world.outbox.left[0].raw!.endsWith(raw.slice(raw.indexOf("\r\n\r\n"))));
});

test("address lists, as the client reads them for the envelope", () => {
  const emails = (list: string) => addressList(list)?.map((a) => (a.name ? `${a.name}|${a.email}` : a.email)) ?? null;
  assert.deepEqual(emails("a@example.com, B C <b@example.com>,, \"D, \\\"E\\\"\" <d@example.com>"), ["a@example.com", "B C|b@example.com", "D, \"E\"|d@example.com"]);
  assert.deepEqual(emails("Team: a@example.com, B <b@example.com>;, c@example.com (Sam \\) S)"), ["a@example.com", "B|b@example.com", "c@example.com"]);
  assert.deepEqual(emails("nobody:;"), []);
  assert.deepEqual(emails(""), []);
  for (const broken of ["Lina", "a@b@c", "<a@example.com", "a@example.com>", "\"a <a@example.com>", "<a@example.com> <b@example.com>", "a b@example.com", "x <a@example.com, b@example.com>", "(a@example.com"]) assert.equal(emails(broken), null, broken);
});

test("encoded words", () => {
  assert.equal(wordsDecoded("=?UTF-8?q?a_b?= c =?iso-8859-1*en?Q?=FC?= =?utf-8?B?w58=?="), "a b c üß");
  assert.equal(wordsDecoded("1 =? 2 ?= 3"), "1 =? 2 ?= 3");
});

test("hostile messages to several people end in a refusal or a send, in little time", async () => {
  const deep = Array.from({ length: 3000 }, (_, i) => `Content-Type: multipart/alternative; boundary="b${i}"\r\n\r\n--b${i}\r\n`).join("");
  const bodies = [
    deep,
    `Content-Type: multipart/mixed; boundary="b"\r\n\r\n${"--b\r\n".repeat(100_000)}`,
    `Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n${"=".repeat(500_000)}`,
    `Content-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\n${"=".repeat(500_000)}`,
    `X-Long: ${"=?utf-8?Q?".repeat(20_000)}\r\nSubject: ${"=?u?B?".repeat(20_000)}\r\n\r\nx`,
    `Cc: ${"\"\\".repeat(100_000)}\r\n\r\nx`,
    `Cc: ${"(".repeat(100_000)}${"<".repeat(100_000)}\r\n\r\nx`,
  ];
  let seed = 7;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  const good = whole(multipart("mixed", multipart("alternative", PLAIN, multipart("related", HTML, PICTURE)), FILE));
  for (let i = 0; i < 300; i++) {
    const at = random(good.length);
    bodies.push(good.slice(good.indexOf("Content-Type"), at) + ["", "\r\n", "--=_mixed", "\"", "=", "\u00ff", ";"][random(7)] + good.slice(at + random(40)));
  }
  const start = performance.now();
  for (const body of bodies) {
    const world = new World();
    const result = await world.send(Buffer.from(whole(body), "latin1"), [LINA, OMAR]);
    assert.notEqual(result, "unconfirmed", body.slice(0, 200));
    assert.equal(world.outbox.left.length, "sent" in (result as Json) ? 1 : 0);
  }
  assert.ok(performance.now() - start < 10_000);
});
