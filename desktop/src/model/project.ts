import type { Layout } from "../generated/Layout";
import type { Mat } from "../generated/Mat";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import type { PieceNode } from "./tree";

const IDENTITY = { x: 0, y: 0, rotation: 0, scale_x: 1, scale_y: 1 };

export function newId(): string {
  return crypto.randomUUID();
}

/** A layout with one empty, uncolored mat, matching `Layout::new` in Rust. */
export function newLayout(name: string): Layout {
  return { id: newId(), name, cut_settings: {}, mats: [newMat("Mat 1", null)], instances: [] };
}

export function newMat(name: string, color: string | null): Mat {
  return {
    id: newId(),
    name,
    color,
    image: null,
    cut_settings: {},
    completed: false,
    symmetry: "none",
  };
}

/** An empty project, matching `Project::new()` in Rust. */
export function emptyProject(): Project {
  return { format: "latticecut", schema_version: 1, cut_settings: {}, nodes: [], layouts: [newLayout("Layout 1")] };
}

/**
 * A small sample project for the browser preview (no backend to import SVGs):
 * a box attachment with score lines, a tag and a guide.
 */
export function demoProject(): Project {
  const project = emptyProject();
  const red = newMat("Mat 1", "#d03030");
  const blue = newMat("Mat 2", "#3060d0");
  const piece = (
    name: string,
    path: string,
    color: string,
    action: "cut" | "score" | "guide",
    x: number,
    y: number,
  ): PieceNode => ({
    kind: "piece",
    id: newId(),
    name,
    path,
    color,
    filled: action === "cut",
    action,
    canvas_transform: { ...IDENTITY, x, y },
    image: null,
  });
  const box: Node = {
    kind: "group",
    id: newId(),
    name: "Box",
    attached: true,
    canvas_transform: IDENTITY,
    children: [
      piece("Box outline", "M0 1 L1 1 L1 0 L3 0 L3 1 L4 1 L4 3 L3 3 L3 4 L1 4 L1 3 L0 3 Z", "#d03030", "cut", 1, 1),
      piece("Score left", "M0 0 L0 2", "#d03030", "score", 2, 2),
      piece("Score right", "M0 0 L0 2", "#d03030", "score", 4, 2),
    ],
  };
  const tag = piece(
    "Tag",
    "M0.5 0 L2 0 C2.3 0 2.5 0.2 2.5 0.5 L2.5 1 C2.5 1.3 2.3 1.5 2 1.5 L0.5 1.5 L0 0.75 Z",
    "#3060d0",
    "cut",
    6.5,
    1.5,
  );
  const guide = piece("Guide line", "M0 0 L9 0", "#888888", "guide", 0.5, 5.5);
  // Print then cut: an "F" (so mirroring shows) printed on both sides, and a
  // square printed on the back only.
  const label: Node = {
    ...piece("Label", "M0 0 L1.5 0 L1.5 1.5 L0 1.5 Z", "#000000", "guide", 7, 3),
    action: "print",
    image: {
      href: `data:image/svg+xml,${encodeURIComponent(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#ffd54a"/><path d="M3 2h5v1.5H4.5V5H7v1.5H4.5V8H3z" fill="#222"/></svg>',
      )}`,
      width: 1.5,
      height: 1.5,
      matrix: [1, 0, 0, 1, 0, 0],
    },
  };
  const mark: Node = {
    ...piece("Back mark", "M0 0 L0.8 0 L0.8 0.8 L0 0.8 Z", "#22aa77", "guide", 9, 3.3),
    action: "print_back",
    filled: true,
  };
  project.nodes = [box, tag, guide, label, mark];
  const layout = project.layouts[0];
  layout.mats = [red, blue];
  layout.instances = [
    { id: newId(), node_id: box.id, mat_id: red.id, x: 1, y: 1, rotation: 0, flipped: false },
    { id: newId(), node_id: tag.id, mat_id: blue.id, x: 1, y: 1, rotation: 0, flipped: false },
    { id: newId(), node_id: tag.id, mat_id: blue.id, x: 1, y: 3, rotation: 0, flipped: false },
    { id: newId(), node_id: label.id, mat_id: red.id, x: 6, y: 1, rotation: 0, flipped: false },
    { id: newId(), node_id: mark.id, mat_id: red.id, x: 6, y: 3, rotation: 0, flipped: false },
  ];
  return project;
}
