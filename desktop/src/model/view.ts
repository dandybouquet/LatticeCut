import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import type { Transform } from "../generated/Transform";
import { type Bounds, transformedBounds, union } from "../geometry/bounds";
import { fromTransform, IDENTITY, invert, type Matrix, multiply, toTransform, translation } from "../geometry/matrix";
import { flatten } from "../geometry/path";
import { cloneNode, isGroup, locate, topLevel } from "./tree";

export const IDENTITY_TRANSFORM: Transform = { x: 0, y: 0, rotation: 0, scale_x: 1, scale_y: 1 };

export interface ViewGeometry {
  /** Local-to-canvas matrix of each node. */
  world: Map<string, Matrix>;
  /** World matrix of each node's parent (identity at the top level). */
  parentWorld: Map<string, Matrix>;
  /** Canvas bounds of each node (a group's covers its descendants). */
  bounds: Map<string, Bounds | null>;
}

const cache = new WeakMap<Project, ViewGeometry>();

/** Canvas matrices and bounds of every node. Cached per project state. */
export function canvasGeometry(project: Project): ViewGeometry {
  const hit = cache.get(project);
  if (hit) return hit;
  const world = new Map<string, Matrix>();
  const parentWorld = new Map<string, Matrix>();
  const bounds = new Map<string, Bounds | null>();
  const visit = (nodes: Node[], parent: Matrix): (Bounds | null)[] =>
    nodes.map((node) => {
      const m = multiply(parent, fromTransform(node.canvas_transform));
      world.set(node.id, m);
      parentWorld.set(node.id, parent);
      const b = isGroup(node) ? union(visit(node.children, m)) : transformedBounds(flatten(node.path), m);
      bounds.set(node.id, b);
      return b;
    });
  visit(project.nodes, IDENTITY);
  const out = { world, parentWorld, bounds };
  // Only cache finished (frozen) states; drafts change underneath us.
  if (Object.isFrozen(project)) cache.set(project, out);
  return out;
}

/**
 * Applies a canvas-space transform `delta` to nodes (on a draft), using the
 * geometry of the state before the edit. Pass top-level ids only, so a node
 * isn't moved both directly and through its group.
 */
export function transformNodes(draft: Project, geometry: ViewGeometry, ids: string[], delta: Matrix): void {
  for (const id of ids) {
    const world = geometry.world.get(id);
    const parent = geometry.parentWorld.get(id);
    const hit = locate(draft.nodes, id);
    if (!world || !parent || !hit) continue;
    hit.node.canvas_transform = toTransform(multiply(invert(parent), multiply(delta, world)));
  }
}

/** A node copied on the canvas, with where it was. */
export interface ClipNode {
  /** The node as copied (frozen project state); pasting clones it. */
  node: Node;
  /** Its canvas world matrix when copied. */
  world: Matrix;
  /** Its canvas bounds when copied. */
  bounds: Bounds | null;
}

/** Top-level selected nodes with their canvas placement, for pasting later. */
export function copyNodes(project: Project, geometry: ViewGeometry, ids: string[]): ClipNode[] {
  const out: ClipNode[] = [];
  for (const id of topLevel(project, ids)) {
    const hit = locate(project.nodes, id);
    const world = geometry.world.get(id);
    if (hit && world) out.push({ node: hit.node, world, bounds: geometry.bounds.get(id) ?? null });
  }
  return out;
}

/**
 * Pastes copied nodes (on a draft) as new, independent nodes at the top of
 * group `parentId` (null: the top level), so they draw on top, where they
 * were on the canvas. Where a copy would land exactly on a node already
 * there, the paste moves down and right by `offset` until it doesn't.
 * `geometry` is from before the edit. Returns the new ids.
 */
export function pasteNodes(
  draft: Project,
  geometry: ViewGeometry,
  clip: ClipNode[],
  parentId: string | null = null,
  offset = 0.25,
): string[] {
  const parent = parentId ? locate(draft.nodes, parentId)?.node : null;
  const siblings = parent && isGroup(parent) ? parent.children : draft.nodes;
  const toParent = invert((parent && geometry.world.get(parent.id)) || IDENTITY);
  const existing = [...geometry.bounds.values()].filter((b): b is Bounds => !!b);
  const near = (a: number, b: number) => Math.abs(a - b) < 1e-6;
  const covered = (shift: number) =>
    clip.some(
      ({ bounds: c }) =>
        c &&
        existing.some(
          (b) =>
            near(b.minX, c.minX + shift) &&
            near(b.minY, c.minY + shift) &&
            near(b.maxX, c.maxX + shift) &&
            near(b.maxY, c.maxY + shift),
        ),
    );
  let shift = 0;
  for (let n = 0; n < 1000 && covered(shift); n++) shift += offset;
  const copies = clip.map(({ node, world }) => {
    const copy = cloneNode(node);
    copy.canvas_transform = toTransform(multiply(toParent, multiply(translation(shift, shift), world)));
    return copy;
  });
  siblings.splice(0, 0, ...copies);
  return copies.map((c) => c.id);
}

/**
 * Copies nodes and their subtrees (on a draft), each right after its
 * original in the same group and offset a little on the canvas so the copy
 * is visible. `geometry` is from before the edit. Returns the copies' ids.
 */
export function duplicateNodes(draft: Project, geometry: ViewGeometry, ids: string[], offset = 0.25): string[] {
  const created: string[] = [];
  const delta = translation(offset, offset);
  for (const id of topLevel(draft, ids)) {
    const world = geometry.world.get(id);
    const parent = geometry.parentWorld.get(id);
    const hit = locate(draft.nodes, id);
    if (!world || !parent || !hit) continue;
    const copy = cloneNode(hit.node);
    copy.canvas_transform = toTransform(multiply(invert(parent), multiply(delta, world)));
    hit.siblings.splice(hit.index + 1, 0, copy);
    created.push(copy.id);
  }
  return created;
}
