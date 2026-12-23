<script setup lang="ts">
import { computed, ref } from "vue";
import { useActions } from "../app/actions";
import { selectionBounds } from "../canvas/ops";
import type { Action } from "../generated/Action";
import { center, height, width } from "../geometry/bounds";
import { rotation, scaling, translation } from "../geometry/matrix";
import { paletteName } from "../model/palette";
import { findNode, pieces, topLevel } from "../model/tree";
import { canvasGeometry } from "../model/view";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import ColorDialog from "./ColorDialog.vue";
import Icon from "./Icon.vue";

/** The canvas selection's properties, as a toolbar row. */
const doc = useDocument();
const editor = useEditor();
const actions = useActions();
const picking = ref(false);

const ids = computed(() => topLevel(doc.project, doc.selection));
const single = computed(() => (ids.value.length === 1 ? findNode(doc.project, ids.value[0]) : null));
const selPieces = computed(() => pieces(ids.value.map((id) => findNode(doc.project, id)!).filter(Boolean)));
const bounds = computed(() => {
  const g = canvasGeometry(doc.project);
  return selectionBounds((id) => g.bounds.get(id) ?? null, ids.value);
});

/** The shared value, or null when the selection is mixed. */
function common<T>(values: T[]): T | null {
  return values.length && values.every((v) => v === values[0]) ? values[0] : null;
}
const color = computed(() => common(selPieces.value.map((p) => p.color)));
const action = computed(() => common(selPieces.value.map((p) => p.action)));
const colorName = computed(() => paletteName(doc.project.nodes, color.value));
const rotationValue = computed(() => single.value?.canvas_transform.rotation ?? null);

const fmt = (v: number) => String(Math.round(v * 1000) / 1000);

function num(e: Event): number | null {
  const v = Number((e.target as HTMLInputElement).value);
  return Number.isFinite(v) ? v : null;
}

function setPos(axis: "x" | "y", e: Event) {
  const v = num(e);
  const b = bounds.value;
  if (v === null || !b) return;
  actions.transformSelection("Move", axis === "x" ? translation(v - b.minX, 0) : translation(0, v - b.minY));
}

function setSize(axis: "w" | "h", e: Event) {
  const v = num(e);
  const b = bounds.value;
  if (v === null || v <= 0 || !b) return;
  const w = width(b);
  const h = height(b);
  let sx = axis === "w" && w > 0 ? v / w : 1;
  let sy = axis === "h" && h > 0 ? v / h : 1;
  if (editor.lockRatio) sx = sy = axis === "w" ? sx : sy;
  actions.transformSelection("Resize", scaling(sx, sy, { x: b.minX, y: b.minY }));
}

function setRotation(e: Event) {
  const v = num(e);
  const b = bounds.value;
  if (v === null || !b || rotationValue.value === null) return;
  actions.transformSelection("Rotate", rotation(v - rotationValue.value, center(b)));
}

const ACTIONS: { value: Action; label: string }[] = [
  { value: "cut", label: "Cut" },
  { value: "score", label: "Score" },
  { value: "draw", label: "Draw (pen)" },
  { value: "guide", label: "Guide" },
  { value: "print", label: "Print (both sides)" },
  { value: "print_front", label: "Print front" },
  { value: "print_back", label: "Print back" },
  { value: "palette", label: "Palette (names its color)" },
  { value: "none", label: "None (not in layouts)" },
];
</script>

<template>
  <div class="prop-bar" aria-label="Selection properties" role="toolbar">
    <span v-if="!ids.length" class="text-zinc-400">Select a piece or group.</span>
    <template v-else>
      <span class="max-w-40 truncate font-medium" :title="single?.name">{{
        single ? single.name : `${ids.length} items`
      }}</span>

      <template v-if="selPieces.length">
        <div class="sep" />
        <button
          type="button"
          class="flex items-center gap-1.5 rounded border border-zinc-300 px-1.5 py-0.5 hover:border-zinc-400 dark:border-zinc-700"
          :title="colorName ? `Color: ${colorName} (${color})` : 'Color'"
          aria-haspopup="dialog"
          @click="picking = true"
        >
          <span class="size-4 rounded-sm border border-black/15" :style="{ background: color ?? 'transparent' }" />
          <span v-if="colorName" class="max-w-32 truncate text-zinc-600 dark:text-zinc-300">{{ colorName }}</span>
          <span v-else class="font-mono text-zinc-500">{{ color ?? "mixed" }}</span>
        </button>
        <ColorDialog v-if="picking" :current="color" @pick="actions.setColor" @close="picking = false" />
        <select
          class="prop-field"
          title="Action"
          aria-label="Action"
          :value="action ?? ''"
          @change="actions.setAction(($event.target as HTMLSelectElement).value as Action)"
        >
          <option v-if="!action" value="" disabled>Mixed</option>
          <option v-for="a in ACTIONS" :key="a.value" :value="a.value">{{ a.label }}</option>
        </select>
      </template>

      <button
        type="button"
        v-if="single?.kind === 'group'"
        class="tool"
        :class="{ 'tool-on': single.attached }"
        :title="
          single.attached
            ? 'Attached: placed on mats as one piece (Alt+A)'
            : 'Attach: place on mats as one piece (Alt+A)'
        "
        aria-label="Attached"
        :aria-pressed="single.attached"
        @click="actions.setAttached(single.id, !single.attached)"
      >
        <Icon name="paperclip" :size="14" />
      </button>

      <template v-if="bounds">
        <div class="sep" />
        <label class="prop-label"
          >X
          <input
            class="prop-field w-16 font-mono"
            type="number"
            step="0.125"
            :value="fmt(bounds.minX)"
            @change="setPos('x', $event)"
          ></label
        >
        <label class="prop-label"
          >Y
          <input
            class="prop-field w-16 font-mono"
            type="number"
            step="0.125"
            :value="fmt(bounds.minY)"
            @change="setPos('y', $event)"
          ></label
        >
        <label class="prop-label"
          >W
          <input
            class="prop-field w-16 font-mono"
            type="number"
            min="0.01"
            step="0.125"
            :value="fmt(width(bounds))"
            @change="setSize('w', $event)"
          ></label
        >
        <label class="prop-label"
          >H
          <input
            class="prop-field w-16 font-mono"
            type="number"
            min="0.01"
            step="0.125"
            :value="fmt(height(bounds))"
            @change="setSize('h', $event)"
          ></label
        >
        <span class="text-zinc-400">in</span>
        <label v-if="rotationValue !== null" class="prop-label">
          <Icon name="rotateCw" :size="13" />
          <input
            class="prop-field w-14 font-mono"
            type="number"
            step="15"
            title="Rotation (°)"
            aria-label="Rotation (degrees)"
            :value="fmt(rotationValue)"
            @change="setRotation"
          >°
        </label>
      </template>
    </template>
  </div>
</template>
