<script setup lang="ts">
import { computed } from "vue";
import { type MarkShapes, polygonsPath } from "../model/alignment";

/**
 * Scan alignment marks in the paper's corners: fixed, drawn above everything
 * at half opacity so the layout under them shows. Print draws them solid
 * (`alignmentItems`).
 */
const props = defineProps<{ marks: MarkShapes }>();
const white = computed(() => polygonsPath(props.marks.white));
const black = computed(() => polygonsPath(props.marks.black));
</script>

<template>
  <g aria-label="Scan alignment marks" opacity="0.5">
    <title>Scan alignment marks (fixed; printed and scanned before cutting)</title>
    <path :d="white" fill="#ffffff" class="stroke-zinc-400" stroke-width="1" vector-effect="non-scaling-stroke" />
    <path :d="black" fill="#000000" />
  </g>
</template>
