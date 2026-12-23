import { describe, expect, it } from "vitest";
import type { Bounds } from "../geometry/bounds";
import { apply, type Matrix } from "../geometry/matrix";
import { alignDeltas, distributeDeltas, flipDelta } from "./ops";
import { snapMove } from "./snapping";

function geometry(boxes: Record<string, Bounds>) {
  return (id: string): Bounds | null => boxes[id] ?? null;
}

const box = (x: number, y: number, w = 1, h = 1): Bounds => ({ minX: x, minY: y, maxX: x + w, maxY: y + h });
const shift = (m: Matrix) => apply(m, { x: 0, y: 0 });

describe("align and distribute", () => {
  const g = geometry({ a: box(0, 0), b: box(3, 2, 2, 1), c: box(1, 5) });

  it("aligns to the selection edges and centers", () => {
    const left = Object.fromEntries(alignDeltas(g, ["a", "b", "c"], "left").map(([id, m]) => [id, shift(m)]));
    expect(left).toEqual({ b: { x: -3, y: 0 }, c: { x: -1, y: 0 } });
    const bottom = Object.fromEntries(alignDeltas(g, ["a", "b"], "bottom").map(([id, m]) => [id, shift(m)]));
    expect(bottom).toEqual({ a: { x: 0, y: 2 } });
    const mid = alignDeltas(g, ["a", "b"], "hcenter").map(([id, m]) => [id, shift(m).x]);
    expect(mid).toEqual([
      ["a", 2],
      ["b", -1.5],
    ]);
  });

  it("needs at least two nodes to align", () => {
    expect(alignDeltas(g, ["a"], "left")).toEqual([]);
  });

  it("equalizes gaps between the outer nodes", () => {
    // y: a 0..1, b 2..3, c 5..6 -> gaps 1 and 2 become 1.5 each.
    const d = distributeDeltas(g, ["c", "a", "b"], "y").map(([id, m]) => [id, shift(m).y]);
    expect(d).toEqual([["b", 0.5]]);
    expect(distributeDeltas(g, ["a", "b"], "x")).toEqual([]);
  });

  it("flips about the center", () => {
    const p = apply(flipDelta(box(0, 0, 4, 2), "horizontal"), { x: 1, y: 1 });
    expect(p).toEqual({ x: 3, y: 1 });
  });
});

describe("snapping", () => {
  const objects = [box(5, 5, 2, 2)];

  it("snaps edges and centers to other objects", () => {
    // Moving box(0,0) by 3.95 puts its right edge at 4.95, near 5.
    const r = snapMove(box(0, 0), 3.95, 0.3, { grid: null, objects, threshold: 0.1 });
    expect(r.dx).toBeCloseTo(4);
    expect(r.dy).toBeCloseTo(0.3);
    expect(r.guides).toEqual([{ axis: "x", value: 5 }]);

    const c = snapMove(box(0, 0), 5.47, 0, { grid: null, objects, threshold: 0.1 });
    expect(c.dx).toBeCloseTo(5.5); // center 6 lines up with center 6
  });

  it("snaps the top-left corner to the grid", () => {
    // Corner lands at (0.93, 1.22); nearest grid points are 1.0 and 1.25.
    const r = snapMove(box(0.1, 0.1), 0.83, 1.12, { grid: 0.25, objects: [], threshold: 0.1 });
    expect(r.dx).toBeCloseTo(0.9);
    expect(r.dy).toBeCloseTo(1.15);
    expect(r.guides).toEqual([]);
  });

  it("leaves moves outside the threshold alone", () => {
    const r = snapMove(box(0, 0), 2.4, 2.4, { grid: 1, objects, threshold: 0.05 });
    expect(r).toEqual({ dx: 2.4, dy: 2.4, guides: [] });
  });
});
