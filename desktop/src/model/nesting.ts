/**
 * Packing for Auto Place: pure geometry in, placements out. Knows nothing
 * about projects; `autoplace.ts` turns units into items and placements back
 * into instances.
 *
 * Two packers share one interface:
 *
 * - {@link packNesting} rasterizes each item's real outline and nests items
 *   bottom-left-first, so irregular shapes interlock.
 * - {@link packRows} packs bounding boxes in rows, tallest first.
 */
import type { Bounds } from "../geometry/bounds";
import type { Vec } from "../geometry/matrix";

/** A polyline; closed ones (first point = last) are filled when rasterized. */
export interface Poly {
  points: Vec[];
  closed: boolean;
}

/** One way an item may be placed: its outline at a given rotation. */
export interface PackOrientation {
  /** Rotation this outline was made with, degrees; passed through to the result. */
  angle: number;
  /** Outline in any coordinates; only its shape relative to its bounds matters. */
  polys: Poly[];
}

/** Something to place. Copies may share the same orientation objects (their rasters are cached). */
export interface PackItem {
  orientations: PackOrientation[];
}

/** A mat to place onto. */
export interface PackBin {
  /** Usable area, mat coordinates. */
  area: Bounds;
  /** Outlines already on the mat, mat coordinates; new items keep clear of them. */
  obstacles: Poly[];
}

/** Where an item went. */
export interface Placement {
  /** Index into the items. */
  item: number;
  /** Index into the bins; at or past the given bins means a new bin. */
  bin: number;
  /** Index into the item's orientations. */
  orientation: number;
  /** Where the top-left of the orientation's bounds goes, mat coordinates. */
  x: number;
  y: number;
  /** Too big for an empty bin; put at a new bin's top-left anyway. */
  oversize: boolean;
}

export interface PackResult {
  placements: Placement[];
  /** Bins used or given in all; those past the given ones are new. */
  binCount: number;
}

/** Packer options. */
export interface PackOptions {
  /** Usable area of a new bin. */
  newBin: Bounds;
  /** Minimum gap between items (not against the area edge), inches. */
  padding: number;
}

/** Bounds of every point in `polys`. */
export function polysBounds(polys: readonly Poly[]): Bounds | null {
  let out: Bounds | null = null;
  for (const poly of polys) {
    for (const p of poly.points) {
      if (!out) out = { minX: p.x, minY: p.y, maxX: p.x, maxY: p.y };
      else {
        out.minX = Math.min(out.minX, p.x);
        out.minY = Math.min(out.minY, p.y);
        out.maxX = Math.max(out.maxX, p.x);
        out.maxY = Math.max(out.maxY, p.y);
      }
    }
  }
  return out;
}

const EPS = 1e-9;

// ---------------------------------------------------------------------------
// Rasterizing
// ---------------------------------------------------------------------------

/** Raster cell size, inches. */
export const CELL = 1 / 32;

/** A cell grid, row-major. */
interface Grid {
  cols: number;
  rows: number;
  cells: Uint8Array;
}

/**
 * Marks every cell of `grid` that `polys` (in cell units) touch: closed
 * outlines are filled solid (holes too), open ones drawn as lines. The
 * marking is conservative: any cell the shape reaches is marked. With
 * `clamp`, points on the far edge land in the last cell instead of falling
 * off the grid; without it, anything outside the grid is dropped.
 */
export function rasterize(grid: Grid, polys: readonly Poly[], clamp: boolean): void {
  const { cols, rows, cells } = grid;
  const mark = (x: number, y: number) => {
    if (clamp) {
      x = Math.min(Math.max(x, 0), cols - 1);
      y = Math.min(Math.max(y, 0), rows - 1);
    } else if (x < 0 || y < 0 || x >= cols || y >= rows) return;
    cells[y * cols + x] = 1;
  };
  for (const poly of polys) {
    const pts = poly.points;
    if (pts.length === 1) mark(Math.floor(pts[0].x), Math.floor(pts[0].y));
    for (let i = 1; i < pts.length; i++) markSegment(pts[i - 1], pts[i], mark);
    if (poly.closed && pts.length > 2)
      fillPolygon(pts, rows, (x0, x1, y) => {
        for (let x = x0; x <= x1; x++) mark(x, y);
      });
  }
}

/** Marks every cell a segment passes through, corners included (grid traversal). */
function markSegment(a: Vec, b: Vec, mark: (x: number, y: number) => void): void {
  let x = Math.floor(a.x);
  let y = Math.floor(a.y);
  const endX = Math.floor(b.x);
  const endY = Math.floor(b.y);
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const stepX = Math.sign(dx);
  const stepY = Math.sign(dy);
  const tDeltaX = dx ? 1 / Math.abs(dx) : Infinity;
  const tDeltaY = dy ? 1 / Math.abs(dy) : Infinity;
  let tMaxX = dx ? (stepX > 0 ? x + 1 - a.x : a.x - x) * tDeltaX : Infinity;
  let tMaxY = dy ? (stepY > 0 ? y + 1 - a.y : a.y - y) * tDeltaY : Infinity;
  mark(x, y);
  let guard = Math.abs(endX - x) + Math.abs(endY - y) + 2;
  while ((x !== endX || y !== endY) && guard-- > 0) {
    if (Math.abs(tMaxX - tMaxY) < 1e-12) {
      // Through a corner: the two side cells are touched too.
      mark(x + stepX, y);
      mark(x, y + stepY);
      x += stepX;
      y += stepY;
      tMaxX += tDeltaX;
      tMaxY += tDeltaY;
    } else if (tMaxX < tMaxY) {
      x += stepX;
      tMaxX += tDeltaX;
    } else {
      y += stepY;
      tMaxY += tDeltaY;
    }
    mark(x, y);
  }
}

/** Calls `span(x0, x1, y)` for the cells whose centers are inside the polygon (even-odd), row by row. */
function fillPolygon(pts: readonly Vec[], rows: number, span: (x0: number, x1: number, y: number) => void): void {
  let minY = Infinity;
  let maxY = -Infinity;
  for (const p of pts) {
    minY = Math.min(minY, p.y);
    maxY = Math.max(maxY, p.y);
  }
  const first = Math.max(0, Math.floor(minY));
  const last = Math.min(rows - 1, Math.ceil(maxY));
  const xs: number[] = [];
  for (let y = first; y <= last; y++) {
    const yc = y + 0.5;
    xs.length = 0;
    for (let i = 0; i < pts.length; i++) {
      const p = pts[i];
      const q = pts[(i + 1) % pts.length];
      if (p.y <= yc !== q.y <= yc) xs.push(p.x + ((yc - p.y) * (q.x - p.x)) / (q.y - p.y));
    }
    xs.sort((a, b) => a - b);
    for (let i = 0; i + 1 < xs.length; i += 2) {
      const x0 = Math.ceil(xs[i] - 0.5);
      const x1 = Math.floor(xs[i + 1] - 0.5);
      if (x0 <= x1) span(x0, x1, y);
    }
  }
}

/** Polylines scaled to cell units with `origin` at (0, 0). */
function toCells(polys: readonly Poly[], origin: Vec): Poly[] {
  return polys.map((p) => ({
    closed: p.closed,
    points: p.points.map((q) => ({ x: (q.x - origin.x) / CELL, y: (q.y - origin.y) / CELL })),
  }));
}

// ---------------------------------------------------------------------------
// Masks
// ---------------------------------------------------------------------------

/** Runs of marked cells per row, flattened as [start, end, start, end, …] (inclusive). */
type Runs = number[][];

/** An orientation rasterized at its bounds' top-left. */
interface Mask {
  /** Size in cells (of the undilated shape). */
  cw: number;
  ch: number;
  /** Outline bounds, inches. */
  w: number;
  h: number;
  /** Marked cells per row. */
  fill: Runs;
  /** Cells kept clear of others: the shape grown by the padding; row `r` is shape row `r - pad`. */
  clear: Runs;
  pad: number;
  /** Marked cell count. */
  count: number;
  /** Longest run of marked cells in each row. */
  need: Int32Array;
  /** Center of the marked cells, in cells from the top-left. */
  comX: number;
  comY: number;
}

function runsOf(grid: Grid): Runs {
  const out: Runs = [];
  for (let y = 0; y < grid.rows; y++) {
    const row: number[] = [];
    let x = 0;
    while (x < grid.cols) {
      if (!grid.cells[y * grid.cols + x]) {
        x++;
        continue;
      }
      const start = x;
      while (x < grid.cols && grid.cells[y * grid.cols + x]) x++;
      row.push(start, x - 1);
    }
    out.push(row);
  }
  return out;
}

/**
 * Half-widths of the padding kernel by row offset, `-1` for none: cell
 * (dx, dy) is kept clear when the closest points of two cells that far apart
 * could be nearer than the padding.
 */
function kernel(padding: number): number[] {
  const p = padding / CELL;
  const reach = p > 0 ? Math.ceil(p) + 1 : 0;
  const out: number[] = [];
  for (let dy = -reach; dy <= reach; dy++) {
    const e = Math.max(Math.abs(dy) - 1, 0);
    if (dy === 0 && p <= 0) out.push(0);
    else if (e < p) out.push(Math.ceil(Math.sqrt(p * p - e * e) + 1) - 1);
    else out.push(-1);
  }
  return out;
}

function mergeRuns(row: number[]): number[] {
  const pairs: [number, number][] = [];
  for (let i = 0; i < row.length; i += 2) pairs.push([row[i], row[i + 1]]);
  pairs.sort((a, b) => a[0] - b[0]);
  const out: number[] = [];
  for (const [a, b] of pairs) {
    const n = out.length;
    if (n && a <= out[n - 1] + 1) out[n - 1] = Math.max(out[n - 1], b);
    else out.push(a, b);
  }
  return out;
}

function buildMask(o: PackOrientation, padding: number): Mask | null {
  const b = polysBounds(o.polys);
  if (!b) return null;
  const w = b.maxX - b.minX;
  const h = b.maxY - b.minY;
  const cw = Math.max(1, Math.ceil(w / CELL - EPS));
  const ch = Math.max(1, Math.ceil(h / CELL - EPS));
  const grid: Grid = { cols: cw, rows: ch, cells: new Uint8Array(cw * ch) };
  rasterize(grid, toCells(o.polys, { x: b.minX, y: b.minY }), true);
  const fill = runsOf(grid);
  const need = new Int32Array(ch);
  let count = 0;
  let sumX = 0;
  let sumY = 0;
  fill.forEach((row, y) => {
    for (let i = 0; i < row.length; i += 2) {
      const n = row[i + 1] - row[i] + 1;
      need[y] = Math.max(need[y], n);
      count += n;
      sumX += (n * (row[i] + row[i + 1] + 1)) / 2;
      sumY += n * (y + 0.5);
    }
  });

  const k = kernel(padding);
  const pad = (k.length - 1) / 2;
  const clear: Runs = Array.from({ length: ch + 2 * pad }, () => []);
  fill.forEach((row, y) => {
    for (let i = 0; i < row.length; i += 2) {
      k.forEach((hw, j) => {
        if (hw >= 0) clear[y + j].push(row[i] - hw, row[i + 1] + hw);
      });
    }
  });
  return {
    cw,
    ch,
    w,
    h,
    fill,
    clear: clear.map(mergeRuns),
    pad,
    count,
    need,
    comX: count ? sumX / count : cw / 2,
    comY: count ? sumY / count : ch / 2,
  };
}

// ---------------------------------------------------------------------------
// Bins
// ---------------------------------------------------------------------------

/** A bin's occupancy: marked cells, and for each cell how many free cells start there going right. */
interface BinState {
  area: Bounds;
  cols: number;
  rows: number;
  occ: Uint8Array;
  free: Int32Array;
  /** Longest free run in each row. */
  widest: Int32Array;
  freeCount: number;
  /** Lowest placed bottom, in cells (for scoring). */
  bottom: number;
  /** Masks known not to fit (bins only fill up, so they never will). */
  failed: Set<Mask>;
}

function newBinState(area: Bounds, obstacles: readonly Poly[]): BinState {
  const cols = Math.max(0, Math.floor((area.maxX - area.minX) / CELL + EPS));
  const rows = Math.max(0, Math.floor((area.maxY - area.minY) / CELL + EPS));
  const grid: Grid = { cols, rows, cells: new Uint8Array(cols * rows) };
  if (obstacles.length) rasterize(grid, toCells(obstacles, { x: area.minX, y: area.minY }), false);
  const state: BinState = {
    area,
    cols,
    rows,
    occ: grid.cells,
    free: new Int32Array(cols * rows),
    widest: new Int32Array(rows),
    freeCount: 0,
    bottom: 0,
    failed: new Set(),
  };
  for (let y = 0; y < rows; y++) updateRow(state, y);
  for (const c of grid.cells) state.freeCount += 1 - c;
  return state;
}

function cloneBin(s: BinState): BinState {
  return { ...s, occ: s.occ.slice(), free: s.free.slice(), widest: s.widest.slice(), failed: new Set(s.failed) };
}

function updateRow(s: BinState, y: number): void {
  let run = 0;
  let widest = 0;
  for (let x = s.cols - 1; x >= 0; x--) {
    const i = y * s.cols + x;
    run = s.occ[i] ? 0 : run + 1;
    s.free[i] = run;
    if (run > widest) widest = run;
  }
  s.widest[y] = widest;
}

/** -1 if `m` fits at (px, py), else the next px worth trying on this row. */
function fits(s: BinState, m: Mask, px: number, py: number): number {
  for (let r = 0; r < m.clear.length; r++) {
    const y = py + r - m.pad;
    if (y < 0 || y >= s.rows) continue;
    const row = m.clear[r];
    for (let i = 0; i < row.length; i += 2) {
      const a = row[i];
      const start = Math.max(px + a, 0);
      const end = Math.min(px + row[i + 1], s.cols - 1);
      if (start > end) continue;
      const f = s.free[y * s.cols + start];
      if (f < end - start + 1) return start + f - a + 1;
    }
  }
  return -1;
}

/**
 * Best spot for `m`: the one pulling its center furthest up and left
 * (least x + y), or null if it doesn't fit or nothing beats `limit`.
 */
function findSpot(s: BinState, m: Mask, limit: number): { px: number; py: number; score: number } | null {
  if (m.cw > s.cols || m.ch > s.rows || m.count > s.freeCount || s.failed.has(m)) return null;
  let best: { px: number; py: number; score: number } | null = null;
  let any = false;
  for (let py = 0; py + m.ch <= s.rows; py++) {
    // Lower bound for this row and below: leftmost x.
    if (py + m.comY + m.comX >= (best?.score ?? limit)) break;
    // Cheap reject: some row has no free run long enough.
    let room = true;
    for (let r = 0; r < m.ch && room; r++) room = s.widest[py + r] >= m.need[r];
    if (!room) continue;
    let px = 0;
    while (px + m.cw <= s.cols) {
      const next = fits(s, m, px, py);
      if (next < 0) {
        any = true;
        const score = py + m.comY + px + m.comX;
        if (score < (best?.score ?? limit)) best = { px, py, score };
        break;
      }
      px = next;
    }
  }
  // Only a full scan proves it doesn't fit.
  if (!any && limit === Infinity) s.failed.add(m);
  return best;
}

function place(s: BinState, m: Mask, px: number, py: number): void {
  m.fill.forEach((row, r) => {
    const y = py + r;
    for (let i = 0; i < row.length; i += 2) {
      for (let x = px + row[i]; x <= px + row[i + 1]; x++) {
        const j = y * s.cols + x;
        if (!s.occ[j]) {
          s.occ[j] = 1;
          s.freeCount--;
        }
      }
    }
    updateRow(s, y);
  });
  s.bottom = Math.max(s.bottom, py + m.ch);
}

// ---------------------------------------------------------------------------
// Nesting
// ---------------------------------------------------------------------------

/** Time after which no further item orders are tried, ms. */
const ORDER_BUDGET_MS = 750;

/**
 * Nests items on a raster of {@link CELL}-sized cells. Each item goes into
 * the first bin where it fits, at the spot (over all its orientations) that
 * pulls its center furthest toward the top-left corner; new bins are opened
 * as needed. A few item orders are tried while time allows, keeping the one
 * that uses the fewest bins, then the least of the last bin.
 */
export function packNesting(items: readonly PackItem[], bins: readonly PackBin[], opts: PackOptions): PackResult {
  const cache = new Map<PackOrientation, Mask | null>();
  const maskOf = (o: PackOrientation) => {
    if (!cache.has(o)) cache.set(o, buildMask(o, Math.max(0, opts.padding)));
    return cache.get(o)!;
  };
  const masks = items.map((it) => it.orientations.map(maskOf));
  const start = bins.map((b) => newBinState(b.area, b.obstacles));
  const empty = newBinState(opts.newBin, []);

  const first = (i: number) => masks[i].find((m) => m) ?? null;
  const area = (i: number) => Math.max(0, ...masks[i].map((m) => m?.count ?? 0));
  const orders: ((a: number, b: number) => number)[] = [
    (a, b) => area(b) - area(a),
    (a, b) => (first(b)?.h ?? 0) - (first(a)?.h ?? 0),
    (a, b) => Math.max(first(b)?.w ?? 0, first(b)?.h ?? 0) - Math.max(first(a)?.w ?? 0, first(a)?.h ?? 0),
  ];

  let best: { result: PackResult; lastBottom: number } | null = null;
  const started = performance.now();
  for (const order of orders) {
    // Further orders only while the job is quick.
    if (best && performance.now() - started > ORDER_BUDGET_MS) break;
    const indices = items.map((_, i) => i).sort((a, b) => order(a, b) || a - b);
    const states = start.map(cloneBin);
    const placements: Placement[] = [];
    for (const item of indices) {
      const placement = nestOne(item, masks[item], states, empty);
      if (placement) placements.push(placement);
    }
    placements.sort((a, b) => a.item - b.item);
    const lastBottom = states.length ? states[states.length - 1].bottom : 0;
    if (
      !best ||
      states.length < best.result.binCount ||
      (states.length === best.result.binCount && lastBottom < best.lastBottom)
    ) {
      best = { result: { placements, binCount: states.length }, lastBottom };
    }
  }
  return best?.result ?? { placements: [], binCount: bins.length };
}

function nestOne(item: number, masks: (Mask | null)[], states: BinState[], empty: BinState): Placement | null {
  if (!masks.some((m) => m)) return null;
  const tryBin = (bin: number) => {
    const s = states[bin];
    let found: { o: number; px: number; py: number; score: number } | null = null;
    masks.forEach((m, o) => {
      if (!m) return;
      const spot = findSpot(s, m, found ? found.score : Infinity);
      if (spot) found = { o, ...spot };
    });
    return found as { o: number; px: number; py: number } | null;
  };
  const at = (bin: number, o: number, px: number, py: number, oversize = false): Placement => {
    const s = states[bin];
    place(s, masks[o]!, px, py);
    return { item, bin, orientation: o, x: s.area.minX + px * CELL, y: s.area.minY + py * CELL, oversize };
  };

  for (let bin = 0; bin < states.length; bin++) {
    const spot = tryBin(bin);
    if (spot) return at(bin, spot.o, spot.px, spot.py);
  }
  states.push(cloneBin(empty));
  const bin = states.length - 1;
  const spot = tryBin(bin);
  if (spot) return at(bin, spot.o, spot.px, spot.py);
  // Too big for any bin: alone on a new one, at its top-left.
  const o = masks.findIndex((m) => m);
  const s = states[bin];
  s.freeCount = 0;
  s.bottom = s.rows;
  return { item, bin, orientation: o, x: s.area.minX, y: s.area.minY, oversize: true };
}

// ---------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------

/**
 * Packs bounding boxes in rows, left to right and top to bottom, tallest
 * first, then on to the next bin. Each item takes its least tall
 * orientation. On a bin with obstacles, boxes flow around the obstacles'
 * bounding boxes (each outline's own box), keeping the padding from them.
 */
export function packRows(items: readonly PackItem[], bins: readonly PackBin[], opts: PackOptions): PackResult {
  const gap = Math.max(0, opts.padding);
  const boxes = items.map((it, item) => {
    let pick: { orientation: number; w: number; h: number } | null = null;
    it.orientations.forEach((o, orientation) => {
      const b = polysBounds(o.polys);
      if (!b) return;
      const w = b.maxX - b.minX;
      const h = b.maxY - b.minY;
      if (!pick || h < pick.h - EPS) pick = { orientation, w, h };
    });
    return pick ? { item, ...(pick as { orientation: number; w: number; h: number }) } : null;
  });
  const order = boxes.filter((b) => b !== null).sort((a, b) => b.h - a.h || a.item - b.item);

  const areas = bins.map((b) => b.area);
  const blocked = bins.map((b) => b.obstacles.map((o) => polysBounds([o])).filter((o) => o !== null));
  const placements: Placement[] = [];
  let bin = 0;
  let x = 0;
  let y = 0;
  let rowHeight = 0;
  let used = false;
  const open = (index: number) => {
    while (areas.length <= index) {
      areas.push(opts.newBin);
      blocked.push([]);
    }
    bin = index;
    x = areas[bin].minX;
    y = areas[bin].minY;
    rowHeight = 0;
    used = false;
  };
  /** Obstacles a w×h box at (x, y) would come within the padding of. */
  const hits = (w: number, h: number) =>
    blocked[bin].filter(
      (o) =>
        x < o.maxX + gap - EPS && o.minX - gap + EPS < x + w && y < o.maxY + gap - EPS && o.minY - gap + EPS < y + h,
    );
  /** Starts the next row: below this row's boxes, or past the obstacles in the way of an empty row. */
  const nextRow = (h: number) => {
    const area = areas[bin];
    if (rowHeight > 0) y += rowHeight + gap;
    else {
      const band = blocked[bin].filter((o) => y < o.maxY + gap - EPS && o.minY - gap + EPS < y + h);
      y = band.length ? Math.min(...band.map((o) => o.maxY + gap)) : area.maxY + 1;
    }
    x = area.minX;
    rowHeight = 0;
  };
  if (order.length) open(0);
  for (const box of order) {
    // Find a spot (from the current one on, in this bin or later ones) with room for this box.
    let oversize = false;
    for (;;) {
      const area = areas[bin];
      if (y + box.h > area.maxY + EPS) {
        if (!used && !blocked[bin].length && y <= area.minY + EPS) {
          oversize = true; // Too big even for an empty bin: put it here anyway.
          break;
        }
        open(bin + 1);
        continue;
      }
      if (x + box.w > area.maxX + EPS) {
        if (!used && !blocked[bin].length && x <= area.minX + EPS && y <= area.minY + EPS) {
          oversize = true;
          break;
        }
        nextRow(box.h);
        continue;
      }
      const hit = hits(box.w, box.h);
      if (!hit.length) break;
      x = Math.max(...hit.map((o) => o.maxX + gap));
    }
    placements.push({ item: box.item, bin, orientation: box.orientation, x, y, oversize });
    x += box.w + gap;
    rowHeight = Math.max(rowHeight, box.h);
    used = true;
    if (oversize) open(bin + 1);
  }
  placements.sort((a, b) => a.item - b.item);
  const binCount = Math.max(bins.length, ...placements.map((p) => p.bin + 1));
  return { placements, binCount };
}
