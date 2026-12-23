import { describe, expect, it } from "vitest";
import { alignmentProblem, alignmentScans, alignmentShapes, matAlignment, polygonsPath } from "./alignment";
import { DEFAULT_CUT_SETTINGS } from "./layout";

const LETTER = { width: 8.5, height: 11 };

describe("alignment marks", () => {
  it("lays out the top-left mark like the drawing", () => {
    const s = alignmentShapes(LETTER, 1, 0.0625);
    expect(s.white).toHaveLength(4);
    // Top left: two bars and a triangle; the other corners one L each.
    expect(s.black).toHaveLength(6);
    expect(s.white[0]).toEqual([
      { x: 0, y: 0 },
      { x: 1.5, y: 0 },
      { x: 1.5, y: 1 },
      { x: 1, y: 1 },
      { x: 1, y: 1.5 },
      { x: 0, y: 1.5 },
    ]);
    // The bar along x is centered on 0.5" and stops short of the corner.
    expect(s.black[0]).toContainEqual({ x: 1.5, y: 0.46875 });
    expect(s.black[0]).toContainEqual({ x: 1.5, y: 0.53125 });
    expect(s.black[0].every((p) => p.x > 0.55)).toBe(true);
    // The triangle points up at the corner.
    expect(s.black[2]).toHaveLength(3);
    expect(s.black[2][0]).toEqual({ x: 0.5, y: 0.5 - 0.6 * 0.0625 });
  });

  it("mirrors the other corners against the paper edges", () => {
    const s = alignmentShapes(LETTER, 1, 0.0625);
    expect(s.white[1][0]).toEqual({ x: 8.5, y: 0 });
    expect(s.white[2][0]).toEqual({ x: 8.5, y: 11 });
    expect(s.white[3][0]).toEqual({ x: 0, y: 11 });
    // Bottom right: one L, its outer corner where the bars' outer edges meet.
    expect(s.black[4][0]).toEqual({ x: 8.5 - 0.46875, y: 11 - 0.46875 });
    expect(alignmentScans(LETTER, 1).marks[2].expected).toEqual({ x: 8, y: 10.5 });
  });

  it("checks the marks fit", () => {
    expect(alignmentProblem(LETTER, 1, 0.0625)).toBeNull();
    expect(alignmentProblem({ width: 2.5, height: 11 }, 1, 0.0625)).toMatch(/don't fit/);
    expect(alignmentProblem(LETTER, 1, 0)).toMatch(/positive/);
    expect(alignmentProblem(LETTER, 1, 0.25)).toMatch(/quarter/);
    expect(matAlignment(DEFAULT_CUT_SETTINGS)).toBeNull();
    expect(matAlignment({ ...DEFAULT_CUT_SETTINGS, scan_alignment: true })?.white).toHaveLength(4);
  });

  it("draws closed polygons", () => {
    expect(
      polygonsPath([
        [
          { x: 0, y: 0 },
          { x: 1, y: 0 },
          { x: 1, y: 1 },
        ],
      ]),
    ).toBe("M0 0L1 0L1 1Z");
  });
});
