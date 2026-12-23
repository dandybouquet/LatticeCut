<script setup lang="ts">
import type { Mat } from "../generated/Mat";
import type { Size } from "../generated/Size";
import type { Bounds } from "../geometry/bounds";
import EdgeRulers from "./EdgeRulers.vue";

/**
 * The mat under a layout stage: its border, cutting area, the paper and the
 * margin, and optionally rulers on the border along the top and left edges,
 * like those printed on a cutting mat.
 */
defineProps<{
  frame: Bounds;
  size: Size;
  paper: Size;
  mat: Mat;
  usable: Bounds | null;
  margin: number;
  /** Rulers on the mat's border. */
  rulers?: boolean;
  /** The stage is drawn mirrored (the back view): keep the numbers readable. */
  mirrored?: boolean;
}>();
</script>

<template>
  <g pointer-events="none">
    <!-- Mat border (visual only), then the mat's cutting area. -->
    <rect
      :x="frame.minX"
      :y="frame.minY"
      :width="frame.maxX - frame.minX"
      :height="frame.maxY - frame.minY"
      rx="0.35"
      class="fill-zinc-800 stroke-zinc-700"
      stroke-width="1"
      vector-effect="non-scaling-stroke"
    />
    <rect
      :width="size.width"
      :height="size.height"
      class="fill-zinc-900 stroke-zinc-600"
      stroke-width="1"
      vector-effect="non-scaling-stroke"
    />
    <rect
      :width="paper.width"
      :height="paper.height"
      :fill="mat.color ?? '#ffffff'"
      fill-opacity="0.18"
      class="stroke-zinc-400 dark:stroke-zinc-500"
      stroke-width="1"
      vector-effect="non-scaling-stroke"
    />
    <EdgeRulers v-if="rulers" :size="size" :mirrored="mirrored" />
    <rect
      v-if="usable && margin > 0"
      :x="usable.minX"
      :y="usable.minY"
      :width="usable.maxX - usable.minX"
      :height="usable.maxY - usable.minY"
      fill="none"
      class="stroke-zinc-400"
      stroke-width="1"
      stroke-dasharray="4 4"
      vector-effect="non-scaling-stroke"
    />
  </g>
</template>
