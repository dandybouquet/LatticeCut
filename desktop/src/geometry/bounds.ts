import { apply, type Matrix, type Vec } from "./matrix";

/** Axis-aligned bounds in inches. */
export interface Bounds {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

export function width(b: Bounds): number {
  return b.maxX - b.minX;
}

export function height(b: Bounds): number {
  return b.maxY - b.minY;
}

export function center(b: Bounds): Vec {
  return { x: (b.minX + b.maxX) / 2, y: (b.minY + b.maxY) / 2 };
}

export function union(list: Iterable<Bounds | null>): Bounds | null {
  let out: Bounds | null = null;
  for (const b of list) {
    if (!b) continue;
    out = out
      ? {
          minX: Math.min(out.minX, b.minX),
          minY: Math.min(out.minY, b.minY),
          maxX: Math.max(out.maxX, b.maxX),
          maxY: Math.max(out.maxY, b.maxY),
        }
      : { ...b };
  }
  return out;
}

export function intersects(a: Bounds, b: Bounds): boolean {
  return a.minX <= b.maxX && b.minX <= a.maxX && a.minY <= b.maxY && b.minY <= a.maxY;
}

/** Bounds of `points` after transforming them by `m`. */
export function transformedBounds(polylines: readonly (readonly Vec[])[], m: Matrix): Bounds | null {
  let out: Bounds | null = null;
  for (const line of polylines) {
    for (const p of line) {
      const q = apply(m, p);
      if (!out) out = { minX: q.x, minY: q.y, maxX: q.x, maxY: q.y };
      else {
        out.minX = Math.min(out.minX, q.x);
        out.minY = Math.min(out.minY, q.y);
        out.maxX = Math.max(out.maxX, q.x);
        out.maxY = Math.max(out.maxY, q.y);
      }
    }
  }
  return out;
}

export function fromCorners(a: Vec, b: Vec): Bounds {
  return {
    minX: Math.min(a.x, b.x),
    minY: Math.min(a.y, b.y),
    maxX: Math.max(a.x, b.x),
    maxY: Math.max(a.y, b.y),
  };
}
