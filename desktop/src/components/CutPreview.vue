<script setup lang="ts">
import { computed } from "vue";
import type { CutJob } from "../generated/CutJob";
import type { Point } from "../generated/Point";
import type { ToolKind } from "../generated/ToolKind";

/**
 * A cut job drawn over the mat in a canvas stage's world (inches): its
 * paths in run order, travel moves, alignment scans and the tool head.
 * Lines and dots keep their screen size at any zoom.
 */
const props = defineProps<{
  job: CutJob | null;
  /** Draw tool-up moves between paths. */
  showTravel: boolean;
  /** Paths up to this index (in run order) are drawn as done; null shows all. */
  step: number | null;
  /** Hide the run order: used for the browser approximation. */
  approximate: boolean;
  /** Live tool position, if the device reports it. */
  head?: Point | null;
  /** The stage's zoom, screen pixels per inch. */
  zoom: number;
}>();

const TOOL_STYLE: Record<ToolKind, { class: string; dash?: string }> = {
  blade: { class: "stroke-accent-500" },
  scorer: { class: "stroke-amber-400", dash: "5 4" },
  pen: { class: "stroke-sky-400" },
};

const pts = (path: Point[]) => path.map((p) => `${p.x},${p.y}`).join(" ");
/** A length in screen pixels, in inches. */
const px = (n: number) => n / props.zoom;

/** Every path in run order with its tool. */
const runs = computed(() =>
  (props.job?.passes ?? []).flatMap((pass) => pass.paths.map((path) => ({ tool: pass.tool, path }))),
);

const travel = computed(() => {
  const out: [Point, Point][] = [];
  let head: Point = { x: 0, y: 0 };
  for (const r of runs.value) {
    out.push([head, r.path[0]]);
    head = r.path[r.path.length - 1];
  }
  return out;
});

const isDone = (i: number) => props.step === null || i < props.step;
</script>

<template>
  <g>
    <!-- Print alignment: each mark's scans (red, toward where they stop) and its reference point. -->
    <g v-if="job?.alignment" aria-label="Print alignment scans">
      <title>Print alignment: scanned before cutting</title>
      <template v-for="m in job.alignment.marks" :key="m.name">
        <line
          v-for="(l, i) in [...m.x_scans, ...m.y_scans]"
          :key="i"
          :x1="l.start.x"
          :y1="l.start.y"
          :x2="l.end.x"
          :y2="l.end.y"
          class="stroke-red-500"
          stroke-width="1.2"
          stroke-dasharray="3 2"
          vector-effect="non-scaling-stroke"
        />
        <circle :cx="m.expected.x" :cy="m.expected.y" :r="px(3)" class="fill-red-500" />
      </template>
    </g>

    <g v-if="showTravel && !approximate" class="stroke-zinc-500" fill="none">
      <line
        v-for="([ a, b ], i) in travel"
        :key="i"
        :x1="a.x"
        :y1="a.y"
        :x2="b.x"
        :y2="b.y"
        stroke-width="1"
        stroke-dasharray="3 3"
        vector-effect="non-scaling-stroke"
        :opacity="isDone(i) ? 0.9 : 0.25"
      />
    </g>

    <g fill="none" stroke-linejoin="round" stroke-linecap="round">
      <polyline
        v-for="(r, i) in runs"
        :key="i"
        :points="pts(r.path)"
        :class="TOOL_STYLE[r.tool].class"
        :stroke-dasharray="TOOL_STYLE[r.tool].dash"
        :stroke-width="step !== null && i === step - 1 ? 3.5 : 1.5"
        vector-effect="non-scaling-stroke"
        :opacity="isDone(i) ? 1 : 0.2"
      />
    </g>

    <!-- Start of each path, and the origin. -->
    <g v-if="!approximate">
      <circle
        v-for="(r, i) in runs"
        :key="i"
        :cx="r.path[0].x"
        :cy="r.path[0].y"
        :r="px(2.7)"
        class="fill-white"
        :opacity="isDone(i) ? 0.85 : 0.2"
      />
    </g>
    <circle cx="0" cy="0" :r="px(5)" class="fill-fuchsia-500" />

    <!-- Live tool position, drawn in screen pixels. -->
    <g v-if="head" :transform="`translate(${head.x} ${head.y}) scale(${px(1)})`" class="pointer-events-none">
      <circle r="13" class="fill-amber-300/20 stroke-amber-300" stroke-width="1.8" />
      <path d="M-21 0H-6M6 0H21M0 -21V-6M0 6V21" class="stroke-amber-300" stroke-width="1.8" />
      <circle r="2.4" class="fill-amber-300" />
    </g>
  </g>
</template>
