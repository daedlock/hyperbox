// A D1 database in memory for unit tests: node:sqlite behind the part of the D1 API the service
// uses (prepare, bind, run, first, all, batch), with every migration applied.

import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

type Value = string | number | bigint | null | Uint8Array;

class Statement {
  db: DatabaseSync;
  sql: string;
  args: Value[] = [];
  constructor(db: DatabaseSync, sql: string) {
    this.db = db;
    this.sql = sql;
  }
  bind(...args: unknown[]): Statement {
    const s = new Statement(this.db, this.sql);
    s.args = args.map((a) => (a === undefined ? null : typeof a === "boolean" ? Number(a) : (a as Value)));
    return s;
  }
  async run() {
    const out = this.db.prepare(this.sql).run(...this.args);
    return { success: true, meta: { changes: Number(out.changes), last_row_id: Number(out.lastInsertRowid) }, results: [] };
  }
  async all<T>() {
    return { success: true, meta: {}, results: this.db.prepare(this.sql).all(...this.args) as T[] };
  }
  async first<T>(column?: string) {
    const row = this.db.prepare(this.sql).get(...this.args) as Record<string, unknown> | undefined;
    if (!row) return null;
    return (column ? row[column] : row) as T;
  }
}

export function fakeD1(): D1Database {
  const db = new DatabaseSync(":memory:");
  const dir = join(import.meta.dirname, "..", "..", "migrations");
  for (const f of readdirSync(dir).filter((f) => f.endsWith(".sql")).sort()) db.exec(readFileSync(join(dir, f), "utf8"));
  return {
    prepare: (sql: string) => new Statement(db, sql),
    async batch(stmts: Statement[]) {
      db.exec("BEGIN");
      try {
        const out = [];
        for (const s of stmts) out.push(await s.run());
        db.exec("COMMIT");
        return out;
      } catch (e) {
        db.exec("ROLLBACK");
        throw e;
      }
    },
  } as unknown as D1Database;
}
