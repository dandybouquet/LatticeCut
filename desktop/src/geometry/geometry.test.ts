import { describe, expect, it } from "vitest";
import { transformedBounds } from "./bounds";
import { shapeHitsRect } from "./intersect";
import { apply, fromTransform, invert, multiply, rotation, scaling, toTransform, translation } from "./matrix";
import { controlPoints, flatten } from "./path";

const close = (a: number, b: number) => expect(a).toBeCloseTo(b, 9);

describe("matrix", () => {
  it("matches the Rust transform order: scale, rotate, translate", () => {
    const m = fromTransform({ x: 10, y: 5, rotation: 90, scale_x: 2, scale_y: 1 });
    const p = apply(m, { x: 1, y: 0 });
    close(p.x, 10);
    close(p.y, 7);
  });

  it("decomposes what it composes, including flips", () => {
    for (const t of [
      { x: 1.5, y: -2, rotation: 30, scale_x: 2, scale_y: 0.5 },
      { x: 0, y: 0, rotation: -135, scale_x: 1, scale_y: -1 },
      { x: 3, y: 4, rotation: 180, scale_x: 0.25, scale_y: 3 },
    ]) {
      const back = toTransform(fromTransform(t));
      const m1 = fromTransform(t);
      const m2 = fromTransform(back);
      m1.forEach((v, i) => {
        close(v, m2[i]);
      });
    }
  });

  it("inverts", () => {
    const m = multiply(rotation(37, { x: 2, y: 1 }), scaling(2, 3));
    const id = multiply(m, invert(m));
    [1, 0, 0, 1, 0, 0].forEach((v, i) => {
      close(id[i], v);
    });
  });

  it("rotates about a point", () => {
    const p = apply(rotation(90, { x: 1, y: 1 }), { x: 2, y: 1 });
    close(p.x, 1);
    close(p.y, 2);
  });

  it("composes right to left", () => {
    const p = apply(multiply(translation(5, 0), scaling(2, 2)), { x: 1, y: 1 });
    expect(p).toEqual({ x: 7, y: 2 });
  });
});

describe("path", () => {
  it("flattens lines and closes subpaths", () => {
    expect(flatten("M0 0 L1 0 L1 1 Z M3 3 H4 V5")).toEqual([
      [
        { x: 0, y: 0 },
        { x: 1, y: 0 },
        { x: 1, y: 1 },
        { x: 0, y: 0 },
      ],
      [
        { x: 3, y: 3 },
        { x: 4, y: 3 },
        { x: 4, y: 5 },
      ],
    ]);
  });

  it("handles relative commands and implicit line-to", () => {
    expect(flatten("m1 1 2 0 0 2")).toEqual([
      [
        { x: 1, y: 1 },
        { x: 3, y: 1 },
        { x: 3, y: 3 },
      ],
    ]);
  });

  it("samples curves inside their control hull", () => {
    // The importer's fixture curve: 0.5 wide, 0.375 tall.
    const b = transformedBounds(flatten("M0 0 C0 0.5 0.5 0.5 0.5 0"), [1, 0, 0, 1, 0, 0])!;
    close(b.minX, 0);
    close(b.maxX, 0.5);
    expect(b.maxY).toBeCloseTo(0.375, 2);
  });

  it("lists control points for layout anchors, like the Rust side", () => {
    // Same case as Rust's unit_origin test: the control point sticks out above the curve.
    expect(controlPoints("M0 0 Q0.5 -1 1 0")).toEqual([
      { x: 0, y: 0 },
      { x: 0.5, y: -1 },
      { x: 1, y: 0 },
    ]);
    expect(controlPoints("M0 0 C0 1 1 1 1 0 Z")).toHaveLength(4);
  });

  it("parses exponents and signs", () => {
    expect(flatten("M-1e-1 +2 L.5-.5")[0]).toEqual([
      { x: -0.1, y: 2 },
      { x: 0.5, y: -0.5 },
    ]);
  });
});

describe("shapeHitsRect", () => {
  const box = (minX: number, minY: number, maxX: number, maxY: number) => ({ minX, minY, maxX, maxY });
  // A diagonal line from (0,0) to (10,10): its bounds cover the whole square.
  const diagonal = flatten("M0 0L10 10");
  // A 10x10 ring: outer square with a reversed 2..8 hole.
  const ring = flatten("M0 0H10V10H0Z M2 2V8H8V2Z");
  const id = translation(0, 0);

  it("misses a box inside the bounds that the outline doesn't touch", () => {
    expect(shapeHitsRect(diagonal, id, box(6, 1, 9, 4))).toBe(false);
  });

  it("hits a box the outline crosses", () => {
    expect(shapeHitsRect(diagonal, id, box(4, 3, 6, 7))).toBe(true);
  });

  it("hits a shape wholly inside the box", () => {
    expect(shapeHitsRect(diagonal, id, box(-1, -1, 11, 11))).toBe(true);
  });

  it("hits a box inside the filled area but not one in a hole", () => {
    expect(shapeHitsRect(ring, id, box(0.5, 0.5, 1.5, 1.5))).toBe(true);
    expect(shapeHitsRect(ring, id, box(4, 4, 6, 6))).toBe(false);
  });

  it("applies the matrix", () => {
    expect(shapeHitsRect(diagonal, translation(20, 0), box(24, 3, 26, 7))).toBe(true);
    expect(shapeHitsRect(diagonal, translation(20, 0), box(4, 3, 6, 7))).toBe(false);
  });
});
