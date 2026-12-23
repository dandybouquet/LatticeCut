import { describe, expect, it } from "vitest";
import type { CutJob } from "../generated/CutJob";
import { approximateJob, passLength, travelLength } from "./job";
import { DEFAULT_CUT_SETTINGS } from "./layout";
import { demoProject } from "./project";

describe("job helpers", () => {
  const job: CutJob = {
    name: "m",
    material: { key: "x", name: "x", force: 100 },
    mat_size: { width: 12, height: 12 },
    paper_area: { x: 0, y: 0, width: 12, height: 12 },
    passes: [
      {
        tool: "scorer",
        force: null,
        paths: [
          [
            { x: 3, y: 4 },
            { x: 3, y: 6 },
          ],
        ],
      },
      {
        tool: "blade",
        force: null,
        paths: [
          [
            { x: 3, y: 9 },
            { x: 6, y: 9 },
          ],
        ],
      },
    ],
  };

  it("measures pass and travel lengths", () => {
    expect(passLength(job.passes[0])).toBe(2);
    // (0,0)→(3,4) is 5, then (3,6)→(3,9) is 3.
    expect(travelLength(job)).toBe(8);
  });

  it("approximates the demo mats: scores then cuts, guides left out", () => {
    const p = demoProject();
    const layout = p.layouts[0];
    const defaults = DEFAULT_CUT_SETTINGS;
    const box = approximateJob(p, layout, layout.mats[0], defaults);
    expect(box.passes.map((x) => [x.tool, x.paths.length])).toEqual([
      ["scorer", 2],
      ["blade", 1],
    ]);
    const tags = approximateJob(p, layout, layout.mats[1], defaults);
    expect(tags.passes.map((x) => [x.tool, x.paths.length])).toEqual([["blade", 2]]);
  });
});
