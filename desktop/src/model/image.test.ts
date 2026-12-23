import { describe, expect, it } from "vitest";
import { DEFAULT_PPI, imageDensity, imagePrintPiece, imageSize, sniffImageType } from "./image";

/** Bytes from a mix of numbers and ASCII strings. */
function bytes(...parts: (number | string | Uint8Array)[]): Uint8Array {
  const out: number[] = [];
  for (const p of parts) {
    if (typeof p === "number") out.push(p);
    else if (typeof p === "string") for (const c of p) out.push(c.charCodeAt(0));
    else out.push(...p);
  }
  return Uint8Array.from(out);
}
const be32 = (v: number) => [(v >>> 24) & 255, (v >>> 16) & 255, (v >>> 8) & 255, v & 255];
const le32 = (v: number) => [v & 255, (v >>> 8) & 255, (v >>> 16) & 255, (v >>> 24) & 255];
const be16 = (v: number) => [(v >>> 8) & 255, v & 255];
const le16 = (v: number) => [v & 255, (v >>> 8) & 255];

const PNG_SIG = [0x89, "PNG", 0x0d, 0x0a, 0x1a, 0x0a] as const;
const chunk = (type: string, data: number[]) => bytes(...be32(data.length), type, ...data, 0, 0, 0, 0);
const ihdr = chunk("IHDR", [...be32(10), ...be32(10), 8, 6, 0, 0, 0]);

function png(phys?: { x: number; y: number; unit: number }): Uint8Array {
  const p = phys ? chunk("pHYs", [...be32(phys.x), ...be32(phys.y), phys.unit]) : bytes();
  return bytes(...PNG_SIG, ihdr, p, chunk("IDAT", [0]), chunk("IEND", []));
}

/** A TIFF block with X/YResolution and ResolutionUnit, in either byte order. */
function tiff(x: number, y: number, unit: number, le: boolean): Uint8Array {
  const u16 = le ? le16 : be16;
  const u32 = le ? le32 : be32;
  // Header (8) + IFD count (2) + 3 entries (36) + next IFD (4) = 50; rationals follow.
  const entry = (tag: number, type: number, value: number[]) => [...u16(tag), ...u16(type), ...u32(1), ...value];
  return bytes(
    le ? "II" : "MM",
    ...u16(42),
    ...u32(8),
    ...u16(3),
    ...entry(0x011a, 5, u32(50)),
    ...entry(0x011b, 5, u32(58)),
    ...entry(0x0128, 3, [...u16(unit), 0, 0]),
    ...u32(0),
    ...u32(x),
    ...u32(1),
    ...u32(y),
    ...u32(1),
  );
}

const segment = (marker: number, body: Uint8Array) => bytes(0xff, marker, ...be16(body.length + 2), body);
const jfif = (units: number, x: number, y: number) =>
  segment(0xe0, bytes("JFIF", 0, 1, 2, units, ...be16(x), ...be16(y), 0, 0));
const exif = (t: Uint8Array) => segment(0xe1, bytes("Exif", 0, 0, t));
const jpeg = (...segments: Uint8Array[]) => bytes(0xff, 0xd8, ...segments, 0xff, 0xda, 0, 2, 0xff, 0xd9);

describe("image resolution metadata", () => {
  it("recognizes supported formats", () => {
    expect(sniffImageType(png())).toBe("image/png");
    expect(sniffImageType(jpeg())).toBe("image/jpeg");
    expect(sniffImageType(bytes("GIF89a"))).toBe("image/gif");
    expect(sniffImageType(bytes("RIFF", ...le32(4), "WEBP"))).toBe("image/webp");
    expect(sniffImageType(bytes("BM"))).toBe("image/bmp");
    expect(sniffImageType(bytes("<svg"))).toBeNull();
  });

  it("reads PNG pixels per meter", () => {
    // 11811 px/m is 300 dpi (299.9994).
    const d = imageDensity(png({ x: 11811, y: 5906, unit: 1 }))!;
    expect(d.x).toBeCloseTo(300, 2);
    expect(d.y).toBeCloseTo(150, 1);
  });

  it("ignores a PNG aspect ratio without a unit, and a PNG without pHYs", () => {
    expect(imageDensity(png({ x: 1, y: 1, unit: 0 }))).toBeNull();
    expect(imageDensity(png())).toBeNull();
  });

  it("reads JPEG JFIF density in dots per inch and per cm", () => {
    expect(imageDensity(jpeg(jfif(1, 300, 300)))).toEqual({ x: 300, y: 300 });
    const cm = imageDensity(jpeg(jfif(2, 100, 100)))!;
    expect(cm.x).toBeCloseTo(254);
  });

  it("falls back to Exif when JFIF only gives an aspect ratio", () => {
    expect(imageDensity(jpeg(jfif(0, 1, 1), exif(tiff(240, 240, 2, false))))).toEqual({ x: 240, y: 240 });
    expect(imageDensity(jpeg(exif(tiff(200, 100, 2, true))))).toEqual({ x: 200, y: 100 });
    expect(imageDensity(jpeg(exif(tiff(100, 100, 3, true))))!.x).toBeCloseTo(254);
    expect(imageDensity(jpeg(exif(tiff(72, 72, 1, true))))).toBeNull();
  });

  it("reads WebP Exif, with or without the Exif prefix", () => {
    const t = tiff(150, 150, 2, true);
    const webp = (body: Uint8Array) =>
      bytes("RIFF", ...le32(4 + 8 + body.length), "WEBP", "EXIF", ...le32(body.length), body);
    expect(imageDensity(webp(t))).toEqual({ x: 150, y: 150 });
    expect(imageDensity(webp(bytes("Exif", 0, 0, t)))).toEqual({ x: 150, y: 150 });
  });

  it("reads BMP pixels per meter", () => {
    const header = new Uint8Array(54);
    header.set(bytes("BM"), 0);
    header.set(le32(40), 14);
    header.set(le32(11811), 38);
    header.set(le32(11811), 42);
    expect(imageDensity(header)!.x).toBeCloseTo(300, 2);
  });

  it("has no density for GIFs or truncated files", () => {
    expect(imageDensity(bytes("GIF89a", 1, 0, 1, 0))).toBeNull();
    expect(imageDensity(png({ x: 11811, y: 11811, unit: 1 }).subarray(0, 40))).toBeNull();
    expect(imageDensity(jpeg(jfif(1, 300, 300)).subarray(0, 8))).toBeNull();
  });
});

describe("image print pieces", () => {
  it("sizes images from their density, else at CSS pixels", () => {
    expect(imageSize({ width: 1200, height: 1800 }, { x: 300, y: 300 })).toEqual({ width: 4, height: 6 });
    expect(imageSize({ width: 192, height: 96 }, null)).toEqual({ width: 192 / DEFAULT_PPI, height: 1 });
  });

  it("makes a rectangular print piece holding the whole picture", () => {
    const p = imagePrintPiece("Photo", "data:image/png;base64,AA==", { width: 4, height: 6 }, { x: 2, y: 3 });
    expect(p.action).toBe("print");
    expect(p.path).toBe("M0 0 L4 0 L4 6 L0 6 Z");
    expect(p.canvas_transform).toMatchObject({ x: 2, y: 3, rotation: 0, scale_x: 1, scale_y: 1 });
    expect(p.image).toEqual({ href: "data:image/png;base64,AA==", width: 4, height: 6, matrix: [1, 0, 0, 1, 0, 0] });
  });
});
