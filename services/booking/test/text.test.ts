import { test } from "node:test";
import assert from "node:assert/strict";
import { cell, csv } from "../src/csv.ts";
import { escapeHtml, scriptJson } from "../src/html.ts";

test("CSV cells: quoting and formula injection", () => {
  assert.equal(cell("plain"), "plain");
  assert.equal(cell('a,"b"'), '"a,""b"""');
  for (const s of ["=1+1", "+1", "-1", "@SUM(A1)", "\tx"]) assert.equal(cell(s)[0] === '"' ? cell(s)[1] : cell(s)[0], "'");
  assert.equal(csv([["a", "b"], ["1", "2"]]), "a,b\r\n1,2\r\n");
});

test("inline JSON cannot end the script element", () => {
  const out = scriptJson({ x: "</script><!-- \u2028 & >" });
  assert.ok(!/[<>&\u2028]/.test(out));
  assert.deepEqual(JSON.parse(out), { x: "</script><!-- \u2028 & >" });
  assert.equal(escapeHtml(`<a href="x">'&`), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;");
});
