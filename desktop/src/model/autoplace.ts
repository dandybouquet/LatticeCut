import type { CutSettings } from "../generated/CutSettings";
import type { Instance } from "../generated/Instance";
import type { Mat } from "../generated/Mat";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import type { Size } from "../generated/Size";
import type { Bounds } from "../geometry/bounds";
import { apply, multiply, rotation, type Vec } from "../geometry/matrix";
import { flatten } from "../geometry/path";
import {
  DEFAULT_CUT_SETTINGS,
  instanceMatrix,
  layoutGeometry,
  matCutSettings,
  symmetryCenter,
  symmetryTurns,
  unitColor,
  unitOrigin,
  unplacedUnits,
  usableArea,
  visibleUnits,
} from "./layout";
import {
  type PackBin,
  type PackItem,
  type PackOrientation,
  type Poly,
  packNesting,
  packRows,
  polysBounds,
} from "./nesting";
import { hiddenInLayout } from "./palette";
import { newId, newMat } from "./project";
import { pieces } from "./tree";
import { canvasGeometry, type ViewGeometry } from "./view";

/** Which rotations Auto Place may use. */
export type AutoPlaceRotation = "fixed" | "90" | "any";

/** How Auto Place packs. */
export type AutoPlaceAlgorithm = "nesting" | "rows";

/** Auto Place settings, chosen in its dialog. */
export interface AutoPlaceOptions {
  /** Packer: real outlines nested together, or bounding boxes in rows. */
  algorithm: AutoPlaceAlgorithm;
  /** Copies of every unit placed. */
  copies: number;
  /** One set of mats per color, or every piece on the same (uncolored) mats. */
  separateColors: boolean;
  /** Unrotated only, any quarter turn, or any angle. */
  rotation: AutoPlaceRotation;
  /** Minimum gap between pieces, inches. */
  padding: number;
  /** Keep mats and placed items as they are and place only unplaced units; otherwise rebuild every mat. */
  keepExisting: boolean;
}

export const DEFAULT_AUTO_PLACE_OPTIONS: AutoPlaceOptions = {
  algorithm: "nesting",
  copies: 1,
  separateColors: true,
  rotation: "90",
  padding: 0.12,
  keepExisting: true,
};

export interface AutoPlaceResult {
  /** Instances created. */
  placed: number;
  /** Mats created. */
  newMats: number;
  /** Mats removed (rebuilding). */
  removedMats: number;
  /** Instances too big for a mat, placed at a mat's top-left anyway. */
  oversize: number;
}

/**
 * Whether Auto Place places `unit`: a piece or attachment with something
 * other than guides (or pieces hidden in layouts) in it. Guides inside such
 * an attachment come along.
 */
export function isAutoPlaceable(unit: Node): boolean {
  return pieces([unit]).some((p) => p.action !== "guide" && !hiddenInLayout(p.action));
}

const sameColor = (a: string | null, b: string) => a?.toLowerCase() === b.toLowerCase();

/** Whether `mat` has symmetric copies, which Auto Place leaves alone. */
const isSymmetric = (mat: Mat) => (mat.symmetry ?? "none") !== "none";

/** Angle in (-180, 180], float noise rounded away. */
function normalizeAngle(deg: number): number {
  const r = ((deg % 360) + 360) % 360;
  const out = Math.round((r > 180 ? r - 360 : r) * 1e6) / 1e6;
  return Object.is(out, -0) ? 0 : out;
}

const clean = (v: number) => Math.round(v * 1e9) / 1e9;

/** `unit`'s outlines on a mat for an instance at (0, 0) with `angle` (and flipped, if so). */
function outline(unit: Node, canvas: ViewGeometry, origin: Vec, angle: number, flipped = false): Poly[] {
  const m = instanceMatrix({ id: "", node_id: unit.id, mat_id: "", x: 0, y: 0, rotation: angle, flipped }, origin);
  return pieces([unit])
    .filter((p) => !hiddenInLayout(p.action))
    .flatMap((p) => {
      const world = multiply(m, canvas.world.get(p.id)!);
      return flatten(p.path).map((line) => toPoly(line.map((q) => apply(world, q))));
    });
}

/** A polyline, closed if it ends where it starts. */
function toPoly(points: Vec[]): Poly {
  const a = points[0];
  const b = points[points.length - 1];
  return { points, closed: points.length > 2 && Math.abs(a.x - b.x) < 1e-9 && Math.abs(a.y - b.y) < 1e-9 };
}

/** The rotation (degrees) that gives the smallest bounding box, from the convex hull's edges. */
function minAreaAngle(polys: Poly[]): number {
  const hull = convexHull(polys.flatMap((p) => p.points));
  let best = { angle: 0, area: Infinity };
  for (let i = 0; i < hull.length; i++) {
    const a = hull[i];
    const b = hull[(i + 1) % hull.length];
    const angle = (-Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI;
    const m = rotation(angle);
    const box = polysBounds([{ points: hull.map((p) => apply(m, p)), closed: true }]);
    const area = box ? (box.maxX - box.minX) * (box.maxY - box.minY) : Infinity;
    if (area < best.area - 1e-9) best = { angle, area };
  }
  return best.angle;
}

/** Convex hull (monotone chain). */
function convexHull(points: Vec[]): Vec[] {
  const pts = [...points].sort((a, b) => a.x - b.x || a.y - b.y);
  if (pts.length < 3) return pts;
  const cross = (o: Vec, a: Vec, b: Vec) => (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
  const lower: Vec[] = [];
  for (const p of pts) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) <= 0) lower.pop();
    lower.push(p);
  }
  const upper: Vec[] = [];
  for (let i = pts.length - 1; i >= 0; i--) {
    const p = pts[i];
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], p) <= 0) upper.pop();
    upper.push(p);
  }
  return [...lower.slice(0, -1), ...upper.slice(0, -1)];
}

/** Angles to try for a unit. */
function anglesFor(unitPolys: () => Poly[], opts: Pick<AutoPlaceOptions, "rotation" | "algorithm">): number[] {
  const quarter = (a: number, turns: number) => Array.from({ length: turns }, (_, i) => a + 90 * i);
  let out: number[];
  if (opts.rotation === "fixed") out = [0];
  else if (opts.rotation === "90") out = opts.algorithm === "rows" ? [0, 90] : quarter(0, 4);
  else {
    const m = minAreaAngle(unitPolys());
    out =
      opts.algorithm === "rows" ? quarter(m, 2) : [...Array.from({ length: 24 }, (_, i) => i * 15), ...quarter(m, 4)];
  }
  const seen: number[] = [];
  for (const a of out.map(normalizeAngle)) if (!seen.some((s) => Math.abs(s - a) < 1e-6)) seen.push(a);
  return seen;
}

/** An item's size: its smallest bounding box area over the orientations tried. */
function itemArea(item: PackItem): number {
  return Math.min(
    ...item.orientations.map(({ polys }) => {
      const b = polysBounds(polys);
      return b ? (b.maxX - b.minX) * (b.maxY - b.minY) : 0;
    }),
  );
}

/**
 * Places units on mats, on a draft, as `opts` says:
 *
 * - Keeping existing mats, only units with no instance are placed, around
 *   what is already there: on mats of their color (any mat when colors
 *   aren't separated), then on empty uncolored mats, then on new mats.
 *   Mats marked as cut are left alone.
 * - Otherwise every mat is removed and every unit placed again on new mats.
 *
 * Mats with symmetry (see `Mat.symmetry`) are never filled or removed:
 * what is on them stays, and rebuilding places only units not on them.
 *
 * New mats are named after the largest unit on them (see {@link itemArea}).
 * Each placed unit gets `copies` instances. Units that are only guides,
 * attached or not, are skipped (see {@link isAutoPlaceable}).
 *
 * With `only` (unit ids), just those units are placed. Not keeping
 * existing still removes every mat (as above), so only they end up placed.
 */
export function autoPlace(
  project: Project,
  layoutId: string,
  app: CutSettings = DEFAULT_CUT_SETTINGS,
  options: AutoPlaceOptions = DEFAULT_AUTO_PLACE_OPTIONS,
  only?: ReadonlySet<string>,
): AutoPlaceResult {
  const result: AutoPlaceResult = { placed: 0, newMats: 0, removedMats: 0, oversize: 0 };
  const layout = project.layouts.find((l) => l.id === layoutId);
  if (!layout) return result;
  const opts: AutoPlaceOptions = {
    ...options,
    copies: Math.max(1, Math.floor(Number.isFinite(options.copies) ? options.copies : 1)),
    padding: Math.max(0, Number.isFinite(options.padding) ? options.padding : 0),
  };

  const symmetric = new Set(layout.mats.filter((m) => isSymmetric(m)).map((m) => m.id));
  const onSymmetric = new Set(layout.instances.filter((i) => symmetric.has(i.mat_id)).map((i) => i.node_id));
  const toPlace = (
    opts.keepExisting
      ? unplacedUnits(project, layout)
      : visibleUnits(project.nodes).filter((u) => !onSymmetric.has(u.id))
  ).filter((u) => isAutoPlaceable(u) && (!only || only.has(u.id)));
  if (!toPlace.length) return result;
  if (!opts.keepExisting) {
    result.removedMats = layout.mats.length - symmetric.size;
    layout.mats = layout.mats.filter((m) => symmetric.has(m.id));
    layout.instances = layout.instances.filter((i) => symmetric.has(i.mat_id));
  }

  const canvas = canvasGeometry(project);
  const geometry = layoutGeometry(project, layout, app);
  const groups = new Map<string, Node[]>();
  for (const u of toPlace) {
    const key = opts.separateColors ? unitColor(u).toLowerCase() : "";
    groups.set(key, [...(groups.get(key) ?? []), u]);
  }
  const newArea = usableArea(matCutSettings(project, layout, newMat("", null), app));

  for (const [color, units] of groups) {
    // Mats to fill, in order: matching mats, then empty uncolored ones to claim.
    const open = layout.mats.filter((m) => !symmetric.has(m.id) && (!opts.separateColors || sameColor(m.color, color)));
    const claimable = opts.separateColors
      ? layout.mats.filter(
          (m) => !symmetric.has(m.id) && m.color === null && !layout.instances.some((i) => i.mat_id === m.id),
        )
      : [];
    const mats: Mat[] = [...open, ...claimable];
    const bins: PackBin[] = mats.map((mat) => ({
      area: usableArea(matCutSettings(project, layout, mat, app)),
      obstacles: [...geometry.values()]
        .filter((g) => g.instance.mat_id === mat.id)
        .flatMap((g) =>
          g.shapes.flatMap((s) => flatten(s.piece.path).map((line) => toPoly(line.map((q) => apply(s.matrix, q))))),
        ),
    }));

    // One set of orientations per unit, shared by its copies.
    const items: PackItem[] = [];
    const itemUnits: Node[] = [];
    for (const unit of units) {
      const origin = unitOrigin(unit, canvas);
      if (!origin) continue;
      const orientations: PackOrientation[] = anglesFor(() => outline(unit, canvas, origin, 0), opts).map((angle) => ({
        angle,
        polys: outline(unit, canvas, origin, angle),
      }));
      for (let c = 0; c < opts.copies; c++) {
        items.push({ orientations });
        itemUnits.push(unit);
      }
    }
    if (!items.length) continue;

    const pack = opts.algorithm === "rows" ? packRows : packNesting;
    const { placements, binCount } = pack(items, bins, { newBin: newArea, padding: opts.padding });
    /** Per bin, its largest item (the first one placed on a tie). */
    const largest = new Map<number, { area: number; name: string }>();
    for (const p of placements) {
      const area = itemArea(items[p.item]);
      const best = largest.get(p.bin);
      if (!best || area > best.area + 1e-9) largest.set(p.bin, { area, name: itemUnits[p.item].name });
    }
    for (let i = mats.length; i < binCount; i++) {
      const top = largest.get(i);
      if (!top) continue;
      const mat = newMat(top.name.trim() || `Mat ${layout.mats.length + 1}`, opts.separateColors ? color : null);
      layout.mats.push(mat);
      mats[i] = mat;
      result.newMats++;
    }
    for (const p of placements) {
      const mat = mats[p.bin];
      if (opts.separateColors && mat.color === null) mat.color = color;
      const o = items[p.item].orientations[p.orientation];
      const b = polysBounds(o.polys)!;
      const inst: Instance = {
        id: newId(),
        node_id: itemUnits[p.item].id,
        mat_id: mat.id,
        x: clean(p.x - b.minX),
        y: clean(p.y - b.minY),
        rotation: o.angle,
        flipped: false,
      };
      layout.instances.push(inst);
      result.placed++;
      if (p.oversize) result.oversize++;
    }
  }
  return result;
}

/**
 * The part of `area` that pieces on a mat with `turns`-fold symmetry are
 * packed into, so their copies (turned about the paper's center) land
 * outside it, at least `padding` away: the left half for 2, the top-left
 * quarter for 4.
 */
function symmetryRegion(area: Bounds, turns: number, paper: Size, padding: number): Bounds {
  if (turns < 2) return area;
  const c = symmetryCenter(paper);
  const maxX = Math.max(area.minX, Math.min(area.maxX, c.x - padding / 2));
  const maxY = turns === 4 ? Math.max(area.minY, Math.min(area.maxY, c.y - padding / 2)) : area.maxY;
  return { ...area, maxX, maxY };
}

/** Pack settings, chosen in its dialog: Auto Place's that matter on one mat. */
export type PackSelectionOptions = Pick<AutoPlaceOptions, "algorithm" | "rotation" | "padding">;

export const DEFAULT_PACK_OPTIONS: PackSelectionOptions = {
  algorithm: DEFAULT_AUTO_PLACE_OPTIONS.algorithm,
  rotation: DEFAULT_AUTO_PLACE_OPTIONS.rotation,
  padding: DEFAULT_AUTO_PLACE_OPTIONS.padding,
};

export interface PackSelectionResult {
  /** Instances moved. */
  packed: number;
  /** Instances that didn't fit in the room left on the mat; left where they were. */
  unfit: number;
}

/**
 * Packs the instances `ids` on mat `matId` together (on a draft), keeping
 * clear of the mat's other instances. Only that mat is used: instances that
 * don't fit in what is left of its usable area stay where they were. Each
 * instance keeps its flip; rotations are tried relative to its current one
 * ("fixed" keeps it). Instances on other mats, and those whose unit is only
 * guides, aren't moved (the latter still count as obstacles).
 *
 * On a symmetric mat the instances are packed into the part of the area
 * their copies don't turn into (the left half, or the top-left quarter),
 * clear of every other instance's copies, so the copies can't collide.
 */
export function packSelection(
  project: Project,
  layoutId: string,
  matId: string,
  ids: readonly string[],
  app: CutSettings = DEFAULT_CUT_SETTINGS,
  options: PackSelectionOptions = DEFAULT_PACK_OPTIONS,
): PackSelectionResult {
  const result: PackSelectionResult = { packed: 0, unfit: 0 };
  const layout = project.layouts.find((l) => l.id === layoutId);
  const mat = layout?.mats.find((m) => m.id === matId);
  if (!layout || !mat) return result;
  const opts: PackSelectionOptions = {
    ...options,
    padding: Math.max(0, Number.isFinite(options.padding) ? options.padding : 0),
  };

  const canvas = canvasGeometry(project);
  const geometry = [...layoutGeometry(project, layout, app).values()].filter((g) => g.instance.mat_id === matId);
  const selected = new Set(ids);
  const moving = geometry.filter((g) => !g.copyOf && selected.has(g.instance.id) && isAutoPlaceable(g.unit));
  if (!moving.length) return result;
  const movingIds = new Set(moving.map((g) => g.instance.id));
  const obstacles = geometry
    .filter((g) => !movingIds.has(g.copyOf?.id ?? g.instance.id))
    .flatMap((g) =>
      g.shapes.flatMap((s) => flatten(s.piece.path).map((line) => toPoly(line.map((q) => apply(s.matrix, q))))),
    );
  const cs = matCutSettings(project, layout, mat, app);
  const bin: PackBin = {
    area: symmetryRegion(
      usableArea(cs),
      symmetryTurns(mat.symmetry ?? "none", cs.paper_size),
      cs.paper_size,
      opts.padding,
    ),
    obstacles,
  };

  const items: PackItem[] = [];
  const itemInstances: Instance[] = [];
  for (const g of moving) {
    const origin = unitOrigin(g.unit, canvas);
    if (!origin) continue;
    const { rotation: base, flipped } = g.instance;
    const orientations: PackOrientation[] = anglesFor(() => outline(g.unit, canvas, origin, base, flipped), opts).map(
      (turn) => {
        const angle = normalizeAngle(base + turn);
        return { angle, polys: outline(g.unit, canvas, origin, angle, flipped) };
      },
    );
    // Too big for the mat in every orientation: it can't fit, and would push the rest onto a new bin.
    const fitsEmpty = orientations.some(({ polys }) => {
      const b = polysBounds(polys);
      return (
        b &&
        b.maxX - b.minX <= bin.area.maxX - bin.area.minX + 1e-9 &&
        b.maxY - b.minY <= bin.area.maxY - bin.area.minY + 1e-9
      );
    });
    if (!fitsEmpty) {
      result.unfit++;
      continue;
    }
    items.push({ orientations });
    itemInstances.push(g.instance);
  }
  if (!items.length) return result;

  const pack = opts.algorithm === "rows" ? packRows : packNesting;
  // A new bin is never used: whatever lands past the mat didn't fit.
  const { placements } = pack(items, [bin], { newBin: bin.area, padding: opts.padding });
  const byId = new Map(layout.instances.map((i) => [i.id, i]));
  for (const p of placements) {
    if (p.bin !== 0 || p.oversize) {
      result.unfit++;
      continue;
    }
    const inst = byId.get(itemInstances[p.item].id)!;
    const o = items[p.item].orientations[p.orientation];
    const b = polysBounds(o.polys)!;
    inst.x = clean(p.x - b.minX);
    inst.y = clean(p.y - b.minY);
    inst.rotation = o.angle;
    result.packed++;
  }
  result.unfit += items.length - placements.length;
  return result;
}
