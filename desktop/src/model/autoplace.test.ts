import { produce } from "immer";
import { describe, expect, it } from "vitest";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import { intersects } from "../geometry/bounds";
import {
  type AutoPlaceOptions,
  autoPlace,
  DEFAULT_AUTO_PLACE_OPTIONS,
  DEFAULT_PACK_OPTIONS,
  type PackSelectionOptions,
  packSelection,
} from "./autoplace";
import { layoutGeometry, matCutSettings, normalizeLayouts, usableArea } from "./layout";
import { emptyProject, newMat } from "./project";
import { IDENTITY_TRANSFORM } from "./view";

const RED = "#ff0000";
const BLUE = "#0000ff";

/** A w×h rectangle piece. */
function rect(id: string, w: number, h: number, color: string, action: "cut" | "guide" = "cut"): Node {
  return {
    kind: "piece",
    id,
    name: id,
    path: `M0 0 L${w} 0 L${w} ${h} L0 ${h} Z`,
    color,
    filled: false,
    image: null,
    action,
    canvas_transform: IDENTITY_TRANSFORM,
  };
}

/** `node` (a piece) with another outline. */
const withPath = (node: Node, path: string): Node => ({ ...(node as Extract<Node, { kind: "piece" }>), path });

function run(p: Project, options: Partial<AutoPlaceOptions> = {}, only?: string[]) {
  let result = { placed: 0, newMats: 0, removedMats: 0, oversize: 0 };
  const next = produce(p, (d) => {
    const scope = only && new Set(only);
    result = autoPlace(d, d.layouts[0].id, undefined, { ...DEFAULT_AUTO_PLACE_OPTIONS, ...options }, scope);
    normalizeLayouts(d);
  });
  return { next, result };
}

/**
 * No two items on the same mat come closer than `gap` (as boxes; the tests
 * that use this place rectangles), and all are inside the usable area.
 */
function expectPacked(p: Project, gap = DEFAULT_AUTO_PLACE_OPTIONS.padding) {
  const layout = p.layouts[0];
  const placed = [...layoutGeometry(p, layout).values()];
  for (const mat of layout.mats) {
    const on = placed.filter((g) => g.instance.mat_id === mat.id).map((g) => g.bounds!);
    const area = usableArea(matCutSettings(p, layout, mat));
    for (const b of on) {
      expect(b.minX).toBeGreaterThanOrEqual(area.minX - 1e-9);
      expect(b.maxX).toBeLessThanOrEqual(area.maxX + 1e-9);
      expect(b.minY).toBeGreaterThanOrEqual(area.minY - 1e-9);
      expect(b.maxY).toBeLessThanOrEqual(area.maxY + 1e-9);
    }
    for (let i = 0; i < on.length; i++) {
      for (let j = i + 1; j < on.length; j++) {
        const a = on[i];
        const b = on[j];
        const grown = {
          minX: a.minX - gap + 1e-6,
          minY: a.minY - gap + 1e-6,
          maxX: a.maxX + gap - 1e-6,
          maxY: a.maxY + gap - 1e-6,
        };
        expect(intersects(grown, b), `${mat.name}: items ${i} and ${j} are too close`).toBe(false);
      }
    }
  }
}

/** Unit ids on the mat at `index`, sorted. */
const nodeIdsOn = (p: Project, index: number) =>
  p.layouts[0].instances
    .filter((i) => i.mat_id === p.layouts[0].mats[index].id)
    .map((i) => i.node_id)
    .sort();

describe.each(["nesting", "rows"] as const)("auto place (%s)", (algorithm) => {
  it("claims the empty starting mat, then adds mats per color", () => {
    const p = emptyProject();
    p.nodes = [
      rect("r1", 2, 2, RED),
      rect("b1", 3, 1, BLUE),
      rect("r2", 1, 4, RED),
      rect("g", 5, 1, "#888888", "guide"),
    ];
    const { next, result } = run(p, { algorithm });
    const layout = next.layouts[0];
    expect(result).toEqual({ placed: 3, newMats: 1, removedMats: 0, oversize: 0 });
    expect(layout.mats.map((m) => m.color)).toEqual([RED, BLUE]);
    expect(layout.mats[0].id).toBe(p.layouts[0].mats[0].id);
    const mats = Object.fromEntries(
      layout.instances.map((i) => [i.node_id, layout.mats.findIndex((m) => m.id === i.mat_id)]),
    );
    expect(mats).toEqual({ r1: 0, r2: 0, b1: 1 });
    expectPacked(next);
  });

  it("keeps existing items where they are and places around them", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 3, 3, RED), rect("r2", 3, 3, RED), rect("b1", 3, 3, BLUE)];
    const red = newMat("Red", RED);
    const other = newMat("Other", BLUE);
    p.layouts[0].mats = [red, other];
    p.layouts[0].instances = [
      { id: "i1", node_id: "r1", mat_id: red.id, x: 0.25, y: 0.25, rotation: 0, flipped: false },
      { id: "i2", node_id: "b1", mat_id: other.id, x: 7, y: 7, rotation: 0, flipped: false },
    ];
    const { next, result } = run(p, { algorithm });
    expect(result).toEqual({ placed: 1, newMats: 0, removedMats: 0, oversize: 0 });
    const list = next.layouts[0].instances;
    expect(list.slice(0, 2)).toEqual(p.layouts[0].instances);
    expect(list.find((i) => i.node_id === "r2")!.mat_id).toBe(red.id);
    expectPacked(next);
  });

  it("rebuilds every mat when not keeping existing ones", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 3, 3, RED), rect("b1", 3, 3, BLUE)];
    const done = { ...newMat("Done", RED), completed: true };
    p.layouts[0].mats = [done];
    p.layouts[0].instances = [{ id: "i1", node_id: "r1", mat_id: done.id, x: 5, y: 5, rotation: 0, flipped: false }];
    const { next, result } = run(p, { algorithm, keepExisting: false, copies: 2 });
    expect(result).toEqual({ placed: 4, newMats: 2, removedMats: 1, oversize: 0 });
    const layout = next.layouts[0];
    expect(layout.mats.map((m) => m.color)).toEqual([RED, BLUE]);
    expect(layout.mats.some((m) => m.id === done.id)).toBe(false);
    expect(nodeIdsOn(next, 0)).toEqual(["r1", "r1"]);
    expectPacked(next);
  });

  it("places only the chosen units, keeping existing ones", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 3, 3, RED), rect("r2", 3, 3, RED), rect("r3", 3, 3, RED), rect("b1", 3, 3, BLUE)];
    const red = newMat("Red", RED);
    p.layouts[0].mats = [red];
    p.layouts[0].instances = [
      { id: "i1", node_id: "r1", mat_id: red.id, x: 0.25, y: 0.25, rotation: 0, flipped: false },
    ];
    const { next, result } = run(p, { algorithm }, ["r1", "r2", "b1"]);
    expect(result).toEqual({ placed: 2, newMats: 1, removedMats: 0, oversize: 0 });
    const list = next.layouts[0].instances;
    expect(list[0]).toEqual(p.layouts[0].instances[0]);
    expect(list.map((i) => i.node_id).sort()).toEqual(["b1", "r1", "r2"]);
    expect(nodeIdsOn(next, 0)).toEqual(["r1", "r2"]);
    expectPacked(next);
  });

  it("removes every mat and places only the chosen units when not keeping existing ones", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 3, 3, RED), rect("r2", 3, 3, RED), rect("b1", 3, 3, BLUE)];
    const a = newMat("A", RED);
    const b = newMat("B", BLUE);
    p.layouts[0].mats = [a, b];
    p.layouts[0].instances = [
      { id: "i1", node_id: "r1", mat_id: a.id, x: 5, y: 5, rotation: 0, flipped: false },
      { id: "i2", node_id: "r2", mat_id: a.id, x: 0.25, y: 0.25, rotation: 0, flipped: false },
      { id: "i3", node_id: "b1", mat_id: b.id, x: 0.25, y: 0.25, rotation: 0, flipped: false },
    ];
    const { next, result } = run(p, { algorithm, keepExisting: false }, ["r1"]);
    expect(result).toEqual({ placed: 1, newMats: 1, removedMats: 2, oversize: 0 });
    const layout = next.layouts[0];
    expect(layout.mats.some((m) => m.id === a.id || m.id === b.id)).toBe(false);
    expect(layout.instances.map((i) => i.node_id)).toEqual(["r1"]);
  });

  it("names new mats after their largest piece and leaves existing names alone", () => {
    const p = emptyProject();
    p.nodes = [
      rect("r1", 2, 2, RED),
      rect("small", 1, 1, BLUE),
      { ...rect("big", 4, 3, BLUE), name: "Big star" },
      rect("long", 6, 1, BLUE),
      { ...rect("unnamed", 2, 2, "#00ff00"), name: "" },
    ];
    const kept = run(p, { algorithm }).next.layouts[0];
    expect(kept.mats.map((m) => m.name)).toEqual(["Mat 1", "Big star", "Mat 3"]);
    const rebuilt = run(p, { algorithm, keepExisting: false }).next.layouts[0];
    expect(rebuilt.mats.map((m) => m.name)).toEqual(["r1", "Big star", "Mat 3"]);
  });

  it("puts every color on the same mats when not separating", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 2, 2, RED), rect("b1", 2, 2, BLUE)];
    const { next, result } = run(p, { algorithm, separateColors: false });
    expect(result.newMats).toBe(0);
    expect(next.layouts[0].mats.map((m) => m.color)).toEqual([null]);
    expect(nodeIdsOn(next, 0)).toEqual(["b1", "r1"]);
  });

  it("fills mats marked as cut like any other", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 2, 2, RED)];
    p.layouts[0].mats[0].completed = true;
    p.layouts[0].mats[0].color = RED;
    const { next, result } = run(p, { algorithm });
    expect(result.newMats).toBe(0);
    expect(nodeIdsOn(next, 0)).toEqual(["r1"]);
  });

  it("skips pieces and attachments that are only guides", () => {
    const p = emptyProject();
    const group = (id: string, children: Node[]): Node => ({
      kind: "group",
      id,
      name: id,
      attached: true,
      canvas_transform: IDENTITY_TRANSFORM,
      children,
    });
    p.nodes = [
      rect("loose", 2, 2, RED, "guide"),
      group("guides", [rect("g1", 2, 2, RED, "guide"), rect("g2", 1, 1, RED, "guide")]),
      group("mixed", [rect("cut", 2, 2, RED), rect("g3", 3, 3, RED, "guide")]),
    ];
    const { next, result } = run(p, { algorithm, keepExisting: false });
    expect(result.placed).toBe(1);
    expect(next.layouts[0].instances.map((i) => i.node_id)).toEqual(["mixed"]);
  });

  it("never rotates with fixed rotation", () => {
    const p = emptyProject();
    p.nodes = [rect("tall", 1, 6, RED), rect("wide", 6, 1, RED), rect("sq", 3, 3, RED)];
    const { next } = run(p, { algorithm, rotation: "fixed" });
    expect(next.layouts[0].instances.every((i) => i.rotation === 0)).toBe(true);
    expectPacked(next);
  });

  it("turns pieces by quarter turns to fit", () => {
    const p = emptyProject();
    // The usable area is 11.5in square: an 11×5 and a 5×11 piece share a mat only if one turns.
    p.nodes = [rect("a", 11, 5, RED), rect("b", 5, 11, RED)];
    expect(run(p, { algorithm, rotation: "fixed" }).result.newMats).toBe(1);
    const { next, result } = run(p, { algorithm, rotation: "90" });
    expect(result.newMats).toBe(0);
    expect(next.layouts[0].instances.every((i) => Math.abs(i.rotation) % 90 === 0)).toBe(true);
    expectPacked(next);
  });

  it("spills onto more mats of the same color when one is full", () => {
    const p = emptyProject();
    // Ten 5x5 squares: two fit across an 11.5in usable width, two down.
    p.nodes = Array.from({ length: 10 }, (_, i) => rect(`r${i}`, 5, 5, RED));
    const { next, result } = run(p, { algorithm });
    expect(result.placed).toBe(10);
    const layout = next.layouts[0];
    expect(layout.mats.length).toBe(3);
    expect(layout.mats.every((m) => m.color === RED)).toBe(true);
    const counts = layout.mats.map((m) => layout.instances.filter((i) => i.mat_id === m.id).length);
    expect(counts).toEqual([4, 4, 2]);
    expectPacked(next);
  });

  it("makes copies", () => {
    const p = emptyProject();
    p.nodes = [rect("r1", 2, 2, RED)];
    const { next, result } = run(p, { algorithm, copies: 3 });
    expect(result.placed).toBe(3);
    expect(nodeIdsOn(next, 0)).toEqual(["r1", "r1", "r1"]);
    expectPacked(next);
  });

  it("does nothing when everything is placed", () => {
    const p = emptyProject();
    const { next, result } = run(p, { algorithm });
    expect(result).toEqual({ placed: 0, newMats: 0, removedMats: 0, oversize: 0 });
    expect(next).toBe(p);
  });
});

describe("auto place nesting", () => {
  it("fits triangles tighter than rows do", () => {
    const p = emptyProject();
    // Right triangles pair up into squares when one is turned half a turn.
    const tri = (id: string): Node => withPath(rect(id, 5, 5, RED), "M0 0 L5 0 L0 5 Z");
    p.nodes = Array.from({ length: 8 }, (_, i) => tri(`t${i}`));
    const nested = run(p, { algorithm: "nesting", rotation: "90" });
    const rows = run(p, { algorithm: "rows", rotation: "90" });
    expect(nested.next.layouts[0].mats.length).toBeLessThan(rows.next.layouts[0].mats.length);
  });

  it("finds a tighter angle with any rotation", () => {
    const p = emptyProject();
    // A 45°-turned 6×1 bar is ~4.9in square; turned flat it is 6×1.
    const bar = (id: string): Node => withPath(rect(id, 1, 1, RED), "M0 0 L4.243 4.243 L3.536 4.950 L-0.707 0.707 Z");
    p.nodes = Array.from({ length: 12 }, (_, i) => bar(`b${i}`));
    const { next } = run(p, { algorithm: "nesting", rotation: "any" });
    expect(next.layouts[0].mats.length).toBe(1);
  });
});

describe.each(["nesting", "rows"] as const)("pack selection (%s)", (algorithm) => {
  /** One mat with a fixed obstacle at its top-left and three scattered selected rects. */
  function setup() {
    const p = emptyProject();
    p.nodes = [rect("fixed", 4, 4, RED), rect("a", 2, 2, RED), rect("b", 3, 1, RED), rect("c", 1, 3, BLUE)];
    const mat = p.layouts[0].mats[0];
    const other = newMat("Other", null);
    p.layouts[0].mats.push(other);
    const at = (id: string, node: string, x: number, y: number, matId = mat.id) => ({
      id,
      node_id: node,
      mat_id: matId,
      x,
      y,
      rotation: 0,
      flipped: false,
    });
    p.layouts[0].instances = [
      at("f", "fixed", 0.25, 0.25),
      at("ia", "a", 9, 9),
      at("ib", "b", 6, 10),
      at("ic", "c", 10, 5),
      at("io", "a", 1, 1, other.id),
    ];
    return p;
  }

  function pack(p: Project, ids: string[], options: Partial<PackSelectionOptions> = {}) {
    let result = { packed: 0, unfit: 0 };
    const next = produce(p, (d) => {
      result = packSelection(d, d.layouts[0].id, d.layouts[0].mats[0].id, ids, undefined, {
        ...DEFAULT_PACK_OPTIONS,
        algorithm,
        ...options,
      });
    });
    return { next, result };
  }

  it("packs the selection on the mat around unselected pieces", () => {
    const p = setup();
    const { next, result } = pack(p, ["ia", "ib", "ic", "io"]);
    expect(result).toEqual({ packed: 3, unfit: 0 });
    const list = next.layouts[0].instances;
    // Unselected and other-mat instances stay put; nothing changes mats.
    expect(list.find((i) => i.id === "f")).toEqual(p.layouts[0].instances[0]);
    expect(list.find((i) => i.id === "io")).toEqual(p.layouts[0].instances[4]);
    expect(list.map((i) => i.mat_id)).toEqual(p.layouts[0].instances.map((i) => i.mat_id));
    expect(next.layouts[0].mats.length).toBe(2);
    expectPacked(next);
  });

  it("keeps rotation and flip with fixed rotation", () => {
    const p = setup();
    const ib = p.layouts[0].instances.find((i) => i.id === "ib")!;
    ib.rotation = 90;
    ib.flipped = true;
    const { next } = pack(p, ["ia", "ib"], { rotation: "fixed" });
    const moved = next.layouts[0].instances.find((i) => i.id === "ib")!;
    expect(moved.rotation).toBe(90);
    expect(moved.flipped).toBe(true);
    expectPacked(next);
  });

  it("leaves pieces that don't fit where they were", () => {
    const p = setup();
    p.nodes.push(rect("huge", 20, 20, RED));
    p.layouts[0].instances.push({
      id: "ih",
      node_id: "huge",
      mat_id: p.layouts[0].mats[0].id,
      x: 0,
      y: 0,
      rotation: 0,
      flipped: false,
    });
    const { next, result } = pack(p, ["ia", "ih"]);
    expect(result).toEqual({ packed: 1, unfit: 1 });
    expect(next.layouts[0].instances.find((i) => i.id === "ih")).toEqual(p.layouts[0].instances.at(-1));
  });
});
