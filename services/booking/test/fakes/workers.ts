// Lets node load modules that import "cloudflare:workers" (the Durable Object base class). Import
// this before such a module, with a dynamic import, since static imports load first.

import { registerHooks } from "node:module";

registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "cloudflare:workers") return { url: "data:text/javascript,export class DurableObject {}", shortCircuit: true };
    return next(specifier, context);
  },
});
