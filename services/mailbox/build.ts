// Makes the built Worker that the app carries (crates/cloudflare/data/mailbox-worker.json): each
// module of src/ with its types taken out, and what a deploy needs to know from wrangler.jsonc.
//
//   node services/mailbox/build.ts           # writes the file
//   node services/mailbox/build.ts --check   # fails when the file is not what src/ gives (tools/ci.py)
//
// Not a bundle: a Worker can have several modules, so each keeps its name and its imports. Each
// character of a type becomes a blank, so a line and a column are the same as in src/.

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { dirname, join, posix, relative } from "node:path";
import { VERSION } from "./src/version.ts";

const SRC = join(import.meta.dirname, "src");
const OUT = join(import.meta.dirname, "../../crates/cloudflare/data/mailbox-worker.json");

/** The settings without their comments. A string can hold `//`, so strings match first. */
function settings() {
  const text = readFileSync(join(import.meta.dirname, "wrangler.jsonc"), "utf8");
  return JSON.parse(text.replace(/("(?:\\.|[^"\\])*")|\/\/.*|\/\*[^]*?\*\//g, "$1"));
}

/** A module's name in the Worker, with `/` on each system. */
const named = (path: string) => relative(SRC, path).replaceAll("\\", "/");

/**
 * The module without its types. Node's versions put different blanks for a character that is not
 * ASCII, so each blank that the source does not have becomes a space: the file must be the same
 * from each of them.
 */
function stripped(path: string): string {
  const source = readFileSync(path, "utf8");
  return stripTypeScriptTypes(source).replace(/[^\S\r\n]/g, (blank, at) => (blank === source[at] ? blank : " "));
}

/** The name in an import or a re-export, or in a call of import(). */
const IMPORT = /^\s*(?:(?:import|export)\s[\w$\s{},*]*\bfrom|import)\s*["']([^"'\n]+)["']|\bimport\s*\(\s*["']([^"'\n]+)["']/gm;

/**
 * Each import must be a module of the file or one of Cloudflare's own: the runtime refuses a
 * Worker with another one, and the tests run the sources, so they do not see it.
 */
function checkImports(modules: { name: string; text: string }[]): void {
  const names = new Set(modules.map((module) => module.name));
  for (const { name, text } of modules) {
    for (const [, named, called] of text.matchAll(IMPORT)) {
      const wanted = named ?? called;
      const found = wanted.startsWith(".") ? names.has(posix.join(posix.dirname(name), wanted)) : wanted.startsWith("cloudflare:");
      if (!found) {
        console.error(`${name} imports "${wanted}", which the built Worker does not have: it has only the .ts files of src/.`);
        process.exit(1);
      }
    }
  }
}

function built(): string {
  const { main, compatibility_date, migrations } = settings();
  const modules = readdirSync(SRC, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".ts"))
    .map((path) => ({ name: named(join(SRC, path)), text: stripped(join(SRC, path)) }))
    .sort((a, b) => (a.name < b.name ? -1 : 1));
  checkImports(modules);
  const worker = { version: VERSION, main_module: named(join(import.meta.dirname, main)), compatibility_date, migrations, modules };
  return `${JSON.stringify(worker, null, 1)}\n`;
}

const now = built();
if (process.argv[2] !== "--check") {
  mkdirSync(dirname(OUT), { recursive: true });
  writeFileSync(OUT, now);
} else {
  let committed = "";
  try {
    committed = readFileSync(OUT, "utf8");
  } catch {
    // No file is an old file.
  }
  if (committed !== now) {
    console.error("The built Worker is old: run `node services/mailbox/build.ts` and commit crates/cloudflare/data/mailbox-worker.json.");
    process.exit(1);
  }
}
