// An R2 bucket in memory with the calls the service makes, and R2's rule that a stream needs a
// known length.

import { knownLength } from "./workers.ts";

type Op = "put" | "get" | "delete" | "list";

/** The most keys of one call. */
const KEYS = 1000;

export class FakeBucket {
  objects = new Map<string, Uint8Array>();
  /** Runs before each call: a test makes it throw, or does something else in the middle. */
  before: (op: Op, key: string) => void | Promise<void> = () => {};
  /** Runs after a write is done and before its caller hears of it. */
  written: (key: string) => void | Promise<void> = () => {};
  /** The largest range that a read asked for; null for a whole object. */
  reads: (number | null)[] = [];

  async put(key: string, value: ReadableStream<Uint8Array> | Uint8Array): Promise<{ size: number }> {
    await this.before("put", key);
    if (value instanceof ReadableStream && !knownLength.has(value)) {
      throw new TypeError("Provided readable stream must have a known length (request/response body or readable half of FixedLengthStream)");
    }
    const bytes = new Uint8Array(await new Response(value as BodyInit).arrayBuffer());
    this.objects.set(key, bytes);
    await this.written(key);
    return { size: bytes.length };
  }

  async get(key: string, options?: { range?: { offset: number; length: number } }) {
    await this.before("get", key);
    const whole = this.objects.get(key);
    if (!whole) return null;
    const range = options?.range;
    this.reads.push(range?.length ?? null);
    const bytes = range ? whole.slice(range.offset, range.offset + range.length) : whole;
    return { size: whole.length, body: new Blob([bytes as BlobPart]).stream(), arrayBuffer: async () => bytes.slice().buffer };
  }

  async list({ prefix = "", limit = KEYS, cursor = "" }: { prefix?: string; limit?: number; cursor?: string } = {}) {
    await this.before("list", cursor);
    const keys = [...this.objects.keys()].sort().filter((key) => key.startsWith(prefix) && key > cursor);
    const page = keys.slice(0, Math.min(limit, KEYS));
    const objects = page.map((key) => ({ key }));
    return page.length < keys.length ? { objects, truncated: true, cursor: page.at(-1) } : { objects, truncated: false };
  }

  async delete(keys: string | string[]): Promise<void> {
    if (keys.length > KEYS && Array.isArray(keys)) throw new Error("delete: too many keys");
    for (const key of [keys].flat()) {
      await this.before("delete", key);
      this.objects.delete(key);
    }
  }
}
