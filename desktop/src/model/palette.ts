import { isDraft } from "immer";
import type { Action } from "../generated/Action";
import type { Node } from "../generated/Node";
import { pieces, walk } from "./tree";

/** Whether pieces with `action` are left out of layouts. Matches `Action::is_hidden_in_layout` in Rust. */
export function hiddenInLayout(action: Action): boolean {
  return action === "none" || action === "palette";
}

/** Whether `unit` has a piece that layouts show. */
export function showsInLayout(unit: Node): boolean {
  return pieces([unit]).some((p) => !hiddenInLayout(p.action));
}

export interface PaletteEntry {
  /** Lowercase `#rrggbb`. */
  color: string;
  name: string;
}

const cache = new WeakMap<Node[], PaletteEntry[]>();

/**
 * The file's palette: each palette piece's color, named by the piece, in
 * tree order. Where several name the same color, the first wins.
 */
export function palette(nodes: Node[]): PaletteEntry[] {
  const hit = isDraft(nodes) ? undefined : cache.get(nodes);
  if (hit) return hit;
  const seen = new Set<string>();
  const out: PaletteEntry[] = [];
  walk(nodes, (n) => {
    if (n.kind !== "piece" || n.action !== "palette") return;
    const color = n.color.toLowerCase();
    if (seen.has(color)) return;
    seen.add(color);
    out.push({ color, name: n.name.trim() || color });
  });
  if (!isDraft(nodes)) cache.set(nodes, out);
  return out;
}

/** The palette name of `color`, if the file names it. */
export function paletteName(nodes: Node[], color: string | null | undefined): string | null {
  if (!color) return null;
  const c = color.toLowerCase();
  return palette(nodes).find((e) => e.color === c)?.name ?? null;
}
