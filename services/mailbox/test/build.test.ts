import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { appendFileSync, cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SERVICE = join(import.meta.dirname, "..");

/** Builds a copy of the service in which index.ts has one more line. */
function build(line: string): { status: number | null; stderr: string } {
  const root = mkdtempSync(join(tmpdir(), "mailbox-build-"));
  try {
    const copy = join(root, "services", "mailbox");
    for (const part of ["src", "build.ts", "wrangler.jsonc"]) cpSync(join(SERVICE, part), join(copy, part), { recursive: true });
    mkdirSync(join(copy, "shared"));
    writeFileSync(join(copy, "shared", "http.ts"), "export const X = 1;\n");
    writeFileSync(join(copy, "src", "plain.js"), "export const X = 1;\n");
    appendFileSync(join(copy, "src", "index.ts"), `\n${line}\n`);
    return spawnSync(process.execPath, [join(copy, "build.ts")], { encoding: "utf8" });
  } finally {
    rmSync(root, { recursive: true });
  }
}

test("a Worker without one of its modules is not built", () => {
  assert.equal(build("").status, 0);
  assert.equal(build('export { VERSION as X } from "./version.ts";').status, 0);
  for (const wanted of ["../shared/http.ts", "./plain.js", "./gone.ts", "node:fs"]) {
    for (const line of [`import * as x from "${wanted}";`, `import '${wanted}';`, `export const x = () => import("${wanted}");`]) {
      const { status, stderr } = build(line);
      assert.equal(status, 1, line);
      assert.ok(stderr.includes(`index.ts imports "${wanted}"`), stderr);
    }
  }
});
