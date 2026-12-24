// The answers that are not a JMAP method's.

export function json(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store", ...headers },
  });
}

/** A request-level error (RFC 8620 §3.6.1, RFC 7807). `type` is the name after the JMAP prefix. */
export function problem(status: number, type: string, detail: string, extra: Record<string, unknown> = {}): Response {
  return json(status, { type: `urn:ietf:params:jmap:error:${type}`, status, detail, ...extra }, { "content-type": "application/problem+json" });
}

export function notFound(): Response {
  return json(404, { type: "about:blank", status: 404, detail: "There is nothing at this address." }, { "content-type": "application/problem+json" });
}

/** `Application/JSON; charset=utf-8` is `application/json`. */
export function mediaType(value: string | null): string {
  return value?.split(";")[0].trim().toLowerCase() ?? "";
}

/** The body, or null when it is longer than `limit`: it never holds more than that. */
export async function readBytes(req: Request, limit: number): Promise<Uint8Array<ArrayBuffer> | null> {
  if (Number(req.headers.get("content-length") ?? "0") > limit) return null;
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of (req.body ?? []) as AsyncIterable<Uint8Array>) {
    size += chunk.length;
    if (size > limit) return null;
    chunks.push(chunk);
  }
  const bytes = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.length;
  }
  return bytes;
}

export async function readText(req: Request, limit: number): Promise<string | null> {
  const bytes = await readBytes(req, limit);
  return bytes && new TextDecoder().decode(bytes);
}
