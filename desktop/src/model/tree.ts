import type { Group } from "../generated/Group";
import type { Node } from "../generated/Node";
import type { Piece } from "../generated/Piece";
import type { Project } from "../generated/Project";
import { newId } from "./project";

export type GroupNode = { kind: "group" } & Group;
export type PieceNode = { kind: "piece" } & Piece;

export function isGroup(node: Node): node is GroupNode {
  return node.kind === "group";
}

export function children(node: Node): Node[] {
  return isGroup(node) ? node.children : [];
}

export interface Located {
  node: Node;
  /** Parent group, or null at the top level. */
  parent: GroupNode | null;
  /** The list holding the node (parent's children or the project's nodes). */
  siblings: Node[];
  index: number;
}

/** Calls `visit` for every node, depth first in display order. */
export function walk(
  nodes: Node[],
  visit: (node: Node, parent: GroupNode | null) => void,
  parent: GroupNode | null = null,
): void {
  for (const node of nodes) {
    visit(node, parent);
    if (isGroup(node)) walk(node.children, visit, node);
  }
}

export function locate(nodes: Node[], id: string, parent: GroupNode | null = null): Located | null {
  for (let index = 0; index < nodes.length; index++) {
    const node = nodes[index];
    if (node.id === id) return { node, parent, siblings: nodes, index };
    if (isGroup(node)) {
      const hit = locate(node.children, id, node);
      if (hit) return hit;
    }
  }
  return null;
}

export function findNode(project: Project, id: string): Node | null {
  return locate(project.nodes, id)?.node ?? null;
}

/** Map of node id to parent id (null at top level). */
export function parentMap(project: Project): Map<string, string | null> {
  const out = new Map<string, string | null>();
  walk(project.nodes, (node, parent) => out.set(node.id, parent?.id ?? null));
  return out;
}

/** Ids of `node` and all its descendants. */
export function subtreeIds(node: Node): string[] {
  const out = [node.id];
  walk(children(node), (n) => out.push(n.id));
  return out;
}

/** All pieces under `nodes`, depth first. */
export function pieces(nodes: Node[]): PieceNode[] {
  const out: PieceNode[] = [];
  walk(nodes, (n) => {
    if (n.kind === "piece") out.push(n);
  });
  return out;
}

/** Drops ids whose ancestor is also in `ids`, keeping display order. */
export function topLevel(project: Project, ids: Iterable<string>): string[] {
  const set = new Set(ids);
  const parents = parentMap(project);
  const out: string[] = [];
  walk(project.nodes, (node) => {
    if (!set.has(node.id)) return;
    for (let p = parents.get(node.id); p; p = parents.get(p)) {
      if (set.has(p)) return;
    }
    out.push(node.id);
  });
  return out;
}

/**
 * The group a canvas paste goes into, or null for the top level: the
 * top-most selected group (shallowest, then first in the tree); with no group
 * selected, the parent of the top-most selected piece.
 */
export function pasteParent(project: Project, selection: string[]): string | null {
  const parents = parentMap(project);
  const depth = (id: string) => {
    let d = 0;
    for (let p = parents.get(id); p; p = parents.get(p)) d++;
    return d;
  };
  const ordered: Node[] = [];
  const set = new Set(selection);
  walk(project.nodes, (n) => void (set.has(n.id) && ordered.push(n)));
  const topMost = (nodes: Node[]) =>
    nodes.reduce<Node | null>((best, n) => (!best || depth(n.id) < depth(best.id) ? n : best), null);
  const group = topMost(ordered.filter(isGroup));
  if (group) return group.id;
  const piece = topMost(ordered);
  return piece ? (parents.get(piece.id) ?? null) : null;
}

/**
 * Replaces the children of any group (with two or more children) that are
 * all in `ids` with the group itself, innermost groups first, so selecting
 * every part of a group selects the group.
 */
export function collapseToGroups(project: Project, ids: string[]): string[] {
  const set = new Set(ids);
  const visit = (nodes: Node[]) => {
    for (const node of nodes) {
      if (!isGroup(node)) continue;
      visit(node.children);
      if (node.children.length >= 2 && node.children.every((c) => set.has(c.id))) {
        for (const c of node.children) set.delete(c.id);
        set.add(node.id);
      }
    }
  };
  visit(project.nodes);
  return [...set];
}

/** Whether `ancestorId` is `id` or one of its ancestors. */
export function isAncestorOrSelf(project: Project, ancestorId: string, id: string): boolean {
  const parents = parentMap(project);
  for (let cur: string | null | undefined = id; cur; cur = parents.get(cur)) {
    if (cur === ancestorId) return true;
  }
  return false;
}

/**
 * Removes nodes and their subtrees. Their layout instances are dropped by
 * `normalizeLayouts`, which the document store runs after every edit.
 */
export function removeNodes(project: Project, ids: Iterable<string>): void {
  for (const id of topLevel(project, ids)) {
    const hit = locate(project.nodes, id);
    if (hit) hit.siblings.splice(hit.index, 1);
  }
}

/** A deep copy of `node` with fresh ids throughout. Safe on drafts. */
export function cloneNode(node: Node): Node {
  const base = { id: newId(), canvas_transform: { ...node.canvas_transform } };
  if (isGroup(node)) return { ...node, ...base, children: node.children.map(cloneNode) };
  return { ...node, ...base, image: node.image && { ...node.image, matrix: [...node.image.matrix] } };
}

/** Where to drop a node in the tree. */
export interface DropTarget {
  /** Group to insert into, or null for the top level. */
  parentId: string | null;
  /** Position among the parent's children (before removal of the moved nodes). */
  index: number;
}

/**
 * Moves nodes to `target`, keeping their relative order. Refuses (returns
 * false) to move a node into itself or its own descendants.
 *
 * Transforms are left as they are; callers that need world positions kept
 * across a reparent adjust them separately.
 */
export function moveNodes(project: Project, ids: string[], target: DropTarget): boolean {
  const moving = topLevel(project, ids);
  if (!moving.length) return false;
  if (target.parentId && moving.some((id) => isAncestorOrSelf(project, id, target.parentId!))) return false;

  const dest = target.parentId ? locate(project.nodes, target.parentId) : null;
  if (target.parentId && (!dest || !isGroup(dest.node))) return false;
  const destList = dest ? (dest.node as GroupNode).children : project.nodes;

  // Nodes before the insertion point in the same list shift it left.
  let index = target.index;
  const detached: Node[] = [];
  for (const id of moving) {
    const hit = locate(project.nodes, id)!;
    if (hit.siblings === destList && hit.index < index) index--;
    hit.siblings.splice(hit.index, 1);
    detached.push(hit.node);
  }
  destList.splice(Math.max(0, Math.min(index, destList.length)), 0, ...detached);
  return true;
}

/** Ids from the top-level node down to `id` (inclusive), or [] if absent. */
export function ancestry(project: Project, id: string): string[] {
  const parents = parentMap(project);
  if (!parents.has(id)) return [];
  const out: string[] = [];
  for (let cur: string | null | undefined = id; cur; cur = parents.get(cur)) out.unshift(cur);
  return out;
}

/**
 * Which node a click on piece `pieceId` picks, given the current selection,
 * the way Inkscape does: with nothing selected inside it, the top-level node
 * holding the piece. Once a group is selected, a click inside it picks the
 * child of that group under the cursor, and further clicks pick siblings at
 * that same depth.
 */
export function pickTarget(project: Project, selection: string[], pieceId: string): string {
  const chain = ancestry(project, pieceId);
  if (!chain.length) return pieceId;
  const parents = parentMap(project);
  // Groups the user has "entered": selected groups, and parents of selected nodes.
  const open = new Set<string>();
  for (const id of selection) {
    const node = findNode(project, id);
    if (node && isGroup(node)) open.add(id);
    const p = parents.get(id);
    if (p) open.add(p);
  }
  // Deepest node in the chain whose parent is open (top level is always open).
  let pick = chain[0];
  for (let i = 1; i < chain.length; i++) {
    if (open.has(chain[i - 1])) pick = chain[i];
  }
  return pick;
}
