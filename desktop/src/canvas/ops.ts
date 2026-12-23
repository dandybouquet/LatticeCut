import { type Bounds, center, height, union, width } from "../geometry/bounds";
import { type Matrix, rotation, scaling, translation } from "../geometry/matrix";

export type AlignMode = "left" | "hcenter" | "right" | "top" | "vcenter" | "bottom";

/** A world-space change for one item. */
export type Delta = [id: string, delta: Matrix];

/** Looks up an item's world bounds. */
export type BoundsOf = (id: string) => Bounds | null;

export function selectionBounds(bounds: BoundsOf, ids: string[]): Bounds | null {
  return union(ids.map(bounds));
}

/** Moves each item to line up with the selection's bounds. Needs two or more items. */
export function alignDeltas(bounds: BoundsOf, ids: string[], mode: AlignMode): Delta[] {
  const all = selectionBounds(bounds, ids);
  if (!all || ids.length < 2) return [];
  const out: Delta[] = [];
  for (const id of ids) {
    const b = bounds(id);
    if (!b) continue;
    let dx = 0;
    let dy = 0;
    switch (mode) {
      case "left":
        dx = all.minX - b.minX;
        break;
      case "hcenter":
        dx = center(all).x - center(b).x;
        break;
      case "right":
        dx = all.maxX - b.maxX;
        break;
      case "top":
        dy = all.minY - b.minY;
        break;
      case "vcenter":
        dy = center(all).y - center(b).y;
        break;
      case "bottom":
        dy = all.maxY - b.maxY;
        break;
    }
    if (dx || dy) out.push([id, translation(dx, dy)]);
  }
  return out;
}

/**
 * Spaces items so the gaps between them are equal, keeping the first and
 * last (by position) in place. Needs three or more items.
 */
export function distributeDeltas(bounds: BoundsOf, ids: string[], axis: "x" | "y"): Delta[] {
  const items = ids
    .map((id) => ({ id, b: bounds(id) }))
    .filter((i): i is { id: string; b: Bounds } => !!i.b)
    .sort((p, q) => (axis === "x" ? p.b.minX - q.b.minX : p.b.minY - q.b.minY));
  if (items.length < 3) return [];
  const size = (b: Bounds) => (axis === "x" ? width(b) : height(b));
  const start = (b: Bounds) => (axis === "x" ? b.minX : b.minY);
  const first = items[0].b;
  const last = items[items.length - 1].b;
  const span = start(last) + size(last) - start(first);
  const gap = (span - items.reduce((s, i) => s + size(i.b), 0)) / (items.length - 1);
  const out: Delta[] = [];
  let cursor = start(first);
  for (const { id, b } of items) {
    const shift = cursor - start(b);
    if (Math.abs(shift) > 1e-12) out.push([id, axis === "x" ? translation(shift, 0) : translation(0, shift)]);
    cursor += size(b) + gap;
  }
  return out;
}

/** Mirrors the selection about its center. */
export function flipDelta(bounds: Bounds, axis: "horizontal" | "vertical"): Matrix {
  return axis === "horizontal" ? scaling(-1, 1, center(bounds)) : scaling(1, -1, center(bounds));
}

/** Rotates the selection about its center. */
export function rotateDelta(bounds: Bounds, degrees: number): Matrix {
  return rotation(degrees, center(bounds));
}

/** The same delta for every item. */
export function uniform(ids: string[], delta: Matrix): Delta[] {
  return ids.map((id) => [id, delta]);
}
