<script setup lang="ts">
import { computed } from "vue";
import type { Size } from "../generated/Size";

/**
 * Inch rulers just outside the top and left edges of an area at the origin
 * (a mat or a printed page), in world inches, like those printed on a
 * cutting mat.
 */
const props = defineProps<{
  size: Size;
  /** The stage is drawn mirrored (the back view): keep the numbers readable. */
  mirrored?: boolean;
}>();

/** Tick length by subdivision, inches: whole, half, quarter, eighth inches. */
const TICKS = [0.22, 0.15, 0.1, 0.06];
const ticks = (length: number) => {
  const out: { at: number; len: number }[] = [];
  for (let i = 0; i <= Math.round(length * 8); i++) {
    const level = i % 8 === 0 ? 0 : i % 4 === 0 ? 1 : i % 2 === 0 ? 2 : 3;
    out.push({ at: i / 8, len: TICKS[level] });
  }
  return out;
};
/** Ruler ticks as path data: up from the top edge and left from the left edge. */
const rulerPath = computed(() => {
  const top = ticks(props.size.width).map((t) => `M${t.at} 0V${-t.len}`);
  const left = ticks(props.size.height).map((t) => `M0 ${t.at}H${-t.len}`);
  return [...top, ...left].join("");
});
const inches = (length: number) => Array.from({ length: Math.floor(length) + 1 }, (_, i) => i);
/** Mirrors a label in place on the back view, so it still reads left to right. */
const flip = (x: number) => (props.mirrored ? `translate(${2 * x} 0) scale(-1 1)` : undefined);
</script>

<template>
  <g aria-hidden="true" pointer-events="none">
    <path :d="rulerPath" class="stroke-zinc-400" stroke-width="1" vector-effect="non-scaling-stroke" />
    <g class="fill-zinc-400" font-size="0.16" font-family="ui-monospace, monospace" text-anchor="middle">
      <text v-for="i in inches(size.width)" :key="`x${i}`" :x="i" y="-0.29" :transform="flip(i)">{{ i }}</text>
      <!-- The top ruler's 0 marks the corner for both. -->
      <text v-for="i in inches(size.height).slice(1)" :key="`y${i}`" x="-0.36" :y="i + 0.055" :transform="flip(-0.36)">
        {{ i }}
      </text>
    </g>
  </g>
</template>
