import { describe, expect, it } from "vitest";
import type { Bounds } from "../geometry/bounds";
import {
  CELL,
  type PackItem,
  type PackOrientation,
  type Placement,
  type Poly,
  packNesting,
  packRows,
  polysBounds,
  rasterize,
} from "./nesting";

const AREA: Bounds = { minX: 0, minY: 0, maxX: 10, maxY: 10 };

const poly = (pts: [number, number][], closed = true): Poly => ({
  points: [...pts, ...(closed ? [pts[0]] : [])].map(([x, y]) => ({ x, y })),
  closed,
});
const rect = (w: number, h: number) =>
  poly([
    [0, 0],
    [w, 0],
    [w, h],
    [0, h],
  ]);
/** An L: a w×h box with a c×c notch cut from its top-right corner. */
const ell = (w: number, h: number, c = w / 2) =>
  poly([
    [0, 0],
    [w - c, 0],
    [w - c, c],
    [w, c],
    [w, h],
    [0, h],
  ]);
/** The L turned half a turn. */
const ell180 = (w: number, h: number, c = w / 2) =>
  poly([
    [w, h],
    [c, h],
    [c, h - c],
    [0, h - c],
    [0, 0],
    [w, 0],
  ]);

const item = (...orientations: Poly[][]): PackItem => ({
  orientations: orientations.map((polys, i) => ({ angle: i * 90, polys })),
});

/** Each placement's polygons moved onto the mat. */
function placedPolys(items: PackItem[], p: Placement): Poly[] {
  const o: PackOrientation = items[p.item].orientations[p.orientation];
  const b = polysBounds(o.polys)!;
  return o.polys.map((q) => ({
    closed: q.closed,
    points: q.points.map((v) => ({ x: v.x - b.minX + p.x, y: v.y - b.minY + p.y })),
  }));
}

/** Smallest distance between two sets of polygon outlines (edges sampled finely). */
function gap(a: Poly[], b: Poly[]): number {
  const sample = (ps: Poly[]) =>
    ps.flatMap((p) =>
      p.points.slice(1).flatMap((q, i) => {
        const s = p.points[i];
        const n = Math.max(1, Math.ceil(Math.hypot(q.x - s.x, q.y - s.y) / 0.01));
        return Array.from({ length: n + 1 }, (_, k) => ({
          x: s.x + ((q.x - s.x) * k) / n,
          y: s.y + ((q.y - s.y) * k) / n,
        }));
      }),
    );
  const sa = sample(a);
  const sb = sample(b);
  let best = Infinity;
  for (const p of sa) for (const q of sb) best = Math.min(best, Math.hypot(p.x - q.x, p.y - q.y));
  return best;
}

describe("rasterize", () => {
  it("fills a square and only its cells", () => {
    const grid = { cols: 4, rows: 4, cells: new Uint8Array(16) };
    rasterize(grid, [rect(4, 4)], true);
    expect([...grid.cells].every((c) => c === 1)).toBe(true);
    const big = { cols: 8, rows: 8, cells: new Uint8Array(64) };
    rasterize(big, [rect(3.5, 3.5)], false);
    expect([...big.cells].reduce((a, b) => a + b, 0)).toBe(16);
    expect(big.cells[4 * 8 + 4]).toBe(0);
  });

  it("marks every cell a diagonal line touches", () => {
    const grid = { cols: 4, rows: 4, cells: new Uint8Array(16) };
    rasterize(
      grid,
      [
        poly(
          [
            [0.5, 0.5],
            [3.5, 3.5],
          ],
          false,
        ),
      ],
      true,
    );
    for (let i = 0; i < 4; i++) expect(grid.cells[i * 4 + i]).toBe(1);
  });
});

describe("nesting", () => {
  it("keeps the padding between pieces", () => {
    const items = Array.from({ length: 6 }, () => item([rect(2.3, 1.7)]));
    const { placements } = packNesting(items, [{ area: AREA, obstacles: [] }], { newBin: AREA, padding: 0.12 });
    expect(placements).toHaveLength(6);
    for (let i = 0; i < placements.length; i++) {
      for (let j = i + 1; j < placements.length; j++) {
        expect(gap(placedPolys(items, placements[i]), placedPolys(items, placements[j]))).toBeGreaterThanOrEqual(
          0.12 - 1e-9,
        );
      }
    }
  });

  it("interlocks L shapes where their boxes would not fit", () => {
    // Two 4×4 L's with 2.2in notches: side by side their boxes need 8in, nested
    // about 5.9in plus padding.
    const area: Bounds = { minX: 0, minY: 0, maxX: 6.5, maxY: 4 };
    const both = () => item([ell(4, 4, 2.2)], [ell180(4, 4, 2.2)]);
    const items = [both(), both()];
    const nested = packNesting(items, [{ area, obstacles: [] }], { newBin: area, padding: 0.05 });
    expect(nested.binCount).toBe(1);
    const rows = packRows(items, [{ area, obstacles: [] }], { newBin: area, padding: 0.05 });
    expect(rows.binCount).toBe(2);
  });

  it("avoids obstacles", () => {
    const obstacle = rect(10, 5);
    const { placements } = packNesting([item([rect(3, 3)])], [{ area: AREA, obstacles: [obstacle] }], {
      newBin: AREA,
      padding: 0.12,
    });
    expect(placements[0].bin).toBe(0);
    expect(placements[0].y).toBeGreaterThanOrEqual(5 + 0.12 - 1e-9);
  });

  it("uses a rotation to fit a gap", () => {
    // Only a wide strip is free; a tall piece fits only turned.
    const obstacle = rect(10, 8);
    const tall = rect(1, 3);
    const wide = rect(3, 1);
    const { placements } = packNesting([item([tall], [wide])], [{ area: AREA, obstacles: [obstacle] }], {
      newBin: AREA,
      padding: 0.1,
    });
    expect(placements[0]).toMatchObject({ bin: 0, orientation: 1 });
  });

  it("opens new bins, and puts oversize items alone", () => {
    const items = [item([rect(6, 6)]), item([rect(6, 6)]), item([rect(20, 2)])];
    const { placements, binCount } = packNesting(items, [], { newBin: AREA, padding: 0.1 });
    expect(binCount).toBe(3);
    expect(new Set(placements.map((p) => p.bin)).size).toBe(3);
    expect(placements[2].oversize).toBe(true);
  });

  it("places on the grid in the area", () => {
    const area: Bounds = { minX: 0.25, minY: 0.25, maxX: 11.75, maxY: 11.75 };
    const { placements } = packNesting([item([rect(1, 1)])], [{ area, obstacles: [] }], { newBin: area, padding: 0 });
    expect(placements[0]).toMatchObject({ x: 0.25, y: 0.25 });
    expect(CELL).toBeGreaterThan(0);
  });

  it("is quick enough for a big job", () => {
    const shapes = [
      rect(1.2, 0.7),
      ell(1.5, 1.5),
      poly([
        [0, 0],
        [2, 0],
        [1, 1.4],
      ]),
      rect(0.4, 2.5),
    ];
    const turns = (p: Poly): Poly[][] =>
      Array.from({ length: 24 }, (_, i) => {
        const a = (i * 15 * Math.PI) / 180;
        return [
          {
            closed: p.closed,
            points: p.points.map((v) => ({
              x: v.x * Math.cos(a) - v.y * Math.sin(a),
              y: v.x * Math.sin(a) + v.y * Math.cos(a),
            })),
          },
        ];
      });
    const shared = shapes.map((s) => item(...turns(s)));
    const items = Array.from({ length: 100 }, (_, i) => shared[i % shared.length]);
    const start = performance.now();
    const { placements } = packNesting(items, [], {
      newBin: { minX: 0, minY: 0, maxX: 11.5, maxY: 11.5 },
      padding: 0.12,
    });
    expect(placements).toHaveLength(100);
    expect(performance.now() - start).toBeLessThan(5000);
  });
});

describe("rows", () => {
  it("places beside and below what is already on a mat", () => {
    const { placements } = packRows(
      [item([rect(2, 2)]), item([rect(2, 2)]), item([rect(9, 2)])],
      [{ area: AREA, obstacles: [rect(3, 4)] }],
      { newBin: AREA, padding: 0.25 },
    );
    expect(placements[0]).toMatchObject({ bin: 0, x: 3.25, y: 0 });
    expect(placements[1]).toMatchObject({ bin: 0, x: 5.5, y: 0 });
    // Too wide to go beside the obstacle: below it.
    expect(placements[2]).toMatchObject({ bin: 0, x: 0, y: 4.25 });
  });

  it("moves on to a new bin when obstacles leave no room", () => {
    const { placements, binCount } = packRows([item([rect(2, 2)])], [{ area: AREA, obstacles: [rect(10, 9)] }], {
      newBin: AREA,
      padding: 0.25,
    });
    expect(placements[0]).toMatchObject({ bin: 1, x: 0, y: 0, oversize: false });
    expect(binCount).toBe(2);
  });

  it("takes the least tall orientation", () => {
    const { placements } = packRows([item([rect(1, 3)], [rect(3, 1)])], [], { newBin: AREA, padding: 0.25 });
    expect(placements[0].orientation).toBe(1);
  });
});
