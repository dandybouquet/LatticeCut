import { onBeforeUnmount, type Ref, ref, shallowRef, watch } from "vue";
import { buildJob, inTauri } from "../bridge";
import type { CutJob } from "../generated/CutJob";
import type { CutSettings } from "../generated/CutSettings";
import type { Layout } from "../generated/Layout";
import type { Mat } from "../generated/Mat";
import type { Pass } from "../generated/Pass";
import type { Point } from "../generated/Point";
import type { Project } from "../generated/Project";
import { apply } from "../geometry/matrix";
import { flatten } from "../geometry/path";
import { alignmentProblem, alignmentScans } from "./alignment";
import { layoutGeometry, matCutSettings } from "./layout";
import { isPrint } from "./print";

const dist = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);

export function pathLength(path: Point[]): number {
  let total = 0;
  for (let i = 1; i < path.length; i++) total += dist(path[i - 1], path[i]);
  return total;
}

/** Tool-down length of a pass, inches. */
export function passLength(pass: Pass): number {
  return pass.paths.reduce((s, p) => s + pathLength(p), 0);
}

/** Tool-up travel between paths from the mat origin, inches. */
export function travelLength(job: CutJob): number {
  let head = { x: 0, y: 0 };
  let total = 0;
  for (const path of job.passes.flatMap((p) => p.paths)) {
    total += dist(head, path[0]);
    head = path[path.length - 1];
  }
  return total;
}

/**
 * A rough job for the browser preview, which has no backend: pieces in
 * layout order, pen drawing, then scores, then cuts, curves sampled, no path ordering. The
 * desktop app always uses the real job from Rust.
 */
export function approximateJob(project: Project, layout: Layout, mat: Mat, app: CutSettings): CutJob {
  const draws: Point[][] = [];
  const scores: Point[][] = [];
  const cuts: Point[][] = [];
  for (const placed of layoutGeometry(project, layout, app).values()) {
    if (placed.instance.mat_id !== mat.id) continue;
    for (const s of placed.shapes) {
      if (s.piece.action === "guide" || isPrint(s.piece.action)) continue;
      const lines = flatten(s.piece.path).map((line) => line.map((p) => apply(s.matrix, p)));
      (s.piece.action === "draw" ? draws : s.piece.action === "score" ? scores : cuts).push(
        ...lines.filter((l) => l.length >= 2),
      );
    }
  }
  const cs = matCutSettings(project, layout, mat, app);
  const size = cs.mat_size;
  const passes: Pass[] = [];
  if (draws.length) passes.push({ tool: "pen", force: null, paths: draws });
  if (scores.length) passes.push({ tool: cs.score_tool, force: null, paths: scores });
  if (cuts.length) passes.push({ tool: cs.cut_tool, force: null, paths: cuts });
  return {
    name: mat.name,
    material: { key: cs.material, name: cs.material, force: 0 },
    mat_size: size,
    paper_area: {
      x: 0,
      y: 0,
      width: Math.min(cs.paper_size.width, size.width),
      height: Math.min(cs.paper_size.height, size.height),
    },
    passes,
    alignment:
      cs.scan_alignment && !alignmentProblem(cs.paper_size, cs.alignment_width, cs.alignment_thickness)
        ? alignmentScans(cs.paper_size, cs.alignment_width)
        : undefined,
  };
}

export interface JobState {
  job: Ref<CutJob | null>;
  error: Ref<string | null>;
  loading: Ref<boolean>;
  /** True when `job` is the browser preview's approximation. */
  approximate: Ref<boolean>;
}

/**
 * Keeps the cut job for the given mat up to date, rebuilding it (debounced)
 * whenever the project or the selection changes.
 */
export function useJob(
  source: () => { project: Project; layout: Layout | null; mat: Mat | null },
  app: () => CutSettings,
): JobState {
  const job = shallowRef<CutJob | null>(null);
  const error = ref<string | null>(null);
  const loading = ref(false);
  const approximate = ref(!inTauri);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let request = 0;

  async function rebuild() {
    const { project, layout, mat } = source();
    const id = ++request;
    if (!layout || !mat) {
      job.value = null;
      error.value = null;
      return;
    }
    if (!inTauri) {
      const j = approximateJob(project, layout, mat, app());
      job.value = j.passes.length ? j : null;
      error.value = j.passes.length ? null : "nothing to cut on this mat";
      return;
    }
    loading.value = true;
    try {
      const j = await buildJob(project, layout.id, mat.id);
      if (id !== request) return;
      job.value = j;
      error.value = null;
    } catch (e) {
      if (id !== request) return;
      job.value = null;
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      if (id === request) loading.value = false;
    }
  }

  watch(
    source,
    () => {
      clearTimeout(timer);
      timer = setTimeout(rebuild, 120);
    },
    { immediate: true },
  );
  onBeforeUnmount(() => clearTimeout(timer));

  return { job, error, loading, approximate };
}
