import { produce } from "immer";
import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it } from "vitest";
import { layoutScene } from "../canvas/scene";
import type { Instance } from "../generated/Instance";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import { translation } from "../geometry/matrix";
import { useDocument } from "../stores/document";
import { autoPlace, DEFAULT_AUTO_PLACE_OPTIONS, DEFAULT_PACK_OPTIONS, packSelection } from "./autoplace";
import { applySymmetry, copyId, layoutGeometry, symmetricCopies } from "./layout";
import { emptyProject, newMat } from "./project";
import { IDENTITY_TRANSFORM } from "./view";

const SQUARE = { width: 12, height: 12 };

function rect(id: string, w: number, h: number): Node {
  return {
    kind: "piece",
    id,
    name: id,
    path: `M0 0 L${w} 0 L${w} ${h} L0 ${h} Z`,
    color: "#ff0000",
    filled: false,
    image: null,
    action: "cut",
    canvas_transform: IDENTITY_TRANSFORM,
  };
}

const inst = (id: string, node: string, mat: string, x: number, y: number, rotation = 0): Instance => ({
  id,
  node_id: node,
  mat_id: mat,
  x,
  y,
  rotation,
  flipped: false,
});

/** A 12×12 paper mat "m" with `symmetry`, holding the given instances of 2×1 rect "r" and 1×1 rect "s". */
function project(symmetry: "none" | "half_turn" | "quarter_turn", instances: Instance[]): Project {
  const p = emptyProject();
  p.nodes = [rect("r", 2, 1), rect("s", 1, 1)];
  const mat = { ...newMat("M", null), id: "m", symmetry };
  p.layouts[0].mats = [mat];
  p.layouts[0].instances = instances;
  return p;
}

const close = (a: number, b: number) => expect(a).toBeCloseTo(b, 9);

describe("symmetric copies", () => {
  it("turn about the paper's center, keeping the flip", () => {
    const i = { ...inst("a", "r", "m", 1, 2, 10), flipped: true };
    const [self, half] = symmetricCopies(i, "half_turn", SQUARE);
    expect(self).toBe(i);
    close(half.x, 11);
    close(half.y, 10);
    expect(half.rotation).toBe(-170);
    expect(half.flipped).toBe(true);
    const quarter = symmetricCopies(i, "quarter_turn", SQUARE);
    expect(quarter.map((c) => c.rotation)).toEqual([10, 100, -170, -80]);
    close(quarter[1].x, 10);
    close(quarter[1].y, 1);
  });

  it("are only half turns on paper that isn't square", () => {
    expect(symmetricCopies(inst("a", "r", "m", 1, 1), "quarter_turn", { width: 12, height: 24 })).toHaveLength(2);
  });

  it("show up in the layout geometry under their own keys", () => {
    const p = project("quarter_turn", [inst("a", "r", "m", 1, 1)]);
    const g = layoutGeometry(p, p.layouts[0]);
    expect([...g.keys()]).toEqual(["a", copyId("a", 1), copyId("a", 2), copyId("a", 3)]);
    expect(g.get(copyId("a", 2))!.copyOf).toEqual({ id: "a", turn: 2 });
    // The 2×1 rect at (1, 1) turned half a turn about (6, 6) covers (9..11, 10..11).
    const b = g.get(copyId("a", 2))!.bounds!;
    close(b.minX, 9);
    close(b.minY, 10);
    close(b.maxX, 11);
    close(b.maxY, 11);
  });

  it("become real instances when applied", () => {
    const p = project("half_turn", [inst("a", "r", "m", 1, 1)]);
    const next = produce(p, (d) => void applySymmetry(d, d.layouts[0], "m"));
    expect(next.layouts[0].mats[0].symmetry).toBe("none");
    expect(next.layouts[0].instances).toHaveLength(2);
    const before = [...layoutGeometry(p, p.layouts[0]).values()].map((g) => g.bounds);
    const after = [...layoutGeometry(next, next.layouts[0]).values()].map((g) => g.bounds);
    expect(after).toEqual(before);
  });
});

describe("auto place and symmetric mats", () => {
  it("never fills a symmetric mat, nor removes it when rebuilding", () => {
    const p = project("half_turn", [inst("a", "r", "m", 1, 1)]);
    p.nodes.push(rect("t", 1, 1));
    for (const keepExisting of [true, false]) {
      const next = produce(p, (d) => {
        autoPlace(d, d.layouts[0].id, undefined, { ...DEFAULT_AUTO_PLACE_OPTIONS, keepExisting });
      });
      const layout = next.layouts[0];
      expect(layout.mats[0]).toEqual(p.layouts[0].mats[0]);
      expect(layout.instances.filter((i) => i.mat_id === "m")).toEqual(p.layouts[0].instances);
      // "r" is placed on the symmetric mat already; the others go on a new mat.
      expect(layout.mats).toHaveLength(2);
      expect(
        layout.instances
          .filter((i) => i.mat_id !== "m")
          .map((i) => i.node_id)
          .sort(),
      ).toEqual(["s", "t"]);
    }
  });
});

describe.each(["nesting", "rows"] as const)("pack on a symmetric mat (%s)", (algorithm) => {
  it.each(["half_turn", "quarter_turn"] as const)("keeps %s copies clear", (symmetry) => {
    const p = project(symmetry, [
      inst("a", "r", "m", 9, 9),
      inst("b", "s", "m", 8, 2),
      inst("c", "r", "m", 1, 9),
      inst("fixed", "s", "m", 0.5, 0.5),
    ]);
    const next = produce(p, (d) => {
      const result = packSelection(d, d.layouts[0].id, "m", ["a", "b", "c"], undefined, {
        ...DEFAULT_PACK_OPTIONS,
        algorithm,
      });
      expect(result).toEqual({ packed: 3, unfit: 0 });
    });
    const placed = [...layoutGeometry(next, next.layouts[0]).values()];
    // The test pieces are rectangles, so their bounds are their shapes.
    for (const a of placed)
      for (const b of placed) {
        if (a === b || !a.bounds || !b.bounds) continue;
        const overlap =
          Math.min(a.bounds.maxX, b.bounds.maxX) - Math.max(a.bounds.minX, b.bounds.minX) > 1e-6 &&
          Math.min(a.bounds.maxY, b.bounds.maxY) - Math.max(a.bounds.minY, b.bounds.minY) > 1e-6;
        expect(overlap, `${a.instance.id} and ${b.instance.id} overlap`).toBe(false);
      }
    for (const g of placed.filter((g) => !g.copyOf && g.instance.id !== "fixed")) {
      expect(g.bounds!.maxX).toBeLessThanOrEqual(6);
      if (symmetry === "quarter_turn") expect(g.bounds!.maxY).toBeLessThanOrEqual(6);
    }
  });
});

describe("symmetric copies on the stage", () => {
  beforeEach(() => setActivePinia(createPinia()));

  it("can't be selected or moved", () => {
    const doc = useDocument();
    doc.load(project("half_turn", [inst("a", "r", "m", 1, 1)]), null);
    const scene = layoutScene(doc, doc.project.layouts[0], doc.project.layouts[0].mats[0]);
    expect(scene.click(copyId("a", 1), false)).toEqual([]);
    expect(doc.layoutSelection).toEqual([]);
    // A box around the copy only (11..12, 10..11) selects nothing.
    scene.selectRect({ minX: 10.5, minY: 9.5, maxX: 12.5, maxY: 11.5 }, false);
    expect(doc.layoutSelection).toEqual([]);
    const move = scene.transformer();
    doc.mutate("Move", (d) => move(d as Project, [copyId("a", 1)], translation(-1, -2)));
    const still = doc.project.layouts[0].instances[0];
    close(still.x, 1);
    close(still.y, 1);
  });

  it("follow their piece when it moves", () => {
    const doc = useDocument();
    doc.load(project("half_turn", [inst("a", "r", "m", 1, 1)]), null);
    const scene = layoutScene(doc, doc.project.layouts[0], doc.project.layouts[0].mats[0]);
    const ids = scene.click("a", false);
    expect(ids).toEqual(["a"]);
    const move = scene.transformer();
    doc.mutate("Move", (d) => move(d as Project, ids, translation(1, 2)));
    const moved = doc.project.layouts[0].instances[0];
    close(moved.x, 2);
    close(moved.y, 3);
  });
});
