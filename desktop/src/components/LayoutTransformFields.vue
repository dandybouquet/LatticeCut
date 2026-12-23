<script setup lang="ts">
import { computed } from "vue";
import { useActions } from "../app/actions";
import { selectionBounds } from "../canvas/ops";
import { center, height, width } from "../geometry/bounds";
import { rotation, translation } from "../geometry/matrix";
import type { PlacedInstance } from "../model/layout";
import { useDocument } from "../stores/document";
import Icon from "./Icon.vue";

/**
 * Position, size and rotation of the selected placements, for the layout
 * view's toolbar. Always shown; disabled while nothing is selected. Size
 * comes from the canvas, so it is read-only; rotation needs a single item.
 */
const props = defineProps<{ placed: PlacedInstance[] }>();

const doc = useDocument();
const actions = useActions();

const selected = computed(() =>
  props.placed.filter((p) => doc.layoutSelection.includes(p.instance.id) && p.instance.mat_id === doc.activeMatId),
);
const single = computed(() => (selected.value.length === 1 ? selected.value[0] : null));
const bounds = computed(() =>
  selectionBounds(
    (id) => props.placed.find((p) => p.instance.id === id)?.bounds ?? null,
    selected.value.map((p) => p.instance.id),
  ),
);

const fmt = (v: number | undefined) => (v === undefined ? "" : String(Math.round(v * 1000) / 1000));
const num = (e: Event) => {
  const v = Number((e.target as HTMLInputElement).value);
  return Number.isFinite(v) ? v : null;
};

function setPos(axis: "x" | "y", e: Event) {
  const v = num(e);
  const b = bounds.value;
  if (v === null || !b) return;
  actions.transformSelection("Move", axis === "x" ? translation(v - b.minX, 0) : translation(0, v - b.minY));
}

function setRotation(e: Event) {
  const v = num(e);
  const s = single.value;
  if (v === null || !s?.bounds) return;
  actions.transformSelection("Rotate", rotation(v - s.instance.rotation, center(s.bounds)));
}
</script>

<template>
  <fieldset class="m-0 flex min-w-0 items-center gap-2 border-0 p-0 text-xs" aria-label="Placement">
    <label class="prop-label"
      >X
      <input
        class="prop-field w-16 font-mono disabled:opacity-50"
        type="number"
        step="0.125"
        :disabled="!bounds"
        :value="fmt(bounds?.minX)"
        @change="setPos('x', $event)"
      ></label
    >
    <label class="prop-label"
      >Y
      <input
        class="prop-field w-16 font-mono disabled:opacity-50"
        type="number"
        step="0.125"
        :disabled="!bounds"
        :value="fmt(bounds?.minY)"
        @change="setPos('y', $event)"
      ></label
    >
    <label class="prop-label" title="Size comes from the canvas"
      >W
      <input
        class="prop-field w-16 font-mono opacity-60"
        readonly
        :disabled="!bounds"
        :value="bounds ? fmt(width(bounds)) : ''"
      ></label
    >
    <label class="prop-label" title="Size comes from the canvas"
      >H
      <input
        class="prop-field w-16 font-mono opacity-60"
        readonly
        :disabled="!bounds"
        :value="bounds ? fmt(height(bounds)) : ''"
      ></label
    >
    <label class="prop-label" title="Rotation (°)">
      <Icon name="rotateCw" :size="13" />
      <input
        class="prop-field w-14 font-mono disabled:opacity-50"
        type="number"
        step="15"
        aria-label="Rotation (degrees)"
        :disabled="!single"
        :value="fmt(single?.instance.rotation)"
        @change="setRotation"
      >°
    </label>
  </fieldset>
</template>
