import { imageSrc } from "../bridge";
import type { Action } from "../generated/Action";
import type { CutSettings } from "../generated/CutSettings";
import type { PdfItem } from "../generated/PdfItem";
import type { PdfPage } from "../generated/PdfPage";
import type { PieceImage } from "../generated/PieceImage";
import type { PrintOffsets } from "../generated/PrintOffsets";
import type { Size } from "../generated/Size";
import { type Bounds, center } from "../geometry/bounds";
import { IDENTITY, type Matrix, multiply, scaling, toSvg, type Vec } from "../geometry/matrix";
import { type MarkShapes, matAlignment, polygonsPath } from "./alignment";
import type { PlacedInstance } from "./layout";

/**
 * Print then cut. Print pieces go on the paper before it is cut:
 *
 * - `print_front` prints on the front only, `print_back` on the back only.
 * - `print` prints on both sides; on the back it is the front's mirror image,
 *   as if seen through the paper.
 *
 * The back is drawn as seen when the sheet is turned over left to right: the
 * paper is mirrored about its vertical center line. `print_back` art is
 * flipped back about its own center so it reads correctly from the back.
 */
export type Side = "front" | "back";

/** No printer offsets. */
export const NO_OFFSETS: PrintOffsets = { front: { x: 0, y: 0 }, back: { x: 0, y: 0 } };

export function isPrint(action: Action): boolean {
  return action === "print" || action === "print_front" || action === "print_back";
}

/** Whether a piece with `action` is printed on `side`. */
export function printsOn(action: Action, side: Side): boolean {
  if (action === "print") return true;
  return action === (side === "front" ? "print_front" : "print_back");
}

/** Mat coordinates to back-of-paper coordinates. */
export function backMirror(paperWidth: number): Matrix {
  return scaling(-1, 1, { x: paperWidth / 2, y: 0 });
}

/**
 * For `print_back` art on the back side: flips it about the center of its
 * instance (in mat coordinates) so that, once the back is mirrored, the art
 * reads correctly. Identity for anything else.
 */
export function backArtFlip(action: Action, bounds: Bounds | null): Matrix {
  if (action !== "print_back" || !bounds) return [1, 0, 0, 1, 0, 0];
  return scaling(-1, 1, { x: center(bounds).x, y: 0 });
}

/** One thing drawn on a printed page. */
export interface PrintItem {
  key: string;
  /** Outline in piece coordinates, drawn when there is no image. */
  path: string;
  /** Filled in `color`, else only outlined in it. */
  filled: boolean;
  color: string;
  image: PieceImage | null;
  /** Piece to page coordinates. */
  matrix: Matrix;
}

/** Scan alignment marks as print items, white tiles then black lines (front only). */
export function alignmentItems(marks: MarkShapes): PrintItem[] {
  const item = (key: string, path: string, color: string): PrintItem => ({
    key,
    path,
    filled: true,
    color,
    image: null,
    matrix: IDENTITY,
  });
  return [
    item("alignment/white", polygonsPath(marks.white), "#ffffff"),
    item("alignment/black", polygonsPath(marks.black), "#000000"),
  ];
}

/** What prints on one side of a mat's paper, bottom-most first. */
export function printItems(placed: PlacedInstance[], matId: string, side: Side, paper: Size): PrintItem[] {
  const out: PrintItem[] = [];
  for (const p of placed) {
    if (p.instance.mat_id !== matId) continue;
    for (const s of p.shapes) {
      if (!printsOn(s.piece.action, side)) continue;
      const matrix =
        side === "front"
          ? s.matrix
          : multiply(backMirror(paper.width), multiply(backArtFlip(s.piece.action, p.bounds), s.matrix));
      out.push({
        key: `${p.instance.id}/${s.piece.id}`,
        path: s.piece.path,
        filled: s.piece.filled,
        color: s.piece.color,
        image: s.piece.image,
        matrix,
      });
    }
  }
  // The first piece in the hierarchy draws on top.
  return out.reverse();
}

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");

/**
 * An id for clipping a piece's image to its outline, from the outline's
 * path data: the same outline always gets the same id, so repeats (copies,
 * both sides, thumbnails) in one document agree.
 */
export function outlineClipId(path: string): string {
  let h = 5381;
  for (let i = 0; i < path.length; i++) h = ((h * 33) ^ path.charCodeAt(i)) >>> 0;
  return `outline-clip-${h.toString(36)}-${path.length}`;
}

/** SVG markup for one item (shared by the preview and printed pages). Images are clipped to the piece's outline. */
export function itemSvg(item: PrintItem): string {
  const t = toSvg(item.matrix);
  if (item.image) {
    const im = item.image;
    const id = outlineClipId(item.path);
    return (
      `<clipPath id="${id}"><path d="${esc(item.path)}"/></clipPath>` +
      `<g transform="${t}" clip-path="url(#${id})"><image href="${esc(imageSrc(im.href))}" width="${im.width}" height="${im.height}" transform="matrix(${im.matrix.join(" ")})" preserveAspectRatio="none"/></g>`
    );
  }
  const fill = item.filled ? item.color : "none";
  return `<path d="${esc(item.path)}" transform="${t}" fill="${esc(fill)}" fill-rule="evenodd" stroke="${esc(item.color)}" stroke-width="0.01"/>`;
}

/**
 * SVG markup for an item's whole outline, without fill or picture, in a
 * line that keeps its width at any zoom (for previews, not printing). White
 * outlines are drawn grey so they show on the paper.
 */
export function itemOutlineSvg(item: PrintItem): string {
  const stroke = /^#f{3}(f{3})?$/i.test(item.color) ? "#a1a1aa" : item.color;
  return `<path d="${esc(item.path)}" transform="${toSvg(item.matrix)}" fill="none" fill-rule="evenodd" stroke="${esc(stroke)}" stroke-width="1" vector-effect="non-scaling-stroke"/>`;
}

/** The part of `paper` that prints: all but `margin` along each edge. */
export function printArea(paper: Size, margin: number): { x: number; y: number; width: number; height: number } {
  const m = Math.max(0, margin);
  return { x: m, y: m, width: Math.max(0, paper.width - 2 * m), height: Math.max(0, paper.height - 2 * m) };
}

/**
 * Page markup cropped to what prints (see {@link printArea}): an inner SVG
 * viewport of that size, so nothing reaching past it is drawn (or printed).
 * What is inside stays where it is.
 */
export function croppedSvg(paper: Size, margin: number, markup: string): string {
  const { x, y, width, height } = printArea(paper, margin);
  if (!width || !height) return "";
  return `<svg x="${x}" y="${y}" width="${width}" height="${height}" viewBox="${x} ${y} ${width} ${height}" overflow="hidden">${markup}</svg>`;
}

/**
 * A page as a standalone SVG at real size, its content moved by `shift` (page
 * inches), then cropped to the paper inset by `margin`.
 */
export function pageSvg(paper: Size, margin: number, items: PrintItem[], shift: Vec = { x: 0, y: 0 }): string {
  const { width: w, height: h } = paper;
  const body = items.map(itemSvg).join("");
  const content = shift.x || shift.y ? `<g transform="translate(${shift.x} ${shift.y})">${body}</g>` : body;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}in" height="${h}in" viewBox="0 0 ${w} ${h}">${croppedSvg(paper, margin, content)}</svg>`;
}

/** One sheet side to print: its items, and the printer offset to cancel. */
export interface PrintPage {
  side: Side;
  items: PrintItem[];
  /** Edge of the paper left unprinted, inches. */
  margin: number;
  /** This page's paper, when pages differ; the document's otherwise. */
  paper?: Size;
}

/** What prints on each side of one mat's paper: the front includes its scan alignment marks, on top. */
export function matPrint(
  placed: PlacedInstance[],
  matId: string,
  cs: CutSettings,
): { paper: Size; margin: number; front: PrintItem[]; back: PrintItem[] } {
  const paper = cs.paper_size;
  const front = printItems(placed, matId, "front", paper);
  const marks = matAlignment(cs);
  return {
    paper,
    margin: cs.print_margin,
    front: marks ? [...front, ...alignmentItems(marks)] : front,
    back: printItems(placed, matId, "back", paper),
  };
}

/**
 * The pages to print every mat, in mat order, skipping mats with nothing to
 * print. If any mat prints a back, every mat gets a back page (blank if it
 * has none) right after its front, so a double-sided print keeps each mat's
 * front and back on one sheet.
 */
export function allMatPages(mats: { name: string; print: ReturnType<typeof matPrint> }[]): PrintPage[] {
  const printing = mats.filter((m) => m.print.front.length || m.print.back.length);
  const duplex = printing.some((m) => m.print.back.length);
  return printing.flatMap(({ print }) => {
    const { paper, margin } = print;
    const front: PrintPage = { side: "front", items: print.front, margin, paper };
    return duplex ? [front, { side: "back", items: print.back, margin, paper }] : [front];
  });
}

/**
 * The shift to draw a side's page with, in page coordinates, so the print
 * lands where it should: the opposite of where the printer puts it. Offsets
 * are as seen from the front; the back page is drawn as seen from the back,
 * so its x is reversed.
 */
export function pageShift(side: Side, offsets: PrintOffsets): Vec {
  const o = side === "front" ? offsets.front : offsets.back;
  return { x: side === "front" ? o.x : -o.x, y: o.y };
}

/** `pages` to export as a PDF: what {@link printDocument} prints, for the backend to draw. */
export function pdfPages(paper: Size, pages: PrintPage[], offsets: PrintOffsets = NO_OFFSETS): PdfPage[] {
  return pages.map((p) => {
    const shift = pageShift(p.side, offsets);
    const items = p.items.map(({ path, filled, color, image, matrix }) => ({
      path,
      filled,
      color,
      image,
      matrix: [...multiply([1, 0, 0, 1, shift.x, shift.y], matrix)] as PdfItem["matrix"],
    }));
    return { size: p.paper ?? paper, margin: Math.max(0, p.margin), items };
  });
}

/**
 * An HTML document that prints `pages` at real size, one per sheet side,
 * shifted by `offsets`. Pages with a different paper size each get a named
 * `@page` of their own.
 */
export function printDocument(
  title: string,
  paper: Size,
  pages: PrintPage[],
  offsets: PrintOffsets = NO_OFFSETS,
): string {
  const key = (s: Size) => `${s.width}x${s.height}`;
  const sizes = [...new Map(pages.map((p) => p.paper ?? paper).map((s) => [key(s), s])).values()];
  const named = sizes.length > 1;
  const sizeClass = (s: Size) => `size${sizes.findIndex((x) => key(x) === key(s))}`;
  const body = pages
    .map((p) => {
      const pp = p.paper ?? paper;
      return `<div class="page${named ? ` ${sizeClass(pp)}` : ""}">${pageSvg(pp, p.margin, p.items, pageShift(p.side, offsets))}</div>`;
    })
    .join("");
  const sizeRules = named
    ? sizes
        .map(
          (s, i) => `@page size${i} { size: ${s.width}in ${s.height}in; margin: 0; }
.page.size${i} { page: size${i}; width: ${s.width}in; height: ${s.height}in; }`,
        )
        .join("\n")
    : `@page { size: ${paper.width}in ${paper.height}in; margin: 0; }
.page { width: ${paper.width}in; height: ${paper.height}in; }`;
  return `<!doctype html><html><head><meta charset="utf-8"><title>${esc(title)}</title><style>
${sizeRules}
html, body { margin: 0; padding: 0; }
.page { overflow: hidden; break-after: page; }
.page:last-child { break-after: auto; }
svg { display: block; }
</style></head><body>${body}</body></html>`;
}

/**
 * Gets every picture in a just-written {@link printDocument} ready to print:
 * resolves once each has loaded (or failed) and been painted. Pictures are
 * SVG `<image>` elements, which `document.images` leaves out and the
 * document's own load event doesn't wait for.
 *
 * Each is loaded through a 1px `<img>` behind the page in `host`, the
 * visible document, for WebKitGTK's sake:
 *
 * - An `<image>` that is already cached (the preview shows the same
 *   pictures) fires its load event while the document is written, before
 *   anything can listen for it.
 * - A picture that was never painted on screen prints blank.
 *
 * Returns a function that removes them; call it after printing.
 */
export async function paintImages(doc: Document, host: Document): Promise<() => void> {
  const hrefs = new Set([...doc.querySelectorAll("image")].map((im) => im.getAttribute("href") ?? ""));
  hrefs.delete("");
  if (!hrefs.size) return () => {};
  const box = host.createElement("div");
  box.setAttribute("aria-hidden", "true");
  box.style.cssText = "position:fixed;left:0;top:0;width:1px;height:1px;overflow:hidden;z-index:-1";
  const loads = [...hrefs].map(
    (href) =>
      new Promise<void>((resolve) => {
        const img = host.createElement("img");
        img.style.cssText = "position:absolute;left:0;top:0;width:1px;height:1px";
        img.addEventListener("load", () => resolve(), { once: true });
        img.addEventListener("error", () => resolve(), { once: true });
        img.src = href;
        box.append(img);
      }),
  );
  host.body.append(box);
  await Promise.all(loads);
  // The second frame starts once the first, with the pictures in it, is painted.
  await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
  return () => box.remove();
}
