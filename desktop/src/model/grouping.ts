import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import { fromTransform, IDENTITY, invert, multiply, toTransform } from "../geometry/matrix";
import { newId } from "./project";
import { isGroup, locate, topLevel, walk } from "./tree";
import { IDENTITY_TRANSFORM, type ViewGeometry } from "./view";

/** "Group N" with N one more than the number of groups. */
function nextGroupName(project: Project): string {
  let n = 0;
  walk(project.nodes, (node) => void (isGroup(node) && n++));
  return `Group ${n + 1}`;
}

/**
 * Wraps nodes (on a draft) in a new group, inserted where the first of them
 * is in display order. Nodes keep their canvas positions: each one's
 * transform is rewritten relative to the new group, using `geometry` from
 * before the edit. Returns the new group's id, or null if nothing was
 * grouped.
 *
 * Layout instances follow automatically when the store normalizes layouts:
 * a new attachment takes over its pieces' instances.
 */
export function groupNodes(draft: Project, geometry: ViewGeometry, ids: string[], attached: boolean): string | null {
  const top = topLevel(draft, ids);
  if (!top.length) return null;
  const first = locate(draft.nodes, top[0])!;
  const dest = first.siblings;
  const parentWorld = first.parent ? geometry.world.get(first.parent.id)! : IDENTITY;
  let index = first.index;

  const nodes: Node[] = [];
  for (const id of top) {
    const hit = locate(draft.nodes, id)!;
    if (hit.siblings === dest && hit.index < index) index--;
    hit.siblings.splice(hit.index, 1);
    const world = geometry.world.get(id)!;
    hit.node.canvas_transform = toTransform(multiply(invert(parentWorld), world));
    nodes.push(hit.node);
  }

  const group: Node = {
    kind: "group",
    id: newId(),
    name: nextGroupName(draft),
    attached,
    canvas_transform: IDENTITY_TRANSFORM,
    children: nodes,
  };
  dest.splice(index, 0, group);
  return group.id;
}

/**
 * Replaces groups (on a draft) with their children, keeping positions: the
 * group's transform is folded into each child's. Returns the ids of the
 * children that took the groups' places.
 */
export function ungroupNodes(draft: Project, ids: string[]): string[] {
  const out: string[] = [];
  for (const id of topLevel(draft, ids)) {
    const hit = locate(draft.nodes, id);
    if (!hit || !isGroup(hit.node)) continue;
    const group = fromTransform(hit.node.canvas_transform);
    const children = hit.node.children;
    for (const child of children) {
      child.canvas_transform = toTransform(multiply(group, fromTransform(child.canvas_transform)));
      out.push(child.id);
    }
    hit.siblings.splice(hit.index, 1, ...children);
  }
  return out;
}
