// The parts of the Workers runtime that node does not have. Import this before a module of the
// service, with a dynamic import after it, since static imports load first (world.ts does it).

import { createHash } from "node:crypto";
import { registerHooks } from "node:module";

const MODULES: Record<string, string> = {
  "cloudflare:workers": "export class DurableObject { constructor(ctx, env) { this.ctx = ctx; this.env = env; } }",
  "cloudflare:email": "export class EmailMessage { constructor(from, to, raw) { Object.assign(this, { from, to, raw }); } }",
};

registerHooks({
  resolve(specifier, context, next) {
    if (Object.hasOwn(MODULES, specifier)) return { url: `data:text/javascript,${encodeURIComponent(MODULES[specifier])}`, shortCircuit: true };
    return next(specifier, context);
  },
});

/** The streams whose length the runtime knows: R2 takes no other. */
export const knownLength = new WeakSet<ReadableStream>();

class FixedLengthStream extends TransformStream<Uint8Array, Uint8Array> {
  constructor(length: number) {
    let seen = 0;
    super({
      transform(chunk, controller) {
        seen += chunk.length;
        if (seen > length) throw new TypeError("Attempt to write too many bytes through a FixedLengthStream.");
        controller.enqueue(chunk);
      },
      flush() {
        if (seen < length) throw new TypeError("FixedLengthStream did not see all expected bytes before close().");
      },
    });
    knownLength.add(this.readable);
  }
}

class DigestStream extends WritableStream<Uint8Array> {
  digest: Promise<ArrayBuffer>;
  constructor(algorithm: string) {
    if (algorithm !== "SHA-256") throw new TypeError("The fake knows SHA-256 only.");
    const hash = createHash("sha256");
    const { promise, resolve } = Promise.withResolvers<ArrayBuffer>();
    super({
      write: (chunk) => void hash.update(chunk),
      close: () => resolve(new Uint8Array(hash.digest()).buffer),
    });
    this.digest = promise;
  }
}

Object.assign(globalThis, { FixedLengthStream });
Object.assign(crypto, { DigestStream });
