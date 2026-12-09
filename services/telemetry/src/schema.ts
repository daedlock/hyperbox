// The check of one batch from the app against schema.json (docs/adr/0026): an event or a property
// that the schema does not name, or a value of the wrong kind, is dropped. Nothing the app sends
// reaches PostHog without passing here.

import schema from "./schema.json" with { type: "json" };
import { cleanStack, type Stack } from "./stack.ts";

type Rule = string | string[];
type Props = Record<string, string | number | boolean | Stack>;

/** The value kinds that schema.json names. */
const KINDS: Record<string, (v: unknown) => boolean> = {
  bool: (v) => typeof v === "boolean",
  count: (v) => Number.isInteger(v) && (v as number) >= 0 && (v as number) <= 1e9,
  scale: (v) => typeof v === "number" && v >= 0.5 && v <= 8,
  version: (v) => typeof v === "string" && /^\d{1,4}\.\d{1,4}\.\d{1,4}(-[0-9A-Za-z.]{1,20})?$/.test(v),
  short: (v) => typeof v === "string" && /^[0-9A-Za-z._-]{1,32}$/.test(v),
  // A place in Hyperbox's own source, never a path on the person's computer.
  source_place: (v) => typeof v === "string" && /^[a-z0-9_/]{1,80}\.rs:\d{1,6}$/.test(v),
  qml_file: (v) => typeof v === "string" && /^[A-Za-z0-9_]{1,60}\.qml$/.test(v),
  // The name of one setting in schema.json's "settings".
  setting: (v) => typeof v === "string" && Object.hasOwn(schema.settings, v),
  // A crash's, a hang's or a panic's stack (stack.ts); pick keeps only its known fields.
  stack: (v) => cleanStack(v) !== undefined,
};

/** Each event's rules, with "$settings" turned into every setting's rule. */
const RULES: Record<string, Record<string, Rule>> = Object.fromEntries(
  Object.entries(schema.events as Record<string, Record<string, Rule | boolean>>).map(([name, rules]) => {
    const { $settings, ...own } = rules;
    return [name, { ...(own as Record<string, Rule>), ...($settings ? (schema.settings as Record<string, Rule>) : {}) }];
  }),
);

type Legacy = string | { by: string; to: Record<string, string> };

/** The current name of an event that 0.1.38 sent under its first name; undefined when none. */
export function current(event: string, props: unknown): string | undefined {
  const legacy = (schema.legacy as Record<string, Legacy>)[event];
  if (legacy === undefined) return event;
  if (typeof legacy === "string") return legacy;
  const by = (props as Record<string, unknown> | undefined)?.[legacy.by];
  return typeof by === "string" && Object.hasOwn(legacy.to, by) ? legacy.to[by] : undefined;
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
/** A run's ID: a UUID v7 (its start time first), as PostHog wants a session ID. */
const RUN = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
/** An event older than the app keeps it, or from the future, is dropped. */
const MAX_AGE_MS = 8 * 24 * 3600 * 1000;
const MAX_AHEAD_MS = 3600 * 1000;
export const MAX_EVENTS = 100;

export function allowed(rule: Rule, value: unknown): boolean {
  if (Array.isArray(rule)) return typeof value === "string" && rule.includes(value);
  const kind = KINDS[rule];
  if (!kind) throw new Error(`schema.json names an unknown kind: ${rule}`);
  return kind(value);
}

/** Only the named properties whose values pass. */
function pick(rules: Record<string, Rule>, given: unknown): Props {
  const out: Props = {};
  if (!given || typeof given !== "object") return out;
  for (const [name, value] of Object.entries(given)) {
    const rule = rules[name];
    if (rule === "stack") {
      const stack = cleanStack(value);
      if (stack) out[name] = stack;
    } else if (rule !== undefined && allowed(rule, value)) out[name] = value as Props[string];
  }
  return out;
}

export interface Checked {
  id: string;
  common: Props;
  events: { event: string; at: number; props: Props; run?: string }[];
}

/**
 * The properties of a 0.1.38 event under its current name: the path in its current words, and
 * the day's count of uses that 0.1.38 sent in place of one event per use.
 */
function fromLegacy(event: string, given: unknown): Props {
  const props = { ...(given as Record<string, unknown>) };
  const via = (schema.legacy_via as Record<string, string>)[props.via as string];
  if (via) props.via = via;
  const out = pick(RULES[event], props);
  if (!("count" in RULES[event]) && allowed("count", props.count)) out.count = props.count as number;
  return out;
}

/** The batch as it may go on, or null when it is not a batch from the app at all. */
export function check(body: unknown, now: number): Checked | null {
  if (!body || typeof body !== "object") return null;
  const b = body as { id?: unknown; common?: unknown; events?: unknown };
  if (typeof b.id !== "string" || !UUID.test(b.id) || !Array.isArray(b.events)) return null;
  const events: Checked["events"] = [];
  for (const e of b.events.slice(0, MAX_EVENTS)) {
    if (!e || typeof e !== "object") continue;
    const { event: given, at, props, run } = e as { event?: unknown; at?: unknown; props?: unknown; run?: unknown };
    const event = typeof given === "string" && !given.startsWith("$") ? current(given, props) : undefined;
    if (event === undefined || !Object.hasOwn(RULES, event)) continue;
    if (typeof at !== "number" || at < now - MAX_AGE_MS || at > now + MAX_AHEAD_MS) continue;
    events.push({
      event,
      at,
      props: event === given ? pick(RULES[event], props) : fromLegacy(event, props),
      // The run that made it (a UUID v7, one per start): PostHog's session.
      ...(typeof run === "string" && RUN.test(run) ? { run } : {}),
    });
  }
  return { id: b.id, common: pick(schema.common as Record<string, Rule>, b.common), events };
}
