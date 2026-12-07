// What an uploaded file is, read from its bytes: never from its name or the Content-Type the
// client sends. Only the three formats every mail program shows (PNG, JPEG, GIF) pass.

export type Format = { ext: "png" | "jpg" | "gif"; type: string; width: number; height: number };

/** The largest side an image may have: a signature logo or icon is small. */
export const MAX_SIDE = 2048;

export function sniff(b: Uint8Array): Format | null {
  if (b.length >= 24 && b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47 && b[4] === 0x0d && b[5] === 0x0a && b[6] === 0x1a && b[7] === 0x0a) {
    // The first chunk is IHDR: width and height, big-endian, at bytes 16 and 20.
    if (ascii(b, 12, 4) !== "IHDR") return null;
    return sized({ ext: "png", type: "image/png", width: u32(b, 16), height: u32(b, 20) });
  }
  if (b.length >= 10 && (ascii(b, 0, 6) === "GIF87a" || ascii(b, 0, 6) === "GIF89a")) {
    return sized({ ext: "gif", type: "image/gif", width: b[6] | (b[7] << 8), height: b[8] | (b[9] << 8) });
  }
  if (b.length >= 4 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return jpeg(b);
  return null;
}

// A JPEG's size is in its first start-of-frame segment (SOF0 to SOF15, but not DHT, JPG or DAC).
function jpeg(b: Uint8Array): Format | null {
  let i = 2;
  while (i + 9 < b.length) {
    if (b[i] !== 0xff) return null;
    const marker = b[i + 1];
    if (marker === 0xff) { i += 1; continue; }
    if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) { i += 2; continue; }
    const len = (b[i + 2] << 8) | b[i + 3];
    if (len < 2) return null;
    if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
      return sized({ ext: "jpg", type: "image/jpeg", height: (b[i + 5] << 8) | b[i + 6], width: (b[i + 7] << 8) | b[i + 8] });
    }
    i += 2 + len;
  }
  return null;
}

function sized(f: Format): Format | null {
  return f.width > 0 && f.height > 0 && f.width <= MAX_SIDE && f.height <= MAX_SIDE ? f : null;
}

function u32(b: Uint8Array, at: number): number {
  return ((b[at] << 24) | (b[at + 1] << 16) | (b[at + 2] << 8) | b[at + 3]) >>> 0;
}

function ascii(b: Uint8Array, at: number, n: number): string {
  return String.fromCharCode(...b.subarray(at, at + n));
}
