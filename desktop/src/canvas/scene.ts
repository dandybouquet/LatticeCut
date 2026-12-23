import type { Action } from "../generated/Action";
import type { CutSettings } from "../generated/CutSettings";
import type { Layout } from "../generated/Layout";
import type { Mat } from "../generated/Mat";
import type { PieceImage } from "../generated/PieceImage";
import type { Project } from "../generated/Project";
import type { Bounds } from "../geometry/bounds";
import { shapeHitsRect } from "../geometry/intersect";
import type { Matrix } from "../geometry/matrix";
import { flatten } from "../geometry/path";
import {
  DEFAULT_CUT_SETTINGS,
  duplicateInstances,
  layoutGeometry,
  parseCopyId,
  transformInstances,
} from "../model/layout";
import { isAncestorOrSelf, pickTarget, pieces, removeNodes, topLevel } from "../model/tree";
import { canvasGeometry, duplicateNodes, transformNodes } from "../model/view";
import type { useDocument } from "../stores/document";

type Doc = ReturnType<typeof useDocument>;

/** One path to draw. */
export interface Shape {
  key: string;
  /** Selectable item the shape belongs to. */
  itemId: string;
  path: string;
  /** The piece's one color: its fill when `filled`, else its outline. */
  color: string;
  /** Drawn filled (fill only), rather than as an outline. */
  filled: boolean;
  /** Picture drawn inside the shape, if any. */
  image: PieceImage | null;
  action: Action;
  matrix: Matrix;
  selected: boolean;
  /** A symmetric copy, drawn faded. */
  ghost?: boolean;
}

/**
 * What a canvas stage edits: the free-form canvas (items are nodes) or one
 * mat of a layout (items are instances). The stage handles pointer input and
 * delegates selection and transforms here.
 */
export interface Scene {
  kind: "canvas" | "layout";
  shapes: Shape[];
  /** Selected item ids to transform, without nested duplicates. */
  selected: string[];
  bounds(id: string): Bounds | null;
  /**
   * Click on an item: toggle with `additive`, else select it unless already
   * selected. Returns the ids a drag starting here should move.
   */
  click(itemId: string, additive: boolean): string[];
  /**
   * A click on an already selected item that didn't drag: lets nested
   * scenes step into the selected group. Optional.
   */
  clickSelected?: (itemId: string) => void;
  selectRect(rect: Bounds, additive: boolean): void;
  selectAll(): void;
  clear(): void;
  /**
   * Captures the current state; the returned function applies a world-space
   * change to items on a draft (used for drags and toolbar actions).
   */
  transformer(): (draft: Project, ids: string[], delta: Matrix) => void;
  remove(draft: Project, ids: string[]): void;
  /** Copies items on a draft, returning the new ids. */
  duplicate(draft: Project, ids: string[]): string[];
  select(ids: string[]): void;
  /** Whether items may be scaled. */
  canScale: boolean;
  /** Whether items may be flipped. */
  canFlip: boolean;
}

function toggle(list: string[], id: string): string[] {
  return list.includes(id) ? list.filter((s) => s !== id) : [...list, id];
}

/** The free-form canvas: every piece, with groups selectable from the tree. */
export function canvasScene(doc: Doc): Scene {
  const project = doc.project;
  const geometry = canvasGeometry(project);
  const sel = doc.selection;
  const isSelected = (id: string) => sel.some((s) => isAncestorOrSelf(project, s, id));
  const all = pieces(project.nodes);
  return {
    kind: "canvas",
    shapes: all.map((p) => ({
      key: p.id,
      itemId: p.id,
      path: p.path,
      color: p.color,
      filled: p.filled,
      image: p.image,
      action: p.action,
      matrix: geometry.world.get(p.id)!,
      selected: sel.length > 0 && isSelected(p.id),
    })),
    selected: topLevel(project, sel),
    bounds: (id) => geometry.bounds.get(id) ?? null,
    click(id, additive) {
      const target = pickTarget(project, sel, id);
      if (additive) doc.select(toggle(doc.selection, target));
      else if (!isSelected(id)) {
        doc.select([target]);
        return [target];
      }
      return topLevel(project, sel);
    },
    clickSelected(id) {
      // Step one level into the selected group under the cursor.
      const target = pickTarget(project, sel, id);
      if (!sel.includes(target)) doc.select([target]);
    },
    selectRect(rect, additive) {
      const hits = all.filter((p) => shapeHitsRect(flatten(p.path), geometry.world.get(p.id)!, rect));
      const base = additive ? doc.selection : [];
      doc.select([...base, ...hits.map((p) => pickTarget(project, base, p.id))]);
    },
    selectAll: () => doc.select(project.nodes.map((n) => n.id)),
    clear: () => doc.select([]),
    transformer: () => (draft, ids, delta) => transformNodes(draft, geometry, ids, delta),
    remove: (draft, ids) => removeNodes(draft, ids),
    duplicate: (draft, ids) => duplicateNodes(draft, geometry, ids),
    select: (ids) => doc.select(ids),
    canScale: true,
    canFlip: true,
  };
}

/**
 * One mat of a layout: the instances on it. On a symmetric mat, the copies
 * (keyed by `copyId`) are drawn but can't be selected or moved: they
 * follow their instance.
 */
export function layoutScene(doc: Doc, layout: Layout, mat: Mat, app: CutSettings = DEFAULT_CUT_SETTINGS): Scene {
  const geometry = layoutGeometry(doc.project, layout, app);
  const onMat = [...geometry.values()].filter((g) => g.instance.mat_id === mat.id);
  const originals = onMat.filter((g) => !g.copyOf);
  const sel = new Set(doc.layoutSelection);
  const sourceOf = (id: string) => parseCopyId(id).id;
  const selectedOnMat = () => doc.layoutSelection.filter((id) => originals.some((g) => g.instance.id === id));
  const draftLayout = (draft: Project) => draft.layouts.find((l) => l.id === layout.id);
  return {
    kind: "layout",
    shapes: onMat.flatMap((g) =>
      g.shapes.map((s) => ({
        key: `${g.instance.id}/${s.piece.id}`,
        itemId: g.instance.id,
        path: s.piece.path,
        color: s.piece.color,
        filled: s.piece.filled,
        image: s.piece.image,
        action: s.piece.action,
        matrix: s.matrix,
        selected: sel.has(g.copyOf?.id ?? g.instance.id),
        ghost: !!g.copyOf,
      })),
    ),
    selected: selectedOnMat(),
    bounds: (id) => geometry.get(id)?.bounds ?? null,
    click(id, additive) {
      if (parseCopyId(id).turn) return [];
      if (additive) {
        doc.selectInstances(toggle(doc.layoutSelection, id));
        return [];
      }
      if (sel.has(id)) return selectedOnMat();
      doc.selectInstances([id]);
      return [id];
    },
    selectRect(rect, additive) {
      const hits = originals
        .filter((g) => g.shapes.some((s) => shapeHitsRect(flatten(s.piece.path), s.matrix, rect)))
        .map((g) => g.instance.id);
      doc.selectInstances([...new Set([...(additive ? doc.layoutSelection : []), ...hits])]);
    },
    selectAll: () => doc.selectInstances(originals.map((g) => g.instance.id)),
    clear: () => doc.selectInstances([]),
    transformer: () => (draft, ids, delta) => {
      const l = draftLayout(draft);
      // Only instances move; their copies follow.
      if (l)
        transformInstances(
          l,
          ids.filter((id) => !parseCopyId(id).turn),
          delta,
        );
    },
    remove(draft, ids) {
      const l = draftLayout(draft);
      const set = new Set(ids.map(sourceOf));
      if (l) l.instances = l.instances.filter((i) => !set.has(i.id));
    },
    duplicate(draft, ids) {
      const l = draftLayout(draft);
      return l ? duplicateInstances(l, [...new Set(ids.map(sourceOf))]) : [];
    },
    select: (ids) => doc.selectInstances([...new Set(ids.map(sourceOf))]),
    canScale: false,
    canFlip: true,
  };
}

/**
 * Shapes to look at, not edit (print and cut previews): nothing selects and
 * nothing moves. Items are grouped by `itemId` for fitting the view.
 */
export function staticScene(shapes: Shape[], bounds: (id: string) => Bounds | null = () => null): Scene {
  const none = () => [];
  return {
    kind: "layout",
    shapes,
    selected: [],
    bounds,
    click: none,
    selectRect: () => {},
    selectAll: () => {},
    clear: () => {},
    transformer: () => () => {},
    remove: () => {},
    duplicate: none,
    select: () => {},
    canScale: false,
    canFlip: false,
  };
}

/** The pieces on one mat, to look at (see {@link staticScene}). */
export function matPreviewScene(
  project: Project,
  layout: Layout,
  mat: Mat,
  app: CutSettings = DEFAULT_CUT_SETTINGS,
): Scene {
  const geometry = layoutGeometry(project, layout, app);
  const onMat = [...geometry.values()].filter((g) => g.instance.mat_id === mat.id);
  return staticScene(
    onMat.flatMap((g) =>
      g.shapes.map((s) => ({
        key: `${g.instance.id}/${s.piece.id}`,
        itemId: g.instance.id,
        path: s.piece.path,
        color: s.piece.color,
        filled: s.piece.filled,
        image: s.piece.image,
        action: s.piece.action,
        matrix: s.matrix,
        selected: false,
      })),
    ),
    (id) => geometry.get(id)?.bounds ?? null,
  );
}
