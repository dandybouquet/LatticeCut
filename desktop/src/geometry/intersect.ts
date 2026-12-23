import { type Bounds, intersects, transformedBounds } from "./bounds";
import { apply, type Matrix, type Vec } from "./matrix";

/** Whether the segment a–b touches `r` (Liang–Barsky clipping). */
function segmentHitsRect(a: Vec, b: Vec, r: Bounds): boolean {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  let t0 = 0;
  let t1 = 1;
  const edges: [number, number][] = [
    [-dx, a.x - r.minX],
    [dx, r.maxX - a.x],
    [-dy, a.y - r.minY],
    [dy, r.maxY - a.y],
  ];
  for (const [p, q] of edges) {
    if (p === 0) {
      if (q < 0) return false;
      continue;
    }
    const t = q / p;
    if (p < 0) t0 = Math.max(t0, t);
    else t1 = Math.min(t1, t);
    if (t0 > t1) return false;
  }
  return true;
}

/** Nonzero winding around `p` of the polylines, each closed back to its start (as SVG fills them). */
function winding(lines: readonly Vec[][], p: Vec): number {
  let w = 0;
  for (const line of lines) {
    for (let i = 0; i < line.length; i++) {
      const a = line[i];
      const b = line[(i + 1) % line.length];
      const side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
      if (a.y <= p.y) {
        if (b.y > p.y && side > 0) w++;
      } else if (b.y <= p.y && side < 0) w--;
    }
  }
  return w;
}

/**
 * Whether the shape `polylines`, transformed by `m`, touches the rectangle
 * `rect`: an outline crosses or lies in it, or the rectangle lies inside the
 * shape's filled area (nonzero, subpaths closed as SVG fills them), matching
 * what a click hits.
 */
export function shapeHitsRect(polylines: readonly (readonly Vec[])[], m: Matrix, rect: Bounds): boolean {
  const b = transformedBounds(polylines, m);
  if (!b || !intersects(b, rect)) return false;
  // Shape entirely inside the box.
  if (b.minX >= rect.minX && b.maxX <= rect.maxX && b.minY >= rect.minY && b.maxY <= rect.maxY) return true;

  const lines = polylines.map((line) => line.map((p) => apply(m, p)));
  for (const line of lines) {
    // Every edge of the filled area, including the closing one.
    for (let i = 0; i < line.length; i++)
      if (segmentHitsRect(line[i], line[(i + 1) % line.length], rect)) return true;
  }
  // No edge touches the box: it is either wholly inside the filled area or outside.
  return winding(lines, { x: rect.minX, y: rect.minY }) !== 0;
}
