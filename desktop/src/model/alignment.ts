import type { Alignment } from "../generated/Alignment";
import type { CutSettings } from "../generated/CutSettings";
import type { Size } from "../generated/Size";
import type { Vec } from "../geometry/matrix";

/**
 * Print alignment marks, as `latticecut_core::alignment` lays them out: in each
 * paper corner a white tile 1.5 w square with its inner 0.5 w square cut
 * away, and on it a black L of thickness t, 0.5 w from the paper edges. The
 * other corners mirror the top-left one. The job's scans come from Rust;
 * this only draws and prints the marks.
 */

/** The marks as closed polygons in paper (= mat) inches: white tiles, then black lines. */
export interface MarkShapes {
  white: Vec[][];
  black: Vec[][];
}

const TILE = 1.5;
const LINE = 0.5;
const NOTCH = 1.0;
/** Top-left orientation triangle, in line thicknesses (see the Rust module). */
const GAP = 1.4;
const TRIANGLE_WIDTH = 1.5;
const TRIANGLE_REACH = 0.6;
const CORNERS: [boolean, boolean][] = [
  [false, false],
  [true, false],
  [true, true],
  [false, true],
];
const NAMES = ["Top left", "Top right", "Bottom right", "Bottom left"];

/** Why the marks can't be used on this paper, or null if they can (mirrors Rust's `alignment::check`). */
export function alignmentProblem(paper: Size, width: number, thickness: number): string | null {
  if (!(width > 0 && thickness > 0)) return "Alignment mark width and line thickness must be positive.";
  if (thickness >= width / 4)
    return `The alignment line must be thinner than a quarter of the mark width (${width / 4}").`;
  if (2 * TILE * width > Math.min(paper.width, paper.height))
    return `Alignment marks ${width}" wide don't fit on ${paper.width} × ${paper.height}" paper.`;
  return null;
}

/** The four marks' shapes. */
export function alignmentShapes(paper: Size, width: number, thickness: number): MarkShapes {
  const w = width;
  const t = thickness;
  const out: MarkShapes = { white: [], black: [] };
  const tile = TILE * w;
  const notch = NOTCH * w;
  const c = LINE * w;
  const h = t / 2;
  for (const [i, [fx, fy]] of CORNERS.entries()) {
    const at = (x: number, y: number): Vec => ({ x: fx ? paper.width - x : x, y: fy ? paper.height - y : y });
    const poly = (points: [number, number][]) => points.map(([x, y]) => at(x, y));
    out.white.push(
      poly([
        [0, 0],
        [tile, 0],
        [tile, notch],
        [notch, notch],
        [notch, tile],
        [0, tile],
      ]),
    );
    if (i === 0) {
      // Bars stopping short of the corner, and a triangle pointing at the top edge in the gap.
      const start = c + GAP * t;
      const half = (TRIANGLE_WIDTH * t) / 2;
      const reach = TRIANGLE_REACH * t;
      out.black.push(
        poly([
          [start, c - h],
          [tile, c - h],
          [tile, c + h],
          [start, c + h],
        ]),
      );
      out.black.push(
        poly([
          [c - h, start],
          [c + h, start],
          [c + h, tile],
          [c - h, tile],
        ]),
      );
      out.black.push(
        poly([
          [c, c - reach],
          [c + half, c + reach],
          [c - half, c + reach],
        ]),
      );
    } else {
      // One L, so overlapping bars can't leave a hole when filled even-odd.
      out.black.push(
        poly([
          [c - h, c - h],
          [tile, c - h],
          [tile, c + h],
          [c + h, c + h],
          [c + h, tile],
          [c - h, tile],
        ]),
      );
    }
  }
  return out;
}

/**
 * The scans that find the marks, for the browser preview's approximate job
 * (the desktop app gets them from Rust). Each pair crosses a bar from both
 * sides at w from the paper edges.
 */
export function alignmentScans(paper: Size, width: number): Alignment {
  const w = width;
  return {
    marks: CORNERS.map(([fx, fy], i) => {
      const at = (x: number, y: number) => ({ x: fx ? paper.width - x : x, y: fy ? paper.height - y : y });
      const line = (a: Vec, b: Vec) => ({ start: a, end: b });
      return {
        name: NAMES[i],
        expected: at(LINE * w, LINE * w),
        x_scans: [line(at(0.25 * w, w), at(0.75 * w, w)), line(at(0.75 * w, w), at(0.25 * w, w))],
        y_scans: [line(at(w, 0.25 * w), at(w, 0.75 * w)), line(at(w, 0.75 * w), at(w, 0.25 * w))],
      };
    }),
    offset: { x: 0, y: 0 },
  };
}

/** A mat's marks, if scan alignment is on and they fit. */
export function matAlignment(cs: CutSettings): MarkShapes | null {
  if (!cs.scan_alignment || alignmentProblem(cs.paper_size, cs.alignment_width, cs.alignment_thickness)) return null;
  return alignmentShapes(cs.paper_size, cs.alignment_width, cs.alignment_thickness);
}

/** SVG path data for closed polygons. */
export function polygonsPath(polygons: Vec[][]): string {
  return polygons.map((p) => `M${p.map((v) => `${v.x} ${v.y}`).join("L")}Z`).join("");
}
