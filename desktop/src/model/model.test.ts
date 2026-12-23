import { produce } from "immer";
import { describe, expect, it } from "vitest";
import { flipDelta } from "../canvas/ops";
import type { Instance } from "../generated/Instance";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import { apply, translation } from "../geometry/matrix";
import {
  copyInstances,
  layoutGeometry,
  layoutUnits,
  normalizeLayouts,
  pasteInstances,
  transformInstances,
  unitOrigin,
  unplacedUnits,
} from "./layout";
import { emptyProject, newLayout, newMat } from "./project";
import { collapseToGroups, locate, moveNodes, pickTarget, removeNodes, topLevel } from "./tree";
import { canvasGeometry, IDENTITY_TRANSFORM, transformNodes } from "./view";

function piece(id: string, x = 0, y = 0): Node {
  return {
    kind: "piece",
    id,
    name: id,
    path: "M0 0 L1 0 L1 1 L0 1 Z",
    color: "#000000",
    filled: false,
    image: null,
    action: "cut",
    canvas_transform: { ...IDENTITY_TRANSFORM, x, y },
  };
}

function group(id: string, children: Node[], x = 0, y = 0, attached = false): Node {
  return { kind: "group", id, name: id, attached, canvas_transform: { ...IDENTITY_TRANSFORM, x, y }, children };
}

function inst(
  id: string,
  node_id: string,
  x: number,
  y: number,
  mat_id = "m1",
  rotation = 0,
  flipped = false,
): Instance {
  return { id, node_id, mat_id, x, y, rotation, flipped };
}

/** g1 (at 1,1) [a, b (2,0), g2 [c (4,0)]], d (0,5); one 12x12 mat "m1". */
function sample(): Project {
  const p = emptyProject();
  p.nodes = [group("g1", [piece("a"), piece("b", 2), group("g2", [piece("c", 4)])], 1, 1), piece("d", 0, 5)];
  const mat = newMat("Mat", "#000000");
  mat.id = "m1";
  p.layouts[0].mats = [mat];
  return p;
}

const ids = (nodes: Node[]): unknown[] => nodes.map((n) => (n.kind === "group" ? { [n.id]: ids(n.children) } : n.id));

/** Runs an edit the way the store does: recipe, then normalize. */
const edit = (p: Project, recipe: (d: Project) => void) =>
  produce(p, (d) => {
    recipe(d);
    normalizeLayouts(d);
  });

describe("tree", () => {
  it("keeps only top-level ids, in display order", () => {
    expect(topLevel(sample(), ["c", "d", "g1", "a"])).toEqual(["g1", "d"]);
    expect(topLevel(sample(), ["c", "a"])).toEqual(["a", "c"]);
  });

  it("selects a group when all its children are selected", () => {
    // g1 holds a, b and g2; g2 has a single child, so it never collapses.
    expect(collapseToGroups(sample(), ["a", "b"])).toEqual(["a", "b"]);
    expect(collapseToGroups(sample(), ["a", "b", "g2", "d"])).toEqual(["d", "g1"]);
    expect(collapseToGroups(sample(), ["a", "b", "c"])).toEqual(["a", "b", "c"]);
  });

  it("reorders within a list", () => {
    const p = produce(sample(), (d) => void moveNodes(d, ["a"], { parentId: "g1", index: 2 }));
    expect(ids(p.nodes)).toEqual([{ g1: ["b", "a", { g2: ["c"] }] }, "d"]);
  });

  it("moves into a group and to the top level", () => {
    let p = produce(sample(), (d) => void moveNodes(d, ["d", "b"], { parentId: "g2", index: 0 }));
    expect(ids(p.nodes)).toEqual([{ g1: ["a", { g2: ["b", "d", "c"] }] }]);
    p = produce(p, (d) => void moveNodes(d, ["g2"], { parentId: null, index: 0 }));
    expect(ids(p.nodes)).toEqual([{ g2: ["b", "d", "c"] }, { g1: ["a"] }]);
  });

  it("refuses to move a group into itself or a descendant", () => {
    const p = sample();
    const draft = structuredClone(p);
    expect(moveNodes(draft, ["g1"], { parentId: "g2", index: 0 })).toBe(false);
    expect(moveNodes(draft, ["g1"], { parentId: "g1", index: 0 })).toBe(false);
    expect(draft).toEqual(p);
  });

  it("removes subtrees", () => {
    const p = produce(sample(), (d) => removeNodes(d, ["g2", "c"]));
    expect(ids(p.nodes)).toEqual([{ g1: ["a", "b"] }, "d"]);
    expect(locate(p.nodes, "c")).toBeNull();
  });
});

describe("canvas geometry", () => {
  it("composes group transforms into world bounds", () => {
    const g = canvasGeometry(sample());
    expect(g.bounds.get("c")).toEqual({ minX: 5, minY: 1, maxX: 6, maxY: 2 });
    expect(g.bounds.get("g1")).toEqual({ minX: 1, minY: 1, maxX: 6, maxY: 2 });
    expect(g.bounds.get("d")).toEqual({ minX: 0, minY: 5, maxX: 1, maxY: 6 });
  });

  it("moves a nested node in world space", () => {
    const base = sample();
    const geometry = canvasGeometry(base);
    const next = produce(base, (d) => transformNodes(d, geometry, ["c"], translation(1, 2)));
    expect(locate(next.nodes, "c")!.node.canvas_transform).toEqual({ ...IDENTITY_TRANSFORM, x: 5, y: 2 });
    expect(apply(canvasGeometry(next).world.get("c")!, { x: 0, y: 0 })).toEqual({ x: 6, y: 3 });
  });
});

describe("layouts", () => {
  /** Sample with g2 attached and instances of a (twice) and g2. */
  function attachedSample(): Project {
    const p = sample();
    const g2 = locate(p.nodes, "g2")!.node;
    if (g2.kind === "group") g2.attached = true;
    p.layouts[0].instances = [inst("i1", "a", 1, 1), inst("i2", "a", 3, 1), inst("i3", "g2", 1, 4)];
    return p;
  }

  it("treats attachments as single units", () => {
    expect(layoutUnits(attachedSample().nodes).map((n) => n.id)).toEqual(["a", "b", "g2", "d"]);
    expect(unplacedUnits(attachedSample(), attachedSample().layouts[0]).map((n) => n.id)).toEqual(["b", "d"]);
  });

  it("places copies with their own positions, anchored on the unit origin", () => {
    const p = attachedSample();
    const canvas = canvasGeometry(p);
    expect(unitOrigin(locate(p.nodes, "g2")!.node, canvas)).toEqual({ x: 5, y: 1 });
    const g = layoutGeometry(p, p.layouts[0]);
    expect(g.get("i1")!.bounds).toEqual({ minX: 1, minY: 1, maxX: 2, maxY: 2 });
    expect(g.get("i2")!.bounds).toEqual({ minX: 3, minY: 1, maxX: 4, maxY: 2 });
    expect(g.get("i3")!.shapes.map((s) => s.piece.id)).toEqual(["c"]);
  });

  it("moves and rotates instances without scaling", () => {
    const p = produce(attachedSample(), (d) => {
      // A delta with scale: the scale part is dropped.
      transformInstances(d.layouts[0], ["i1"], [2, 0, 0, 2, 1, 0]);
    });
    const i1 = p.layouts[0].instances[0];
    expect([i1.x, i1.y, i1.rotation]).toEqual([3, 2, 0]);

    const r = produce(attachedSample(), (d) => transformInstances(d.layouts[0], ["i1"], [0, 1, -1, 0, 0, 0]));
    expect(r.layouts[0].instances[0].rotation).toBe(90);
  });

  it("flips one copy in place, leaving the canvas and other copies alone", () => {
    const base = attachedSample();
    const box = { minX: 1, minY: 1, maxX: 2, maxY: 2 };
    const p = produce(base, (d) => transformInstances(d.layouts[0], ["i1"], flipDelta(box, "horizontal")));
    const [i1, i2] = p.layouts[0].instances;
    expect(i1.flipped).toBe(true);
    expect(i2).toEqual(base.layouts[0].instances[1]);
    expect(p.nodes).toBe(base.nodes);
    const g = layoutGeometry(p, p.layouts[0]).get("i1")!;
    expect(g.bounds).toEqual(box);
    // a's local (1, 0) is its top-right corner; flipped left to right it is top-left.
    const q = apply(g.shapes[0].matrix, { x: 1, y: 0 });
    expect([q.x, q.y].map((v) => Math.round(v * 1e9) / 1e9)).toEqual([1, 1]);

    const back = produce(p, (d) => transformInstances(d.layouts[0], ["i1"], flipDelta(box, "horizontal")));
    expect(back.layouts[0].instances[0].flipped).toBe(false);
    const v = produce(base, (d) => transformInstances(d.layouts[0], ["i1"], flipDelta(box, "vertical")));
    expect([v.layouts[0].instances[0].flipped, v.layouts[0].instances[0].rotation]).toEqual([true, 0]);
  });

  it("maps a flipped copy top to bottom about its anchor", () => {
    const p = attachedSample();
    p.layouts[0].instances = [inst("f", "a", 1, 1, "m1", 0, true)];
    const g = layoutGeometry(p, p.layouts[0]).get("f")!;
    expect(apply(g.shapes[0].matrix, { x: 1, y: 0 })).toEqual({ x: 2, y: 1 });
    expect(apply(g.shapes[0].matrix, { x: 0, y: 1 })).toEqual({ x: 1, y: 0 });
  });

  it("pastes copies onto any mat, stepping off copies they would cover", () => {
    let p = attachedSample();
    p.layouts[0].instances[0].flipped = true;
    const clip = copyInstances(p.layouts[0], ["i1", "i3"]);
    expect(clip).toEqual([
      { node_id: "a", x: 1, y: 1, rotation: 0, flipped: true },
      { node_id: "g2", x: 1, y: 4, rotation: 0, flipped: false },
    ]);

    let created: string[] = [];
    p = produce(p, (d) => void (created = pasteInstances(d, d.layouts[0], "m1", clip)));
    const pasted = () => p.layouts[0].instances.filter((i) => created.includes(i.id));
    expect(pasted().map((i) => [i.node_id, i.mat_id, i.x, i.y, i.flipped])).toEqual([
      ["a", "m1", 1.25, 1.25, true],
      ["g2", "m1", 1.25, 4.25, false],
    ]);
    p = produce(p, (d) => void (created = pasteInstances(d, d.layouts[0], "m1", clip)));
    expect(pasted().map((i) => [i.x, i.y])).toEqual([
      [1.5, 1.5],
      [1.5, 4.5],
    ]);

    // Another layout: same positions, new ids.
    const other = newLayout("Other");
    const mat = newMat("Mat", null);
    other.mats = [mat];
    p = produce(p, (d) => {
      d.layouts.push(other);
      created = pasteInstances(d, d.layouts[1], mat.id, clip);
    });
    const list = p.layouts[1].instances;
    expect(list.map((i) => [i.node_id, i.mat_id, i.x, i.y])).toEqual([
      ["a", mat.id, 1, 1],
      ["g2", mat.id, 1, 4],
    ]);
    expect(list.map((i) => i.id)).toEqual(created);

    // Units that are gone are skipped.
    p = produce(p, (d) => removeNodes(d, ["a"]));
    p = produce(p, (d) => void (created = pasteInstances(d, d.layouts[1], mat.id, clip)));
    expect(created).toHaveLength(1);
  });

  it("merges piece instances into a new attachment, once", () => {
    let p = attachedSample();
    p = edit(p, (d) => {
      const g1 = locate(d.nodes, "g1")!.node;
      if (g1.kind === "group") g1.attached = true;
    });
    // a's two copies become two copies of g1; g2 (inside g1 now) is dropped.
    const list = p.layouts[0].instances;
    expect(list.map((i) => [i.id, i.node_id])).toEqual([
      ["i1", "g1"],
      ["i2", "g1"],
    ]);
    // g1's origin is a's position, so the copies don't move.
    expect(list.map((i) => [i.x, i.y])).toEqual([
      [1, 1],
      [3, 1],
    ]);
  });

  it("splits a detached group into its units, keeping positions", () => {
    let p = attachedSample();
    p.layouts[0].instances = [inst("i3", "g2", 2, 3, "m1", 90)];
    p = edit(p, (d) => {
      const g2 = locate(d.nodes, "g2")!.node;
      if (g2.kind === "group") g2.attached = false;
    });
    const list = p.layouts[0].instances;
    expect(list.map((i) => [i.node_id, i.x, i.y, i.rotation])).toEqual([["c", 2, 3, 90]]);
    expect(list[0].id).not.toBe("i3");
  });

  it("drops instances of deleted nodes and mats, and keeps the rest on the mat", () => {
    let p = attachedSample();
    p.layouts[0].instances.push(inst("far", "d", 20, 20));
    p = edit(p, (d) => removeNodes(d, ["a"]));
    const list = p.layouts[0].instances;
    expect(list.map((i) => i.id)).toEqual(["i3", "far"]);
    // Clamped into the 0.25..11.75 usable area: d is 1x1.
    expect([list[1].x, list[1].y]).toEqual([10.75, 10.75]);

    p = edit(p, (d) => void (d.layouts[0].mats = []));
    expect(p.layouts[0].instances).toEqual([]);
  });

  it("leaves a consistent layout untouched", () => {
    const base = attachedSample();
    // immer returns the same object when nothing changed.
    expect(edit(base, () => {})).toBe(base);
  });
});

describe("pickTarget", () => {
  const p = (): Project => ({
    ...emptyProject(),
    nodes: [group("g", [group("inner", [piece("a"), piece("b")]), piece("c")]), piece("d")],
  });

  it("picks the top-level node when nothing is selected", () => {
    expect(pickTarget(p(), [], "a")).toBe("g");
    expect(pickTarget(p(), [], "d")).toBe("d");
  });

  it("steps into a selected group one level at a time", () => {
    expect(pickTarget(p(), ["g"], "a")).toBe("inner");
    expect(pickTarget(p(), ["inner"], "a")).toBe("a");
  });

  it("picks siblings at the current depth", () => {
    expect(pickTarget(p(), ["inner"], "c")).toBe("c");
    expect(pickTarget(p(), ["a"], "b")).toBe("b");
  });

  it("returns to the top level outside the entered group", () => {
    expect(pickTarget(p(), ["a"], "d")).toBe("d");
    expect(pickTarget(p(), ["a"], "c")).toBe("g");
  });
});
