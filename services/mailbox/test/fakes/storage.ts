// The storage of a SQLite Durable Object over node:sqlite, with the limits that the real one has.

import { DatabaseSync } from "node:sqlite";

type Value = string | number | null;

/** The most bound parameters of one query in a Durable Object. */
const MAX_PARAMETERS = 100;

export class FakeStorage {
  db = new DatabaseSync(":memory:");
  alarm: number | null = null;
  #inTransaction = false;

  sql = {
    exec: (query: string, ...args: Value[]) => {
      if (/^\s*(BEGIN|COMMIT|ROLLBACK|SAVEPOINT)/i.test(query)) throw new Error("a Durable Object has transactionSync for this");
      if (args.length > MAX_PARAMETERS) throw new Error("too many SQL variables");
      if (args.length === 0 && /;\s*\S/.test(query)) {
        this.db.exec(query);
        return { toArray: () => [] };
      }
      const rows = this.db.prepare(query).all(...args).map((row) => ({ ...row }));
      return { toArray: () => rows };
    },
  };

  transactionSync<T>(work: () => T): T {
    if (this.#inTransaction) throw new Error("a transaction inside a transaction");
    this.#inTransaction = true;
    this.db.exec("BEGIN");
    try {
      const out = work();
      this.db.exec("COMMIT");
      return out;
    } catch (e) {
      this.db.exec("ROLLBACK");
      throw e;
    } finally {
      this.#inTransaction = false;
    }
  }

  /** Runs when the caller waits for the disk. */
  synced: () => void | Promise<void> = () => {};

  async sync(): Promise<void> {
    await this.synced();
  }

  async getAlarm(): Promise<number | null> {
    return this.alarm;
  }

  async setAlarm(at: number): Promise<void> {
    this.alarm = at;
  }
}
