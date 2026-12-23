import { isDraft } from "immer";
import type { CutSettings } from "../generated/CutSettings";
import type { CutSettingsOverride } from "../generated/CutSettingsOverride";
import type { Instance } from "../generated/Instance";
import type { Layout } from "../generated/Layout";
import type { Mat } from "../generated/Mat";
import type { MatSymmetry } from "../generated/MatSymmetry";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import type { Size } from "../generated/Size";
import { type Bounds, transformedBounds, union } from "../geometry/bounds";
import {
  apply,
  type Matrix,
  multiply,
  rotation,
  scaling,
  toTransform,
  translation,
  type Vec,
} from "../geometry/matrix";
import { controlPoints, flatten } from "../geometry/path";
import { hiddenInLayout, showsInLayout } from "./palette";
import { newId } from "./project";
import { isGroup, type PieceNode, pieces, walk } from "./tree";
import { canvasGeometry, type ViewGeometry } from "./view";

/**
 * The units placed in layouts, depth first: top-most attachment groups, and
 * pieces not inside an attachment. Matches `Project::layout_units` in Rust.
 */
export function layoutUnits(nodes: Node[]): Node[] {
  const out: Node[] = [];
  for (const node of nodes) {
    if (isGroup(node) && !node.attached) out.push(...layoutUnits(node.children));
    else out.push(node);
  }
  return out;
}

/**
 * The units layouts show: {@link layoutUnits} with a piece that isn't
 * hidden in layouts (see {@link hiddenInLayout}).
 */
export function visibleUnits(nodes: Node[]): Node[] {
  return layoutUnits(nodes).filter(showsInLayout);
}

/** Map from every node id to the id of the unit containing it (itself for a unit). */
function unitOfMap(nodes: Node[]): Map<string, string> {
  const out = new Map<string, string>();
  for (const unit of layoutUnits(nodes)) walk([unit], (n) => out.set(n.id, unit.id));
  return out;
}

/**
 * Top-left of the bounds of every path point (including curve control
 * points) of `node` in canvas coordinates. Anchors layout instances; matches
 * `Project::unit_origin` in Rust.
 */
export function unitOrigin(node: Node, canvas: ViewGeometry): Vec | null {
  let min: Vec | null = null;
  for (const piece of pieces([node])) {
    const m = canvas.world.get(piece.id);
    if (!m) continue;
    for (const p of controlPoints(piece.path)) {
      const q = apply(m, p);
      min = min ? { x: Math.min(min.x, q.x), y: Math.min(min.y, q.y) } : q;
    }
  }
  return min;
}

/** Instance matrix: unit canvas coordinates to mat coordinates. */
export function instanceMatrix(inst: Instance, origin: Vec): Matrix {
  return multiply(placement(inst), translation(-origin.x, -origin.y));
}

/** The movable part of an instance: flip (top to bottom), then rotate, then translate. */
function placement(inst: Instance): Matrix {
  const m = multiply(translation(inst.x, inst.y), rotation(inst.rotation));
  return inst.flipped ? multiply(m, scaling(1, -1)) : m;
}

/** An instance's rotation and flip applied to a vector (no translation). */
function orient(inst: Instance, v: Vec): Vec {
  return apply(rotation(inst.rotation), inst.flipped ? { x: v.x, y: -v.y } : v);
}

export interface PlacedShape {
  piece: PieceNode;
  /** Piece-local to mat coordinates. */
  matrix: Matrix;
}

export interface PlacedInstance {
  /** The instance, or for a symmetric copy, a stand-in placed as the copy (see {@link symmetricCopies}). */
  instance: Instance;
  /** For a symmetric copy: the id of the instance it copies, and which turn it is (1 to 3). */
  copyOf?: { id: string; turn: number };
  unit: Node;
  shapes: PlacedShape[];
  /** Bounds on the mat. */
  bounds: Bounds | null;
}

/**
 * Every instance in a layout with its shapes and bounds on its mat, each
 * followed by its symmetric copies (see {@link symmetricCopies}), which are
 * keyed by {@link copyId}. `app` gives the paper size the copies turn about.
 */
export function layoutGeometry(
  project: Project,
  layout: Layout,
  app: CutSettings = DEFAULT_CUT_SETTINGS,
): Map<string, PlacedInstance> {
  // Several views ask for the same layout on every change (each frame of a drag): compute it once.
  // Drafts change in place, so they are never cached.
  if (isDraft(layout)) return computeLayoutGeometry(project, layout, app);
  const hit = geometryCache.get(layout);
  if (hit && hit.project === project && hit.app === app) return hit.result;
  const result = computeLayoutGeometry(project, layout, app);
  geometryCache.set(layout, { project, app, result });
  return result;
}

/**
 * Last geometry per layout object. Edits make new layout objects (immer),
 * and the project and app settings are checked too, so a hit is never stale.
 */
const geometryCache = new WeakMap<
  Layout,
  { project: Project; app: CutSettings; result: Map<string, PlacedInstance> }
>();

function computeLayoutGeometry(project: Project, layout: Layout, app: CutSettings): Map<string, PlacedInstance> {
  const canvas = canvasGeometry(project);
  const units = new Map(visibleUnits(project.nodes).map((u) => [u.id, u]));
  const papers = new Map(layout.mats.map((m) => [m.id, matCutSettings(project, layout, m, app).paper_size]));
  const symmetry = new Map(layout.mats.map((m) => [m.id, m.symmetry ?? "none"]));
  const out = new Map<string, PlacedInstance>();
  for (const instance of layout.instances) {
    const unit = units.get(instance.node_id);
    const origin = unit && unitOrigin(unit, canvas);
    if (!unit || !origin) continue;
    const paper = papers.get(instance.mat_id);
    const copies = paper ? symmetricCopies(instance, symmetry.get(instance.mat_id)!, paper) : [instance];
    copies.forEach((copy, turn) => {
      const m = instanceMatrix(copy, origin);
      const shapes = pieces([unit])
        .filter((piece) => !hiddenInLayout(piece.action))
        .map((piece) => ({ piece, matrix: multiply(m, canvas.world.get(piece.id)!) }));
      const bounds = union(shapes.map((s) => transformedBounds(flatten(s.piece.path), s.matrix)));
      const id = turn ? copyId(instance.id, turn) : instance.id;
      out.set(id, {
        instance: turn ? { ...copy, id } : instance,
        ...(turn ? { copyOf: { id: instance.id, turn } } : {}),
        unit,
        shapes,
        bounds,
      });
    });
  }
  return out;
}

/** How many times each instance appears on a mat with `symmetry` on `paper` (itself included). Matches `MatSymmetry::turns` in Rust. */
export function symmetryTurns(symmetry: MatSymmetry, paper: Size): number {
  if (symmetry === "half_turn") return 2;
  if (symmetry === "quarter_turn") return isSquare(paper) ? 4 : 2;
  return 1;
}

/** Whether quarter-turn symmetry works on `paper`. */
export const isSquare = (paper: Size) => Math.abs(paper.width - paper.height) < 1e-9;

/** The center symmetric copies turn about: the paper's. */
export const symmetryCenter = (paper: Size): Vec => ({ x: paper.width / 2, y: paper.height / 2 });

/** Mat-space turn `turn` of `turns` about `center`. */
export function symmetryTurn(turn: number, turns: number, center: Vec): Matrix {
  return multiply(
    translation(center.x, center.y),
    multiply(rotation((360 * turn) / turns), translation(-center.x, -center.y)),
  );
}

/**
 * `inst` and its symmetric copies, in turn order: each turned about the
 * paper's center, keeping the id and flip. Matches `MatSymmetry::copies` in Rust.
 */
export function symmetricCopies(inst: Instance, symmetry: MatSymmetry, paper: Size): Instance[] {
  const turns = symmetryTurns(symmetry, paper);
  const center = symmetryCenter(paper);
  return Array.from({ length: turns }, (_, k) => {
    if (!k) return inst;
    const p = apply(symmetryTurn(k, turns, center), { x: inst.x, y: inst.y });
    return { ...inst, x: p.x, y: p.y, rotation: normalizeAngle(inst.rotation + (360 * k) / turns) };
  });
}

/** Geometry key of copy `turn` of instance `id`. */
export const copyId = (id: string, turn: number) => `${id}~${turn}`;

/** The instance a geometry key belongs to, and which copy it is (0 for the instance itself). */
export function parseCopyId(key: string): { id: string; turn: number } {
  const i = key.lastIndexOf("~");
  return i < 0 ? { id: key, turn: 0 } : { id: key.slice(0, i), turn: Number(key.slice(i + 1)) };
}

/**
 * Makes the symmetric copies on `matId` real instances and turns its
 * symmetry off (on a draft). Returns the new instances' ids.
 */
export function applySymmetry(
  project: Project,
  layout: Layout,
  matId: string,
  app: CutSettings = DEFAULT_CUT_SETTINGS,
): string[] {
  const mat = layout.mats.find((m) => m.id === matId);
  if (!mat) return [];
  const paper = matCutSettings(project, layout, mat, app).paper_size;
  const created: Instance[] = [];
  for (const inst of layout.instances) {
    if (inst.mat_id !== matId) continue;
    for (const copy of symmetricCopies(inst, mat.symmetry ?? "none", paper).slice(1)) {
      created.push({ ...copy, id: newId() });
    }
  }
  layout.instances.push(...created);
  mat.symmetry = "none";
  return created.map((i) => i.id);
}

/**
 * Applies a mat-space move, rotation or flip to instances (on a draft). Any
 * other scale in `delta` is dropped.
 */
export function transformInstances(layout: Layout, ids: string[], delta: Matrix): void {
  const set = new Set(ids);
  for (const inst of layout.instances) {
    if (!set.has(inst.id)) continue;
    const t = toTransform(multiply(delta, placement(inst)));
    inst.x = t.x;
    inst.y = t.y;
    inst.rotation = normalizeAngle(t.rotation);
    inst.flipped = t.scale_y < 0;
  }
}

function normalizeAngle(deg: number): number {
  const r = ((deg % 360) + 360) % 360;
  return Math.round((r > 180 ? r - 360 : r) * 1e9) / 1e9;
}

/** Mat size from the cascade (project, layout, mat) over the app default. */
export function matSize(project: Project, layout: Layout, mat: Mat, appDefault: Size): Size {
  return mat.cut_settings.mat_size ?? layout.cut_settings.mat_size ?? project.cut_settings.mat_size ?? appDefault;
}

/** Cut settings with `levels` applied in order over `base`; later levels win. */
export function resolveCutSettings(base: CutSettings, ...levels: CutSettingsOverride[]): CutSettings {
  const out = { ...base };
  for (const level of levels) {
    for (const [k, v] of Object.entries(level)) if (v !== undefined) (out as Record<string, unknown>)[k] = v;
  }
  return out;
}

/** Bundled default cut settings (`CutSettings::default()` in Rust). */
export const DEFAULT_CUT_SETTINGS: CutSettings = {
  material: "medium_cardstock",
  mat_size: { width: 12, height: 12 },
  cut_tool: "blade",
  score_tool: "scorer",
  paper_size: { width: 12, height: 12 },
  margin: 0.25,
  print_margin: 0.25,
  scan_alignment: false,
  alignment_width: 1,
  alignment_thickness: 0.0625,
};

/** A mat's cut settings: the app's, then the project's, layout's and mat's overrides. */
export function matCutSettings(
  project: Project,
  layout: Layout,
  mat: Mat,
  app: CutSettings = DEFAULT_CUT_SETTINGS,
): CutSettings {
  return resolveCutSettings(app, project.cut_settings, layout.cut_settings, mat.cut_settings);
}

/** Area pieces may occupy on a mat: the paper inset by the margin. */
export function usableArea(cs: CutSettings): Bounds {
  const m = Math.max(0, cs.margin);
  return {
    minX: m,
    minY: m,
    maxX: Math.max(m, cs.paper_size.width - m),
    maxY: Math.max(m, cs.paper_size.height - m),
  };
}

/**
 * Items on `mat` that reach outside its usable area (the paper inset by the
 * margin). They can still be placed there; the cut leaves out the parts
 * outside.
 */
export function outsideMargin(
  project: Project,
  layout: Layout,
  mat: Mat,
  app: CutSettings = DEFAULT_CUT_SETTINGS,
): PlacedInstance[] {
  const area = usableArea(matCutSettings(project, layout, mat, app));
  const EPS = 1e-6;
  return [...layoutGeometry(project, layout, app).values()].filter(
    (p) =>
      p.instance.mat_id === mat.id &&
      p.bounds &&
      p.shapes.some((s) => s.piece.action !== "guide" && !s.piece.action.startsWith("print")) &&
      (p.bounds.minX < area.minX - EPS ||
        p.bounds.minY < area.minY - EPS ||
        p.bounds.maxX > area.maxX + EPS ||
        p.bounds.maxY > area.maxY + EPS),
  );
}

/** A new instance of `unit` at the top-left of the mat's usable area. */
export function newInstance(unitId: string, mat: Mat, cs: CutSettings, at?: Vec): Instance {
  const area = usableArea(cs);
  return {
    id: newId(),
    node_id: unitId,
    mat_id: mat.id,
    x: at?.x ?? area.minX,
    y: at?.y ?? area.minY,
    rotation: 0,
    flipped: false,
  };
}

/** Copies instances, offset a little so the copy is visible. */
export function duplicateInstances(layout: Layout, ids: string[], offset = 0.25): string[] {
  const created: string[] = [];
  for (const id of ids) {
    const inst = layout.instances.find((i) => i.id === id);
    if (!inst) continue;
    const copy = { ...inst, id: newId(), x: inst.x + offset, y: inst.y + offset };
    layout.instances.push(copy);
    created.push(copy.id);
  }
  return created;
}

/**
 * Of the instances `ids`, those placing a unit that an earlier one of `ids`
 * (in layout order) already places: removing them leaves one copy of each.
 */
export function extraCopies(layout: Layout, ids: string[]): string[] {
  const set = new Set(ids);
  const seen = new Set<string>();
  const extra: string[] = [];
  for (const inst of layout.instances) {
    if (!set.has(inst.id)) continue;
    if (seen.has(inst.node_id)) extra.push(inst.id);
    else seen.add(inst.node_id);
  }
  return extra;
}

/** A copied layout instance: the unit and its placement, without an id or mat. */
export type ClipInstance = Pick<Instance, "node_id" | "x" | "y" | "rotation" | "flipped">;

/** The placements of instances in `layout`, for pasting later. */
export function copyInstances(layout: Layout, ids: string[]): ClipInstance[] {
  const set = new Set(ids);
  return layout.instances
    .filter((i) => set.has(i.id))
    .map(({ node_id, x, y, rotation, flipped }) => ({ node_id, x, y, rotation, flipped }));
}

/**
 * Pastes copied instances onto `matId` of `layout` (on a draft), at their
 * copied positions. Where that would land exactly on existing copies, the
 * paste moves down and right by `offset` until it doesn't. Units that are no
 * longer placeable are skipped. Returns the new instances' ids.
 */
export function pasteInstances(
  project: Project,
  layout: Layout,
  matId: string,
  clip: ClipInstance[],
  offset = 0.25,
): string[] {
  const units = new Set(visibleUnits(project.nodes).map((u) => u.id));
  const items = clip.filter((c) => units.has(c.node_id));
  const near = (a: number, b: number) => Math.abs(a - b) < 1e-6;
  const onMat = layout.instances.filter((i) => i.mat_id === matId);
  const covered = (shift: number) =>
    items.some((c) =>
      onMat.some(
        (i) =>
          i.node_id === c.node_id &&
          near(i.x, c.x + shift) &&
          near(i.y, c.y + shift) &&
          near(i.rotation, c.rotation) &&
          !!i.flipped === !!c.flipped,
      ),
    );
  let shift = 0;
  for (let n = 0; n < 1000 && covered(shift); n++) shift += offset;
  return items.map((c) => {
    const inst: Instance = {
      ...c,
      id: newId(),
      mat_id: matId,
      x: clean(c.x + shift),
      y: clean(c.y + shift),
      flipped: !!c.flipped,
    };
    layout.instances.push(inst);
    return inst.id;
  });
}

const clean = (v: number) => Math.round(v * 1e9) / 1e9;

/** A copied mat: its settings and what was placed on it. */
export interface ClipMat {
  /** The mat as copied (frozen project state); pasting copies it with a new id. */
  mat: Mat;
  instances: ClipInstance[];
}

/** A mat of `layout` and its placements, for pasting later (into any layout). */
export function copyMat(layout: Layout, matId: string): ClipMat | null {
  const mat = layout.mats.find((m) => m.id === matId);
  if (!mat) return null;
  const ids = layout.instances.filter((i) => i.mat_id === matId).map((i) => i.id);
  return { mat, instances: copyInstances(layout, ids) };
}

/**
 * Pastes copied mats into `layout` (on a draft) at mat index `index`, each
 * with a new id and its placements. A name already used in the layout gets
 * " copy" added. Pasted mats are not marked cut. Returns the new mats' ids.
 */
export function pasteMats(project: Project, layout: Layout, clip: ClipMat[], index: number): string[] {
  const at = Math.max(0, Math.min(index, layout.mats.length));
  const names = new Set(layout.mats.map((m) => m.name));
  const mats = clip.map((c) => {
    let name = c.mat.name;
    while (names.has(name)) name = `${name} copy`;
    names.add(name);
    const mat: Mat = { ...structuredClone(c.mat), id: newId(), name, completed: false };
    return { mat, instances: c.instances };
  });
  layout.mats.splice(at, 0, ...mats.map((m) => m.mat));
  for (const m of mats) pasteInstances(project, layout, m.mat.id, m.instances);
  return mats.map((m) => m.mat.id);
}

/** Shift (dx, dy) that moves `b` inside `area`, or onto its top-left if too big. */
function clampShift(b: Bounds, area: Bounds): Vec {
  const axis = (lo: number, hi: number, min: number, max: number) => {
    if (hi - lo > max - min + 1e-9) return min - lo;
    if (lo < min) return min - lo;
    if (hi > max) return max - hi;
    return 0;
  };
  return { x: axis(b.minX, b.maxX, area.minX, area.maxX), y: axis(b.minY, b.maxY, area.minY, area.maxY) };
}

function sameInstance(a: Instance, b: Instance): boolean {
  return (
    a.id === b.id &&
    a.node_id === b.node_id &&
    a.mat_id === b.mat_id &&
    a.x === b.x &&
    a.y === b.y &&
    a.rotation === b.rotation &&
    !!a.flipped === !!b.flipped
  );
}

/**
 * Brings every layout in line with the piece tree (on a draft):
 *
 * - An instance of a piece that is now inside an attachment becomes an
 *   instance of the attachment, unless the attachment is already placed;
 *   only one inner unit's copies are converted, so copies aren't multiplied.
 * - An instance of a group that is no longer an attachment is split into
 *   instances of the units inside it, keeping their positions.
 * - Instances of deleted nodes, or on deleted mats, are dropped.
 * - Every instance is moved inside its mat's usable area.
 */
export function normalizeLayouts(project: Project, app: CutSettings = DEFAULT_CUT_SETTINGS): void {
  if (!project.layouts.some((l) => l.instances.length)) return;
  const canvas = canvasGeometry(project);
  const nodes = new Map<string, Node>();
  walk(project.nodes, (n) => nodes.set(n.id, n));
  const unitOf = unitOfMap(project.nodes);
  const origins = new Map<string, Vec | null>();
  const originOf = (id: string) => {
    if (!origins.has(id)) {
      const n = nodes.get(id);
      origins.set(id, n ? unitOrigin(n, canvas) : null);
    }
    return origins.get(id) ?? null;
  };

  for (const layout of project.layouts) {
    const mats = new Map(layout.mats.map((m) => [m.id, m]));
    const placed = new Set(layout.instances.filter((i) => unitOf.get(i.node_id) === i.node_id).map((i) => i.node_id));
    const convertedFrom = new Map<string, string>();
    const next: Instance[] = [];

    for (const inst of layout.instances) {
      const node = nodes.get(inst.node_id);
      if (!node || !mats.has(inst.mat_id)) continue;
      const unit = unitOf.get(node.id);
      if (unit === node.id) {
        next.push(inst);
        continue;
      }
      const from = originOf(node.id);
      if (!from) continue;
      if (unit) {
        // Inside an attachment now: re-anchor on the attachment's origin.
        if (placed.has(unit) || (convertedFrom.get(unit) ?? node.id) !== node.id) continue;
        convertedFrom.set(unit, node.id);
        const to = originOf(unit);
        if (!to) continue;
        const shift = orient(inst, { x: to.x - from.x, y: to.y - from.y });
        next.push({ ...inst, node_id: unit, x: clean(inst.x + shift.x), y: clean(inst.y + shift.y) });
      } else if (isGroup(node)) {
        // No longer an attachment: place its units individually.
        for (const child of layoutUnits(node.children)) {
          const to = originOf(child.id);
          if (!to) continue;
          const shift = orient(inst, { x: to.x - from.x, y: to.y - from.y });
          next.push({
            ...inst,
            id: newId(),
            node_id: child.id,
            x: clean(inst.x + shift.x),
            y: clean(inst.y + shift.y),
          });
        }
      }
    }

    // Keep each instance on its mat's usable area.
    for (let i = 0; i < next.length; i++) {
      const inst = next[i];
      const unit = nodes.get(inst.node_id)!;
      const origin = originOf(unit.id);
      if (!origin) continue;
      const m = instanceMatrix(inst, origin);
      const b = union(
        pieces([unit]).map((p) => transformedBounds(flatten(p.path), multiply(m, canvas.world.get(p.id)!))),
      );
      if (!b) continue;
      const mat = mats.get(inst.mat_id)!;
      const s = clampShift(b, usableArea(matCutSettings(project, layout, mat, app)));
      if (Math.abs(s.x) > 1e-9 || Math.abs(s.y) > 1e-9)
        next[i] = { ...inst, x: clean(inst.x + s.x), y: clean(inst.y + s.y) };
    }

    const changed =
      next.length !== layout.instances.length || next.some((inst, i) => !sameInstance(inst, layout.instances[i]));
    if (changed) layout.instances = next;
  }
}

/** Shown units with no instance in `layout`. */
export function unplacedUnits(project: Project, layout: Layout): Node[] {
  const placed = new Set(layout.instances.map((i) => i.node_id));
  return visibleUnits(project.nodes).filter((u) => !placed.has(u.id));
}

/** A unit's display color: its first cutting piece's, else its first piece's (pieces hidden in layouts left out). */
export function unitColor(unit: Node): string {
  const all = pieces([unit]).filter((p) => !hiddenInLayout(p.action));
  return (all.find((p) => p.action !== "guide") ?? all[0])?.color ?? "#000000";
}
