import { test } from "node:test";
import assert from "node:assert/strict";
import "./fakes/workers.ts";
import { describe } from "../src/message.ts";
import { HeaderEnd, parameters, parseFields } from "../src/mime/fields.ts";

const latin1 = (text: string) => Uint8Array.from(text, (c) => c.charCodeAt(0));
const utf8 = (text: string) => new TextEncoder().encode(text);
const previewOf = (raw: string | Uint8Array) => describe(typeof raw === "string" ? utf8(raw) : raw).preview;
const part = (type: string, body: string, more = "") => `Content-Type: ${type}\r\n${more}\r\n${body}`;

test("the preview decodes transfer encodings and charsets", () => {
  assert.equal(previewOf(part("text/plain; charset=utf-8", "Caf=C3=A9 is o=\r\npen =3D)", "Content-Transfer-Encoding: Quoted-Printable\r\n")), "Café is open =)");
  assert.equal(previewOf(part('text/plain; charset="utf-8"', Buffer.from("Grüße aus Köln").toString("base64"), "Content-Transfer-Encoding: base64\r\n")), "Grüße aus Köln");
  assert.equal(previewOf(latin1(part("text/plain; charset=iso-8859-1", "Caf\xe9"))), "Café");
  assert.equal(previewOf(latin1(part("text/plain", "Caf\xe9 without a charset"))), "Café without a charset");
  assert.equal(previewOf(part("text/plain", "Café without a charset")), "Café without a charset");
  // The first part of a message can end inside a character.
  assert.equal(previewOf(latin1(part("text/plain", "Caf\xc3\xa9 for 5 \xe2\x82"))), "Café for 5");
  assert.equal(previewOf(latin1(part("text/plain; charset=shift_jis", "\x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd"))), "こんにちは");
  assert.equal(previewOf(part("text/plain; charset=no-such-charset", "Still text")), "Still text");
});

test("the preview of HTML is its visible text", () => {
  const html = `<!DOCTYPE html><html><head><title>Not this</title><style>p { color: red }</style></head>
    <body><!-- nor <b>this</b> --><script>alert("no")</script><p>Hello <b>A</b>da &amp; Grace&#33;</p><div>Line&nbsp;two</div>\u200c\u034f\u00ad<img src=x alt=no>&hellip;&unknown;</body></html>`;
  assert.equal(previewOf(part("text/html; charset=utf-8", html)), "Hello Ada & Grace! Line two …&unknown;");
  assert.equal(previewOf(part("text/html", `<style>${"a{}".repeat(20_000)}</style>${" \n".repeat(9000)}<p>After it`)), "After it");
});

test("the preview takes the plain part of an alternative, the first text of a mix, and no attachment", () => {
  const multi = (kind: string, parts: string[], boundary = "b") => part(`multipart/${kind}; boundary="${boundary}"`, `preamble\r\n${parts.map((p) => `--${boundary}\r\n${p}\r\n`).join("")}--${boundary}--\r\nepilogue`);
  assert.equal(previewOf(multi("alternative", [part("text/html", "<p>rich</p>"), part("text/plain", "plain")])), "plain");
  assert.equal(previewOf(multi("alternative", [part("text/plain", " \r\n"), part("text/html", "<p>rich</p>")])), "rich");
  assert.equal(previewOf(multi("mixed", [part("text/html", "<p>body</p>"), part("text/plain", "footer")])), "body");
  assert.equal(previewOf(multi("mixed", [part("text/plain", "a file", "Content-Disposition: attachment; filename=a.txt\r\n"), part("text/plain", "the body")])), "the body");
  assert.equal(previewOf(multi("mixed", [part("application/pdf", "%PDF")])), "");
  // The inner boundary starts like the outer one.
  assert.equal(previewOf(multi("mixed", [multi("alternative", [part("text/html", "rich"), part("text/plain", "inner")], "b2"), part("text/plain", "outer")])), "inner");
  const nested = (depth: number): string => (depth === 0 ? part("text/plain", "deep") : multi("mixed", [nested(depth - 1)], `n${depth}-`));
  assert.deepEqual([previewOf(nested(8)), previewOf(nested(9))], ["deep", ""]);
  // The message was cut inside the part.
  assert.equal(previewOf(part('multipart/mixed; boundary="b"', "--b\r\n\r\nNo type and no en")), "No type and no en");
});

test("a preview is one line of at most 256 characters, never half of one", () => {
  const text = previewOf(part("text/plain; charset=utf-8", "👩 \r\n\t".repeat(400)));
  assert.equal(Array.from(text).length, 256);
  assert.doesNotMatch(text, /[\r\n\t]|  /);
  assert.ok(text.isWellFormed());
});

test("fields keep their raw value; lines that are no field are left out", () => {
  const fields = parseFields(utf8("From x\r\nSubject:  A\r\n\tfold\r\nno colon here\r\n lost fold\r\n: no name\r\nBad Name: x\r\nTo :a\0b\rc\nX-Last:\r\n   \r\n"));
  assert.deepEqual(fields, [{ name: "Subject", value: "  A\r\n\tfold" }, { name: "To", value: "a b c" }, { name: "X-Last", value: "" }]);
  assert.equal(parseFields(latin1("Subject: Caf\xe9\r\n"))[0].value, " Café");
});

test("the end of the headers is the same at any split of the bytes", () => {
  for (const [text, end] of [["A: b\r\n\r\nbody", 8], ["A: b\n\nbody", 6], ["\r\nbody", 2], ["A: b\r\n\r\r\nbody\r\n", -1], ["A: b\r\n", -1], ["", -1]] as const) {
    for (let size = 1; size <= Math.max(text.length, 1); size++) {
      const scan = new HeaderEnd();
      let found = -1;
      for (let at = 0; at < text.length && found < 0; at += size) {
        const n = scan.feed(utf8(text).subarray(at, at + size));
        if (n >= 0) found = at + n;
      }
      assert.equal(found, end, `${JSON.stringify(text)} in chunks of ${size}`);
    }
  }
});

test("parameters read quotes and escapes, and the first of two wins", () => {
  const { value, params } = parameters('Multipart/Mixed; BOUNDARY="a;\\"b"; charset=utf-8; charset=x');
  assert.equal(value, "multipart/mixed");
  assert.deepEqual([...params], [["boundary", 'a;"b'], ["charset", "utf-8"]]);
});

test("hostile messages never throw and never take long", () => {
  const size = 256 * 1024;
  const fill = (s: string) => s.repeat(Math.ceil(size / s.length)).slice(0, size);
  let nested = part("text/plain", "deep");
  for (let i = 0; i < 2000; i++) nested = part(`multipart/mixed; boundary=b${i}`, `--b${i}\r\n${nested}`);
  const cases: Record<string, string> = {
    nested,
    "one boundary at every level": fill('Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n'),
    "many parts": part("multipart/mixed; boundary=b", fill("--b\r\n\r\n")),
    "dashes": part(`multipart/mixed; boundary="${"-".repeat(70)}"`, fill("-")),
    "boundaries that are longer": part("multipart/mixed; boundary=b", fill("\n--bb")),
    "empty boundary": part('multipart/mixed; boundary=""', fill("--\r\n")),
    "open comments": part("text/html", fill("<!--")),
    "open tags": part("text/html", fill("<a ")),
    "open styles": part("text/html", fill("<style>")),
    "tags only": part("text/html", fill("<p>")),
    ampersands: part("text/html", fill("&#x")),
    "big code points": part("text/html", fill("&#x110000;&#xd800;&#0;")),
    "broken base64": part("text/plain", fill("=A*"), "Content-Transfer-Encoding: base64\r\n"),
    "one base64 character": part("text/plain", "A", "Content-Transfer-Encoding: base64\r\n"),
    "broken quoted-printable": part("text/plain", fill("=  =G=\r"), "Content-Transfer-Encoding: quoted-printable\r\n"),
    "open quotes": `Content-Type: text/plain${fill(';a="')}\r\n\r\nx`,
    "escapes": `Content-Type: text/plain; a="${fill("\\")}\r\n\r\nx`,
    "one long field": `Subject: ${fill("x")}`,
    "references": `References: ${fill("<")}\r\n\r\nx`,
    "folds": `Subject: x${fill("\r\n ")}\r\n\r\nx`,
    "colons": fill(":"),
    "carriage returns": fill("\r"),
    "bytes that are not UTF-8": part("text/plain", `${"\xff".repeat(100_000)}a`),
    "bytes that are not UTF-8, in base64": part("text/plain", Buffer.from(`${"\xff".repeat(95_000)}a`, "latin1").toString("base64"), "Content-Transfer-Encoding: base64\r\n"),
  };
  for (const [name, raw] of Object.entries(cases)) {
    const start = performance.now();
    describe(latin1(raw).subarray(0, size));
    const took = performance.now() - start;
    assert.ok(took < 500, `${name}: ${Math.round(took)} ms`);
  }
});

test("random damage to a real shape never throws, and gives text that JSON and the app can hold", () => {
  const good = latin1(
    `From: Sam <sam@example.com>\r\nSubject: Hi\r\nReferences: <a@example.com>\r\nContent-Type: multipart/mixed; boundary="b"\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p>Caf=C3=A9 &amp;</p>\r\n--b\r\nContent-Type: text/plain; charset=utf-16\r\nContent-Transfer-Encoding: base64\r\n\r\nSGk=\r\n--b--\r\n`,
  );
  const noise = latin1("\0\r\n\t :;=\"\\<>&-b\xff\xc3\xe2");
  let seed = 42;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let round = 0; round < 5000; round++) {
    const bytes = [...good];
    for (let i = random(12); i >= 0; i--) {
      const at = random(bytes.length);
      if (random(3) === 0) bytes.splice(at, 1 + random(20));
      else bytes.splice(at, random(2), noise[random(noise.length)]);
    }
    const { headers, preview, threadIds } = describe(Uint8Array.from(bytes));
    assert.ok(headers.isWellFormed() && preview.isWellFormed());
    assert.ok(Array.from(preview).length <= 256);
    assert.doesNotMatch(headers, /\r\n\r\n|\r\n[ \t]*\r\n|[^\r]\n|\0/);
    for (const id of threadIds) assert.match(id, /^<[^<>\s]+>$/);
  }
});
