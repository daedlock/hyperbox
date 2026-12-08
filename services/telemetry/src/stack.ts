// A crash's, a hang's or a panic's stack from the app (docs/adr/0026, crates/analytics/src/stack.rs):
// code addresses, the modules that hold them by build ID, the exported names of library frames,
// a panic's static text and the last events before it. cleanStack keeps only those fields, in
// their shapes; anything else in the object is dropped. errorTracking turns it into PostHog's
// $exception_list and $debug_images: PostHog names Hyperbox's own frames from the symbols that
// each release uploads.

export interface Frame { addr: string; image?: number; function?: string }
export interface Image { type: "elf" | "macho"; debug_id: string; code_id?: string; addr: string; size: number; vmaddr: string; file: string }
export interface Recent { event: string; ago_s: number }
export interface Stack {
  kind: "panic" | "signal" | "hang";
  thread: "gui" | "other";
  signal?: string;
  message?: string;
  frames: Frame[];
  images: Image[];
  recent: Recent[];
}

export const MAX_FRAMES = 64;
export const MAX_IMAGES = 32;
export const MAX_RECENT = 10;
const SIGNALS = ["SIGSEGV", "SIGBUS", "SIGILL", "SIGFPE", "SIGABRT", "SIGTRAP"];
/** The release binary: its frames are Hyperbox's own code. */
const APP_FILES = ["hyperbox"];

const ADDR = /^0x[0-9a-f]{1,16}$/;
const UUID = /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/;
const CODE_ID = /^[0-9a-f]{2,80}$/;
const FILE = /^[A-Za-z0-9._+-]{1,80}$/;
/** Printable ASCII on one line: a symbol name or a panic's static text. */
const TEXT = /^[ -~]{1,200}$/;
const CRUMB = /^app\.[a-z._]{1,56}$/;

const count = (v: unknown, max: number) => Number.isInteger(v) && (v as number) >= 0 && (v as number) <= max;
const obj = (v: unknown): Record<string, unknown> | undefined => (v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : undefined);
const text = (v: unknown, re: RegExp) => typeof v === "string" && re.test(v);

/** The stack with only its known fields, or undefined when it is not a stack the app sends. */
export function cleanStack(value: unknown): Stack | undefined {
  const v = obj(value);
  if (!v || !["panic", "signal", "hang"].includes(v.kind as string) || !["gui", "other"].includes(v.thread as string)) return undefined;
  if (!Array.isArray(v.frames) || !Array.isArray(v.images) || !Array.isArray(v.recent)) return undefined;
  if (v.frames.length < 1 || v.frames.length > MAX_FRAMES || v.images.length > MAX_IMAGES || v.recent.length > MAX_RECENT) return undefined;
  const images: Image[] = [];
  for (const raw of v.images) {
    const i = obj(raw);
    if (!i || !["elf", "macho"].includes(i.type as string) || !text(i.debug_id, UUID) || !text(i.addr, ADDR) || !text(i.vmaddr, ADDR) || !count(i.size, 2 ** 40) || !text(i.file, FILE)) return undefined;
    if (i.code_id !== undefined && !text(i.code_id, CODE_ID)) return undefined;
    images.push({ type: i.type as Image["type"], debug_id: i.debug_id as string, ...(i.code_id ? { code_id: i.code_id as string } : {}), addr: i.addr as string, size: i.size as number, vmaddr: i.vmaddr as string, file: i.file as string });
  }
  const frames: Frame[] = [];
  for (const raw of v.frames) {
    const f = obj(raw);
    if (!f || !text(f.addr, ADDR)) return undefined;
    if (f.image !== undefined && !(count(f.image, images.length - 1) && images.length > 0)) return undefined;
    if (f.function !== undefined && !text(f.function, TEXT)) return undefined;
    frames.push({ addr: f.addr as string, ...(f.image !== undefined ? { image: f.image as number } : {}), ...(f.function ? { function: f.function as string } : {}) });
  }
  const recent: Recent[] = [];
  for (const raw of v.recent) {
    const r = obj(raw);
    if (!r || !text(r.event, CRUMB) || !count(r.ago_s, 86400)) return undefined;
    recent.push({ event: r.event as string, ago_s: r.ago_s as number });
  }
  if (v.signal !== undefined && !SIGNALS.includes(v.signal as string)) return undefined;
  if (v.message !== undefined && !text(v.message, TEXT)) return undefined;
  return {
    kind: v.kind as Stack["kind"],
    thread: v.thread as Stack["thread"],
    ...(v.signal ? { signal: v.signal as string } : {}),
    ...(v.message ? { message: v.message as string } : {}),
    frames,
    images,
    recent,
  };
}

/**
 * PostHog's error tracking properties for a stack, with the thread and the events before it: the frames outermost first as raw native
 * frames (PostHog symbolicates the addresses against the uploaded symbols, and keeps a library
 * frame's exported name when it has none), and the modules as debug images.
 */
export function errorTracking(stack: Stack, type: string, value: string, handled: boolean, arch: unknown): Record<string, unknown> {
  const frames = [...stack.frames].reverse().map((f) => {
    const image = f.image === undefined ? undefined : stack.images[f.image];
    return {
      platform: "native",
      lang: "rust",
      instruction_addr: f.addr,
      ...(image ? { image_addr: image.addr } : {}),
      ...(f.function ? { function: f.function } : {}),
      in_app: image !== undefined && APP_FILES.includes(image.file),
      synthetic: false,
      client_resolved: f.function !== undefined,
    };
  });
  return {
    $exception_list: [{
      type,
      value,
      mechanism: { type: stack.kind === "signal" ? "signalhandler" : stack.kind, handled, synthetic: false },
      stacktrace: { type: "raw", frames },
    }],
    $debug_images: stack.images.map((i) => ({
      type: i.type,
      debug_id: i.debug_id,
      ...(i.code_id ? { code_id: i.code_id } : {}),
      image_addr: i.addr,
      image_size: i.size,
      image_vmaddr: i.vmaddr,
      code_file: i.file,
      ...(arch === "x86_64" || arch === "aarch64" ? { arch: arch === "aarch64" ? "arm64" : arch } : {}),
    })),
    thread: stack.thread,
    ...(stack.recent.length ? { recent_events: stack.recent } : {}),
  };
}
