import { describe, expect, it } from "vitest";
import type { Action } from "../generated/Action";
import type { Node } from "../generated/Node";
import { isAutoPlaceable } from "./autoplace";
import { layoutGeometry, unitColor, unplacedUnits, visibleUnits } from "./layout";
import { palette, paletteName } from "./palette";
import { emptyProject, newMat } from "./project";
import { IDENTITY_TRANSFORM } from "./view";

function rect(id: string, color: string, action: Action = "cut", name = id): Node {
  return {
    kind: "piece",
    id,
    name,
    path: "M0 0 L1 0 L1 1 L0 1 Z",
    color,
    filled: false,
    image: null,
    action,
    canvas_transform: IDENTITY_TRANSFORM,
  };
}

function attachment(id: string, children: Node[]): Node {
  return { kind: "group", id, name: id, attached: true, canvas_transform: IDENTITY_TRANSFORM, children };
}

describe("palette", () => {
  it("names colors by their palette pieces, first one winning", () => {
    const nodes = [
      rect("a", "#FF0000", "palette", " Cherry "),
      rect("b", "#ff0000", "palette", "Red"),
      rect("c", "#00ff00", "cut"),
      rect("d", "#0000ff", "palette", ""),
    ];
    expect(palette(nodes)).toEqual([
      { color: "#ff0000", name: "Cherry" },
      { color: "#0000ff", name: "#0000ff" },
    ]);
    expect(paletteName(nodes, "#FF0000")).toBe("Cherry");
    expect(paletteName(nodes, "#00ff00")).toBeNull();
    expect(paletteName(nodes, null)).toBeNull();
  });
});

describe("pieces hidden in layouts", () => {
  it("leaves none and palette pieces out of layouts", () => {
    const p = emptyProject();
    const mat = newMat("Mat 1", null);
    p.layouts[0].mats.push(mat);
    p.nodes = [
      rect("none", "#111111", "none"),
      rect("swatch", "#ff0000", "palette"),
      rect("cut", "#ff0000"),
      attachment("att", [rect("in-cut", "#0000ff"), rect("in-none", "#00ff00", "none")]),
      attachment("hidden", [rect("h1", "#00ff00", "none"), rect("h2", "#00ff00", "palette")]),
    ];
    expect(visibleUnits(p.nodes).map((u) => u.id)).toEqual(["cut", "att"]);
    expect(unplacedUnits(p, p.layouts[0]).map((u) => u.id)).toEqual(["cut", "att"]);
    expect(isAutoPlaceable(p.nodes[0])).toBe(false);
    expect(unitColor(p.nodes[3])).toBe("#0000ff");

    p.layouts[0].instances = ["none", "att"].map((node_id) => ({
      id: `i-${node_id}`,
      node_id,
      mat_id: mat.id,
      x: 1,
      y: 1,
      rotation: 0,
      flipped: false,
    }));
    const geometry = layoutGeometry(p, p.layouts[0]);
    expect([...geometry.keys()]).toEqual(["i-att"]);
    expect(geometry.get("i-att")!.shapes.map((s) => s.piece.id)).toEqual(["in-cut"]);
  });
});
