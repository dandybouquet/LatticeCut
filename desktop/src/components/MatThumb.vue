<script setup lang="ts">
import { computed } from "vue";
import { imageSrc } from "../bridge";
import type { CutSettings } from "../generated/CutSettings";
import type { Mat } from "../generated/Mat";
import { toSvg } from "../geometry/matrix";
import type { PlacedShape } from "../model/layout";
import { isPrint, outlineClipId } from "../model/print";

/** A small picture of a mat with its pieces (front side). */
const props = defineProps<{ mat: Mat; settings: CutSettings; shapes: PlacedShape[] }>();

const size = computed(() => props.settings.mat_size);
const paper = computed(() => props.settings.paper_size);
</script>

<template>
  <svg
    :viewBox="`-0.25 -0.25 ${size.width + 0.5} ${size.height + 0.5}`"
    class="h-full w-full"
    preserveAspectRatio="xMidYMid meet"
    aria-hidden="true"
  >
    <rect :width="size.width" :height="size.height" rx="0.3" class="fill-zinc-300 dark:fill-zinc-700" />
    <rect
      :width="paper.width"
      :height="paper.height"
      :fill="mat.color ?? '#ffffff'"
      fill-opacity="0.25"
      class="stroke-zinc-400"
      stroke-width="0.05"
    />
    <template v-for="(s, i) in shapes" :key="i">
      <g
        v-if="s.piece.image && s.piece.action !== 'print_back'"
        :transform="toSvg(s.matrix)"
        :clip-path="`url(#${outlineClipId(s.piece.path)})`"
      >
        <clipPath :id="outlineClipId(s.piece.path)"><path :d="s.piece.path" /></clipPath>
        <image
          :href="imageSrc(s.piece.image.href)"
          :width="s.piece.image.width"
          :height="s.piece.image.height"
          :transform="`matrix(${s.piece.image.matrix.join(' ')})`"
          preserveAspectRatio="none"
        />
      </g>
      <path
        v-if="!(isPrint(s.piece.action) && s.piece.image)"
        :d="s.piece.path"
        :transform="toSvg(s.matrix)"
        :stroke="s.piece.color"
        fill="none"
        stroke-width="1"
        vector-effect="non-scaling-stroke"
      />
    </template>
  </svg>
</template>
