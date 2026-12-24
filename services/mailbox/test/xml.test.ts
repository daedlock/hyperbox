import { test } from "node:test";
import assert from "node:assert/strict";
import { CALDAV, DAV, escaped, parse } from "../src/dav/xml.ts";
import type { Element } from "../src/dav/xml.ts";

const REQUEST = `<?xml version="1.0" encoding="utf-8"?>
<!-- a comment with <tags> & more -->
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><x:other xmlns:x="urn:x" x:a="1" a='2'/></d:prop>
  <c:filter><c:text-match collation="i;octet">a&amp;b &lt;c&gt; &#233;&#xE9;<![CDATA[<raw> & ]]></c:text-match></c:filter>
</c:calendar-query>`;

/** The names without prefixes, one element inside the other. */
const shape = (e: Element): string => `{${e.ns}}${e.local}${e.children.length > 0 ? `(${e.children.map(shape).join()})` : ""}`;

test("names have their namespaces, and text has its references and sections", () => {
  const root = parse(REQUEST)!;
  assert.equal(shape(root), `{${CALDAV}}calendar-query({DAV:}prop({DAV:}getetag,{urn:x}other),{${CALDAV}}filter({${CALDAV}}text-match))`);
  const [text] = root.children[1].children;
  assert.equal(text.text, "a&b <c> éé<raw> & ");
  assert.equal(text.attributes.get("collation"), "i;octet");
  assert.deepEqual([...root.children[0].children[1].attributes], [["a", "2"]], "an attribute with a prefix is another one");
});

test("a prefix means what the nearest element says, and only there", () => {
  assert.equal(shape(parse('<propfind xmlns="DAV:"><prop><a xmlns="urn:a"><b/></a><c/><n xmlns=""/></prop></propfind>')!), "{DAV:}propfind({DAV:}prop({urn:a}a({urn:a}b),{DAV:}c,{}n))");
  assert.equal(shape(parse('<x:a xmlns:x="DAV:"><x:b xmlns:x="urn:b"/><x:c/></x:a>')!), "{DAV:}a({urn:b}b,{DAV:}c)");
  assert.equal(shape(parse("<a/>")!), "{}a");
  assert.equal(parse('<a><b xmlns:x="DAV:"/><x:c/></a>'), null, "the prefix is not known any more");
});

test("text that is not such XML is refused", () => {
  for (const bad of [
    "", "text", "<a>", "</a>", "<a></b>", "<a/><b/>", "<a/>x", "<a b=1/>", '<a b="1" b="2"/>', '<a b="<"/>', "<a><b></a></b>", "< a/>", "<a", '<a b="1', "<x:a/>",
    "<a>&nbsp;</a>", "<a>&amp</a>", "<a>& b</a>", "<a>&#0;</a>", "<a>&#x110000;</a>", "<a>&#xD800;</a>", "<a>\0</a>", "<a>\ud800</a>", "<a><!-- </a>", "<a><![CDATA[</a>",
    '<!DOCTYPE a><a/>', '<!DOCTYPE a [<!ENTITY b "c">]><a>&b;</a>', '<!DOCTYPE a [<!ENTITY b SYSTEM "file:///etc/passwd">]><a>&b;</a>',
  ]) assert.equal(parse(bad), null, bad);
});

test("a request that is too deep or has too many elements is refused at once", () => {
  assert.ok(parse("<a>".repeat(32) + "</a>".repeat(32)));
  assert.equal(parse("<a>".repeat(33) + "</a>".repeat(33)), null);
  assert.ok(parse(`<a>${"<b/>".repeat(19_999)}</a>`));
  assert.equal(parse(`<a>${"<b/>".repeat(20_000)}</a>`), null);
  const long = 1024 * 1024;
  const names = Array.from({ length: 40 }, (_, i) => `xmlns:n${i}="urn:n"`).join(" ");
  assert.equal(parse(`<a ${names}/>`), null);
  for (const slow of ["<a>".repeat(long / 3), "<".repeat(long), `<a ${" ".repeat(long)}`, `<${"a".repeat(long)}`, `<a ${"b ".repeat(long / 2)}`, `<a>${"&".repeat(long)}`, `<a ${'b="" '.repeat(long / 5)}`, `<${"a:".repeat(long / 2)}`, "<!--".repeat(long / 4), `<a>${"]]>".repeat(long / 3)}`]) {
    const start = performance.now();
    assert.equal(parse(slow), null);
    assert.ok(performance.now() - start < 1000, slow.slice(0, 10));
  }
});

test("a broken request never throws", () => {
  let seed = 7;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  const pieces = ["<", ">", "/", "&", ";", '"', "'", "=", ":", "<![CDATA[", "]]>", "<!--", "-->", "<?", "xmlns", "&#", "\ud800", "é", "\0", " "];
  let read = 0;
  for (let i = 0; i < 30_000; i++) {
    let text = REQUEST;
    for (let k = random(3) + 1; k > 0; k--) {
      const at = random(text.length);
      text = [text.slice(0, at), text.slice(0, at) + text.slice(at + 1 + random(20)), text.slice(0, at) + pieces[random(pieces.length)] + text.slice(at)][random(3)];
    }
    const root = parse(text);
    if (root) read++;
  }
  assert.ok(read > 0 && read < 30_000, `${read} were read`);
});

test("text in an answer is text for each reader, with its line ends", () => {
  const text = 'a & b < c > "d" \r\n é';
  assert.equal(escaped(text), "a &amp; b &lt; c &gt; &quot;d&quot; &#13;\n é");
  assert.equal(parse(`<a b="${escaped(text)}">${escaped(text)}</a>`)!.text, text);
  assert.equal(parse(`<a xmlns:d="${DAV}">\r\n</a>`)!.text, "\n");
});
