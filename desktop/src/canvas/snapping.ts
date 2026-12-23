import { type Bounds, center } from "../geometry/bounds";

export interface SnapOptions {
  /** Grid spacing in inches, or null for no grid snapping. */
  grid: number | null;
  /** Bounds of other objects to snap to (edges and centers). */
  objects: Bounds[];
  /** Maximum snap distance in inches. */
  threshold: number;
}

/** A line the moved box snapped to, for drawing a guide. */
export interface SnapGuide {
  axis: "x" | "y";
  value: number;
}

export interface SnapResult {
  dx: number;
  dy: number;
  guides: SnapGuide[];
}

/** Best adjustment that moves one of `anchors` onto one of `targets`. */
function nearest(anchors: number[], targets: number[], threshold: number): { shift: number; value: number } | null {
  let best: { shift: number; value: number } | null = null;
  for (const a of anchors) {
    for (const t of targets) {
      const shift = t - a;
      if (Math.abs(shift) <= threshold && (!best || Math.abs(shift) < Math.abs(best.shift))) {
        best = { shift, value: t };
      }
    }
  }
  return best;
}

/**
 * Adjusts a move of `box` by (dx, dy) so its edges or center land on another
 * object's edges or center, or its top-left corner lands on the grid. Object
 * snapping wins over the grid when both are in range. Each axis snaps
 * independently.
 */
export function snapMove(box: Bounds, dx: number, dy: number, opts: SnapOptions): SnapResult {
  const moved = { minX: box.minX + dx, minY: box.minY + dy, maxX: box.maxX + dx, maxY: box.maxY + dy };
  const c = center(moved);
  const guides: SnapGuide[] = [];

  const axis = (anchors: number[], targets: number[], gridAnchor: number, name: "x" | "y"): number => {
    const obj = nearest(anchors, targets, opts.threshold);
    if (obj) {
      guides.push({ axis: name, value: obj.value });
      return obj.shift;
    }
    if (opts.grid) {
      const g = Math.round(gridAnchor / opts.grid) * opts.grid;
      if (Math.abs(g - gridAnchor) <= opts.threshold) return g - gridAnchor;
    }
    return 0;
  };

  const xs = opts.objects.flatMap((o) => [o.minX, (o.minX + o.maxX) / 2, o.maxX]);
  const ys = opts.objects.flatMap((o) => [o.minY, (o.minY + o.maxY) / 2, o.maxY]);
  const sx = axis([moved.minX, c.x, moved.maxX], xs, moved.minX, "x");
  const sy = axis([moved.minY, c.y, moved.maxY], ys, moved.minY, "y");
  return { dx: dx + sx, dy: dy + sy, guides };
}
