import { produce } from "immer";
import { describe, expect, it } from "vitest";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import { apply } from "../geometry/matrix";
import { groupNodes, ungroupNodes } from "./grouping";
import { normalizeLayouts } from "./layout";
import { emptyProject } from "./project";
import { locate } from "./tree";
import { canvasGeometry, IDENTITY_TRANSFORM } from "./view";

function piece(id: string, x = 0, y = 0): Node {
  return {
    kind: "piece",
    id,
    name: id,
    path: "M0 0 L1 0 L1 1 Z",
    color: "#ff0000",
    filled: false,
    image: null,
    action: "cut",
    canvas_transform: { ...IDENTITY_TRANSFORM, x, y },
  };
}

/** g (at 2,0, rotated 90) [a (1,0)], b (5,5), c (7,7). */
function sample(): Project {
  const p = emptyProject();
  p.nodes = [
    {
      kind: "group",
      id: "g",
      name: "g",
      attached: false,
      canvas_transform: { ...IDENTITY_TRANSFORM, x: 2, rotation: 90 },
      children: [piece("a", 1, 0)],
    },
    piece("b", 5, 5),
    piece("c", 7, 7),
  ];
  return p;
}

const ids = (nodes: Node[]): unknown[] => nodes.map((n) => (n.kind === "group" ? { [n.kind]: ids(n.children) } : n.id));
const origin = (p: Project, id: string) => apply(canvasGeometry(p).world.get(id)!, { x: 0, y: 0 });

describe("grouping", () => {
  it("groups nodes from different parents where the first one was, keeping positions", () => {
    const base = sample();
    const before = { a: origin(base, "a"), c: origin(base, "c") };
    let groupId: string | null = null;
    const next = produce(base, (d) => void (groupId = groupNodes(d, canvasGeometry(base), ["c", "a"], false)));

    expect(groupId).not.toBeNull();
    // a was first in display order, inside g, so the new group goes there.
    expect(ids(next.nodes)).toEqual([{ group: [{ group: ["a", "c"] }] }, "b"]);
    const g = locate(next.nodes, groupId!)!.node;
    expect(g.name).toBe("Group 2");
    const pa = origin(next, "a");
    const pc = origin(next, "c");
    expect(pa.x).toBeCloseTo(before.a.x);
    expect(pa.y).toBeCloseTo(before.a.y);
    expect(pc.x).toBeCloseTo(before.c.x);
    expect(pc.y).toBeCloseTo(before.c.y);
  });

  it("ungroups, folding the group's transform into its children", () => {
    const base = sample();
    const before = origin(base, "a");
    let out: string[] = [];
    const next = produce(base, (d) => void (out = ungroupNodes(d, ["g", "b"])));
    expect(out).toEqual(["a"]);
    expect(ids(next.nodes)).toEqual(["a", "b", "c"]);
    const after = origin(next, "a");
    expect(after.x).toBeCloseTo(before.x);
    expect(after.y).toBeCloseTo(before.y);
    expect(locate(next.nodes, "a")!.node.canvas_transform.rotation).toBe(90);
  });

  it("an attachment group takes over its pieces' layout instances", () => {
    const base = sample();
    const mat = base.layouts[0].mats[0];
    base.layouts[0].instances = [
      { id: "ib", node_id: "b", mat_id: mat.id, x: 1, y: 1, rotation: 0, flipped: false },
      { id: "ic", node_id: "c", mat_id: mat.id, x: 4, y: 4, rotation: 0, flipped: false },
    ];
    let groupId: string | null = null;
    const next = produce(base, (d) => {
      groupId = groupNodes(d, canvasGeometry(base), ["b", "c"], true);
      normalizeLayouts(d);
    });
    expect(next.layouts[0].instances.map((i) => [i.node_id, i.x, i.y])).toEqual([[groupId, 1, 1]]);
  });
});
