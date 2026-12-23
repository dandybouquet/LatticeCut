import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it } from "vitest";
import { useActions } from "../app/actions";
import { canvasScene, layoutScene } from "../canvas/scene";
import type { Node } from "../generated/Node";
import { apply } from "../geometry/matrix";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import { emptyProject, newLayout, newMat } from "./project";
import { children, findNode, parentMap, subtreeIds } from "./tree";
import { canvasGeometry, IDENTITY_TRANSFORM } from "./view";

function piece(id: string, x = 0): Node {
  const image = {
    href: "data:,",
    width: 1,
    height: 1,
    matrix: [1, 0, 0, 1, 0, 0] as [number, number, number, number, number, number],
  };
  return {
    kind: "piece",
    id,
    name: id,
    path: "M0 0 L1 0 L1 1 Z",
    color: "#ff0000",
    filled: false,
    image,
    action: "cut",
    canvas_transform: { ...IDENTITY_TRANSFORM, x },
  };
}

describe("duplicating on the canvas", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    const p = emptyProject();
    // g (at 2,0, rotated 90, attached) [a, b], c
    p.nodes = [
      {
        kind: "group",
        id: "g",
        name: "g",
        attached: true,
        canvas_transform: { ...IDENTITY_TRANSFORM, x: 2, rotation: 90 },
        children: [piece("a"), piece("b", 3)],
      },
      piece("c", 7),
    ];
    useDocument().load(p, null);
  });

  function duplicate(ids: string[]): string[] {
    const doc = useDocument();
    doc.select(ids);
    useEditor().scene = canvasScene(doc);
    useActions().duplicateSelection();
    return doc.selection;
  }
  const origin = (id: string) => apply(canvasGeometry(useDocument().project).world.get(id)!, { x: 0, y: 0 });
  function expectOffset(copy: string, original: string) {
    expect(origin(copy).x).toBeCloseTo(origin(original).x + 0.25);
    expect(origin(copy).y).toBeCloseTo(origin(original).y + 0.25);
  }

  it("copies a group with its contents under fresh ids and selects the copy", () => {
    const doc = useDocument();
    const before = doc.project;
    const [copy, ...rest] = duplicate(["g"]);
    expect(rest).toEqual([]);
    expect(doc.project.nodes.map((n) => n.id)).toEqual(["g", copy, "c"]);
    const node = findNode(doc.project, copy)!;
    expect(node).toMatchObject({ kind: "group", name: "g", attached: true });
    expect(children(node).map((n) => n.name)).toEqual(["a", "b"]);
    expect(new Set([...subtreeIds(node), ...subtreeIds(before.nodes[0])]).size).toBe(6);
    expectOffset(copy, "g");
    expectOffset(children(node)[1].id, "b");
    doc.undo();
    expect(doc.project).toEqual(before);
  });

  it("copies a piece within its group, offset along the canvas axes", () => {
    const [copy] = duplicate(["a"]);
    expect(parentMap(useDocument().project).get(copy)).toBe("g");
    expectOffset(copy, "a");
  });

  it("copies a multiple selection once, skipping nodes inside selected groups", () => {
    const copies = duplicate(["a", "g", "c"]);
    expect(copies).toHaveLength(2);
    expect(useDocument().project.nodes.map((n) => n.id)).toEqual(["g", copies[0], "c", copies[1]]);
  });
});

describe("copy and paste", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    const p = emptyProject();
    p.nodes = [
      {
        kind: "group",
        id: "g",
        name: "g",
        attached: false,
        canvas_transform: { ...IDENTITY_TRANSFORM, x: 2, rotation: 90 },
        children: [
          piece("a"),
          piece("b", 3),
          {
            kind: "group",
            id: "h",
            name: "h",
            attached: false,
            canvas_transform: { ...IDENTITY_TRANSFORM, y: 4 },
            children: [piece("d", 1)],
          },
        ],
      },
      piece("c", 7),
      { kind: "group", id: "g2", name: "g2", attached: false, canvas_transform: IDENTITY_TRANSFORM, children: [] },
    ];
    const mat = newMat("Mat", null);
    mat.id = "m";
    p.layouts[0].mats = [mat];
    p.layouts[0].instances = [{ id: "i", node_id: "c", mat_id: "m", x: 1, y: 1, rotation: 0, flipped: true }];
    useDocument().load(p, null);
  });

  const onCanvas = () => void (useEditor().scene = canvasScene(useDocument()));
  const onLayout = () => {
    const doc = useDocument();
    useEditor().scene = layoutScene(doc, doc.project.layouts[0], doc.project.layouts[0].mats[0]);
  };
  const world = (id: string) => apply(canvasGeometry(useDocument().project).world.get(id)!, { x: 0, y: 0 });

  /** Copies `copy`, selects `select`, pastes; returns the new ids. */
  function paste(copy: string[], select: string[]): string[] {
    const doc = useDocument();
    doc.select(copy);
    onCanvas();
    useActions().copy();
    doc.select(select);
    onCanvas();
    useActions().paste();
    return doc.selection;
  }
  const childIds = (id: string | null) =>
    (id ? children(findNode(useDocument().project, id)!) : useDocument().project.nodes).map((n) => n.id);

  it("pastes at the top of the root with nothing selected, where the copy was, stepping off the original", () => {
    const [first] = paste(["a"], []);
    expect(childIds(null)[0]).toBe(first);
    expect(world(first).x).toBeCloseTo(world("a").x + 0.25);
    expect(world(first).y).toBeCloseTo(world("a").y + 0.25);
    const [second] = paste(["a"], []);
    expect(childIds(null).slice(0, 2)).toEqual([second, first]);
    expect(world(second).x).toBeCloseTo(world("a").x + 0.5);
  });

  it("pastes into the selected group, at its top", () => {
    const [copy] = paste(["c"], ["g"]);
    expect(childIds("g")).toEqual([copy, "a", "b", "h"]);
    // Stepped off c along the canvas axes, despite g's rotation.
    expect(world(copy).x).toBeCloseTo(world("c").x + 0.25);
    expect(world(copy).y).toBeCloseTo(world("c").y + 0.25);
  });

  it("pastes into the top-most of several selected groups", () => {
    const [copy] = paste(["c"], ["h", "g2"]);
    expect(childIds("g2")[0]).toBe(copy);
    const [deep] = paste(["c"], ["d", "h"]);
    expect(childIds("h")[0]).toBe(deep);
  });

  it("pastes next to a selected piece: at the top of its group, or of the root", () => {
    const [inG] = paste(["c"], ["b"]);
    expect(childIds("g")[0]).toBe(inG);
    const [inH] = paste(["c"], ["d"]);
    expect(childIds("h")).toEqual([inH, "d"]);
    const [atRoot] = paste(["a"], ["c", "d"]);
    expect(childIds(null)[0]).toBe(atRoot);
  });

  it("pastes back where the original was once it is gone", () => {
    const doc = useDocument();
    doc.select(["c"]);
    onCanvas();
    useActions().copy();
    doc.mutate("Delete", (d) => void d.nodes.splice(1, 1));
    doc.select([]);
    onCanvas();
    useActions().paste();
    expect(world(doc.selection[0]).x).toBeCloseTo(7);
  });

  it("keeps the canvas and layout clipboards apart", () => {
    const doc = useDocument();
    const actions = useActions();
    doc.select(["c"]);
    onCanvas();
    actions.copy();

    // Nothing copied in the layout yet: pasting there does nothing.
    onLayout();
    actions.paste();
    expect(doc.project.layouts[0].instances).toHaveLength(1);

    doc.selectInstances(["i"]);
    onLayout();
    actions.copy();
    actions.paste();
    const list = doc.project.layouts[0].instances;
    expect(list).toHaveLength(2);
    expect(list[1]).toMatchObject({ node_id: "c", x: 1.25, y: 1.25, flipped: true });
    const nodes = doc.project.nodes.length;

    // The canvas still pastes its own copy of c, not the instance.
    onCanvas();
    actions.paste();
    expect(doc.project.nodes).toHaveLength(nodes + 1);
    expect(doc.project.layouts[0].instances).toHaveLength(2);
  });
});

describe("mats in the mat list", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    const p = emptyProject();
    p.nodes = [piece("a"), piece("b", 3)];
    const m1 = { ...newMat("Mat 1", "#ff0000"), id: "m1" };
    const m2 = { ...newMat("Mat 2", null), id: "m2", completed: true };
    p.layouts[0].mats = [m1, m2];
    p.layouts[0].instances = [
      { id: "i1", node_id: "a", mat_id: "m1", x: 1, y: 1, rotation: 0, flipped: false },
      { id: "i2", node_id: "b", mat_id: "m2", x: 2, y: 2, rotation: 90, flipped: false },
    ];
    const doc = useDocument();
    doc.load(p, null);
    const editor = useEditor();
    editor.activeView = "layout";
    editor.matFocus = true;
  });

  const names = () => useDocument().project.layouts[0].mats.map((m) => m.name);

  it("pastes a copied mat and its placements above the current mat", () => {
    const doc = useDocument();
    doc.setActiveMat("m2");
    useActions().copy();
    doc.setActiveMat("m1");
    useActions().paste();
    const layout = doc.project.layouts[0];
    expect(names()).toEqual(["Mat 2 copy", "Mat 1", "Mat 2"]);
    const pasted = layout.mats[0];
    expect(pasted.completed).toBe(false);
    expect(doc.activeMatId).toBe(pasted.id);
    const placed = layout.instances.filter((i) => i.mat_id === pasted.id);
    expect(placed).toMatchObject([{ node_id: "b", x: 2, y: 2, rotation: 90 }]);
    expect(placed[0].id).not.toBe("i2");
  });

  it("pastes into another layout", () => {
    const doc = useDocument();
    doc.setActiveMat("m1");
    useActions().copy();
    const l2Layout = { ...newLayout("Layout 2"), id: "l2" };
    doc.mutate("Add layout", (d) => void d.layouts.push(l2Layout));
    doc.setActiveLayout("l2");
    useActions().paste();
    const l2 = doc.project.layouts.find((l) => l.id === "l2")!;
    // A new layout starts with its own "Mat 1": the paste goes above it, renamed.
    expect(l2.mats.map((m) => m.name)).toEqual(["Mat 1 copy", "Mat 1"]);
    expect(l2.mats[0].color).toBe("#ff0000");
    expect(l2.instances).toHaveLength(1);
  });

  it("duplicates below, cuts, and moves the current mat", () => {
    const doc = useDocument();
    const actions = useActions();
    doc.setActiveMat("m1");
    actions.duplicateSelection();
    expect(names()).toEqual(["Mat 1", "Mat 1 copy", "Mat 2"]);
    actions.mats.move(1);
    expect(names()).toEqual(["Mat 1", "Mat 2", "Mat 1 copy"]);
    actions.cut();
    expect(names()).toEqual(["Mat 1", "Mat 2"]);
    // The last mat went: the one above it is current.
    expect(doc.activeMatId).toBe("m2");
    doc.setActiveMat("m1");
    actions.cut();
    // The mat below becomes current.
    expect(names()).toEqual(["Mat 2"]);
    expect(doc.activeMatId).toBe("m2");
    expect(doc.project.layouts[0].instances).toHaveLength(1);
    expect(useEditor().matClipboard).toHaveLength(1);
  });

  it("acts on placed pieces once the mat list loses focus", () => {
    const doc = useDocument();
    useEditor().matFocus = false;
    doc.setActiveMat("m1");
    useActions().copy();
    expect(useEditor().matClipboard).toHaveLength(0);
  });
});

describe("extraCopies", () => {
  it("keeps the first selected copy of each unit", async () => {
    const { extraCopies } = await import("./layout");
    const inst = (id: string, node_id: string) => ({
      id,
      node_id,
      mat_id: "m",
      x: 0,
      y: 0,
      rotation: 0,
      flipped: false,
    });
    const layout = {
      ...newLayout("L"),
      instances: [inst("a1", "a"), inst("b1", "b"), inst("a2", "a"), inst("a3", "a"), inst("b2", "b")],
    };
    expect(extraCopies(layout, ["a1", "a2", "a3", "b2"])).toEqual(["a2", "a3"]);
    // An unselected copy doesn't count: b2 is the only selected copy of b.
    expect(extraCopies(layout, ["a3", "b2"])).toEqual([]);
  });
});
