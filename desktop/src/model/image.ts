import type { Size } from "../generated/Size";
import type { Vec } from "../geometry/matrix";
import { newId } from "./project";
import type { PieceNode } from "./tree";

/**
 * Raster images dropped into the app become print pieces: a rectangle the
 * size of the picture, with the picture in it. The size comes from the
 * file's own resolution metadata, so a 300 dpi scan of a 4 × 6 in photo
 * comes in at 4 × 6 in.
 */

/** Pixels per inch for images that don't say: CSS pixels, as SVG import uses. */
export const DEFAULT_PPI = 96;

/** Image formats the webview can show, by MIME type. */
export type ImageType = "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp";

/** Pixels per inch along each axis. */
export interface Density {
  x: number;
  y: number;
}

const INCH_PER_METER = 0.0254;
const CM_PER_INCH = 2.54;

const ascii = (b: Uint8Array, at: number, len: number) => String.fromCharCode(...b.subarray(at, at + len));

/** The image format from the file's first bytes, or null if not a supported image. */
export function sniffImageType(b: Uint8Array): ImageType | null {
  if (b.length >= 8 && b[0] === 0x89 && ascii(b, 1, 3) === "PNG") return "image/png";
  if (b.length >= 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return "image/jpeg";
  if (b.length >= 6 && ascii(b, 0, 4) === "GIF8") return "image/gif";
  if (b.length >= 12 && ascii(b, 0, 4) === "RIFF" && ascii(b, 8, 4) === "WEBP") return "image/webp";
  if (b.length >= 2 && ascii(b, 0, 2) === "BM") return "image/bmp";
  return null;
}

/** A density, if both axes are usable. */
function density(x: number, y: number): Density | null {
  return Number.isFinite(x) && Number.isFinite(y) && x >= 1 && y >= 1 ? { x, y } : null;
}

/** PNG `pHYs` chunk: pixels per meter (unit 1), or just an aspect ratio (unit 0). */
function pngDensity(b: Uint8Array, v: DataView): Density | null {
  let at = 8;
  while (at + 8 <= b.length) {
    const len = v.getUint32(at);
    const type = ascii(b, at + 4, 4);
    if (type === "pHYs" && len >= 9 && at + 17 <= b.length) {
      if (b[at + 16] !== 1) return null;
      return density(v.getUint32(at + 8) * INCH_PER_METER, v.getUint32(at + 12) * INCH_PER_METER);
    }
    if (type === "IDAT" || type === "IEND") return null;
    at += 12 + len;
  }
  return null;
}

/**
 * `XResolution`, `YResolution` and `ResolutionUnit` from a TIFF structure
 * (an Exif block) starting at `start`.
 */
function tiffDensity(v: DataView, start: number, end: number): Density | null {
  if (start + 8 > end) return null;
  const order = v.getUint16(start);
  if (order !== 0x4949 && order !== 0x4d4d) return null;
  const le = order === 0x4949;
  const u16 = (at: number) => v.getUint16(at, le);
  const u32 = (at: number) => v.getUint32(at, le);
  const ifd = start + u32(start + 4);
  if (ifd + 2 > end) return null;
  const count = u16(ifd);
  let x = NaN;
  let y = NaN;
  let unit = 2;
  for (let i = 0; i < count; i++) {
    const e = ifd + 2 + i * 12;
    if (e + 12 > end) break;
    const tag = u16(e);
    const type = u16(e + 2);
    const rational = () => {
      const off = start + u32(e + 8);
      if (type !== 5 || off + 8 > end) return NaN;
      const den = u32(off + 4);
      return den ? u32(off) / den : NaN;
    };
    if (tag === 0x011a) x = rational();
    else if (tag === 0x011b) y = rational();
    else if (tag === 0x0128 && type === 3) unit = u16(e + 8);
  }
  if (unit === 3) return density(x * CM_PER_INCH, y * CM_PER_INCH);
  return unit === 2 ? density(x, y) : null;
}

/** JPEG: the JFIF header's density, else Exif's. */
function jpegDensity(b: Uint8Array, v: DataView): Density | null {
  let jfif: Density | null = null;
  let exif: Density | null = null;
  let at = 2;
  while (at + 4 <= b.length && b[at] === 0xff) {
    const marker = b[at + 1];
    // Standalone markers and fill bytes carry no length.
    if (marker === 0xff) {
      at += 1;
      continue;
    }
    if (marker === 0xd8 || (marker >= 0xd0 && marker <= 0xd7) || marker === 0x01) {
      at += 2;
      continue;
    }
    if (marker === 0xda || marker === 0xd9) break; // Image data: no more headers.
    const len = v.getUint16(at + 2);
    const body = at + 4;
    const end = Math.min(b.length, at + 2 + len);
    if (marker === 0xe0 && ascii(b, body, 5) === "JFIF\0" && body + 12 <= end) {
      const units = b[body + 7];
      const x = v.getUint16(body + 8);
      const y = v.getUint16(body + 10);
      if (units === 1) jfif = density(x, y);
      else if (units === 2) jfif = density(x * CM_PER_INCH, y * CM_PER_INCH);
    } else if (marker === 0xe1 && ascii(b, body, 6) === "Exif\0\0") {
      exif = tiffDensity(v, body + 6, end);
    }
    at += 2 + len;
  }
  return jfif ?? exif;
}

/** WebP: the Exif chunk's resolution. */
function webpDensity(b: Uint8Array, v: DataView): Density | null {
  let at = 12;
  while (at + 8 <= b.length) {
    const len = v.getUint32(at + 4, true);
    if (ascii(b, at, 4) === "EXIF") {
      const body = at + 8;
      // Some writers keep the JPEG-style "Exif\0\0" prefix.
      const tiff = ascii(b, body, 6) === "Exif\0\0" ? body + 6 : body;
      return tiffDensity(v, tiff, Math.min(b.length, body + len));
    }
    at += 8 + len + (len & 1);
  }
  return null;
}

/** BMP: the info header's pixels per meter. */
function bmpDensity(b: Uint8Array, v: DataView): Density | null {
  if (b.length < 46 || v.getUint32(14, true) < 40) return null;
  return density(v.getInt32(38, true) * INCH_PER_METER, v.getInt32(42, true) * INCH_PER_METER);
}

/**
 * The resolution an image file records, in pixels per inch, or null if it
 * records none (GIFs never do). Reads PNG `pHYs`, JPEG JFIF and Exif, WebP
 * Exif and BMP headers.
 */
export function imageDensity(bytes: Uint8Array): Density | null {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  try {
    switch (sniffImageType(bytes)) {
      case "image/png":
        return pngDensity(bytes, v);
      case "image/jpeg":
        return jpegDensity(bytes, v);
      case "image/webp":
        return webpDensity(bytes, v);
      case "image/bmp":
        return bmpDensity(bytes, v);
      default:
        return null;
    }
  } catch {
    // Truncated or malformed headers: no usable metadata.
    return null;
  }
}

/** An image's printed size in inches, from its pixel size and recorded density. */
export function imageSize(pixels: Size, dpi: Density | null): Size {
  const d = dpi ?? { x: DEFAULT_PPI, y: DEFAULT_PPI };
  const round = (v: number) => Math.round(v * 1e6) / 1e6;
  return { width: round(pixels.width / d.x), height: round(pixels.height / d.y) };
}

/**
 * A print piece showing a whole picture: its outline is the picture's box,
 * `size` inches, with its top-left corner at `at` on the canvas.
 */
export function imagePrintPiece(name: string, href: string, size: Size, at: Vec): PieceNode {
  const { width: w, height: h } = size;
  return {
    kind: "piece",
    id: newId(),
    name,
    path: `M0 0 L${w} 0 L${w} ${h} L0 ${h} Z`,
    color: "#000000",
    filled: false,
    action: "print",
    canvas_transform: { x: at.x, y: at.y, rotation: 0, scale_x: 1, scale_y: 1 },
    image: { href, width: w, height: h, matrix: [1, 0, 0, 1, 0, 0] },
  };
}
