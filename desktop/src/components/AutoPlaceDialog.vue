<script setup lang="ts">
import { computed, ref } from "vue";
import { type AutoPlaceOptions, type AutoPlaceRotation, DEFAULT_AUTO_PLACE_OPTIONS } from "../model/autoplace";
import Modal from "./Modal.vue";

/**
 * Auto Place settings. `unplaced` is how many units have no instance yet;
 * keeping existing mats with nothing unplaced has nothing to do. With
 * `selected`, it places only that many chosen units (`unplaced` counts
 * those) and never rebuilds the other mats.
 */
const props = defineProps<{ initial: AutoPlaceOptions; unplaced: number; selected?: number }>();
const emit = defineEmits<{ run: [options: AutoPlaceOptions]; close: [] }>();

const opts = ref<AutoPlaceOptions>({ ...DEFAULT_AUTO_PLACE_OPTIONS, ...props.initial });

const ROTATIONS: { id: AutoPlaceRotation; label: string; title: string }[] = [
  { id: "fixed", label: "Fixed", title: "Never rotate pieces" },
  { id: "90", label: "90°", title: "Rotate pieces by any number of quarter turns" },
  { id: "any", label: "Any", title: "Rotate pieces to any angle" },
];

const copiesInvalid = computed(() => !Number.isInteger(Number(opts.value.copies)) || Number(opts.value.copies) < 1);
const paddingInvalid = computed(() => !Number.isFinite(Number(opts.value.padding)) || Number(opts.value.padding) < 0);
const nothingToDo = computed(() => opts.value.keepExisting && props.unplaced === 0);

function run() {
  if (copiesInvalid.value || paddingInvalid.value || nothingToDo.value) return;
  emit("run", { ...opts.value, copies: Number(opts.value.copies), padding: Number(opts.value.padding) });
}
</script>

<template>
  <Modal :title="selected ? `Auto Place ${selected} Selected` : 'Auto Place'" @close="emit('close')">
    <label class="block">
      <span class="field-label">Algorithm</span>
      <select v-model="opts.algorithm" class="field">
        <option value="nesting">Nesting: fit shapes together tightly</option>
        <option value="rows">Rows: bounding boxes in rows (fast)</option>
      </select>
    </label>

    <div class="grid grid-cols-2 gap-2">
      <label class="block">
        <span class="field-label">Copies</span>
        <input
          v-model.number="opts.copies"
          class="field font-mono"
          type="number"
          min="1"
          step="1"
          :class="{ 'border-red-500': copiesInvalid }"
        >
      </label>
      <label class="block">
        <span class="field-label">Padding (in)</span>
        <input
          v-model.number="opts.padding"
          class="field font-mono"
          type="number"
          min="0"
          step="0.01"
          :class="{ 'border-red-500': paddingInvalid }"
        >
      </label>
    </div>

    <fieldset>
      <legend class="field-label">Rotation</legend>
      <div class="flex gap-1">
        <label
          v-for="r in ROTATIONS"
          :key="r.id"
          class="btn flex-1 cursor-default py-1 text-center text-xs has-focus-visible:ring-2 has-focus-visible:ring-accent-500"
          :class="{ 'btn-primary': opts.rotation === r.id }"
          :title="r.title"
        >
          <input v-model="opts.rotation" type="radio" name="autoplace-rotation" :value="r.id" class="sr-only">
          {{ r.label }}
        </label>
      </div>
    </fieldset>

    <label class="flex items-start gap-2">
      <input v-model="opts.separateColors" type="checkbox" class="mt-0.5 accent-accent-500">
      <span>
        Separate colors
        <span class="block text-xs text-zinc-500"
          >Put each color on its own mats; otherwise all pieces share mats.</span
        >
      </span>
    </label>

    <label class="flex items-start gap-2">
      <input v-model="opts.keepExisting" type="checkbox" class="mt-0.5 accent-accent-500">
      <span>
        Keep existing
        <span v-if="selected" class="block text-xs text-zinc-500">
          Leave mats and placed pieces as they are and place only the selected pieces that aren't placed yet. Off
          removes every mat and places only the selected pieces.
        </span>
        <span v-else class="block text-xs text-zinc-500">
          Leave mats and placed pieces as they are and place only unplaced pieces. Off removes every mat and places
          everything again.
        </span>
      </span>
    </label>

    <p v-if="nothingToDo" class="text-xs text-zinc-500">
      {{ selected ? "The selected pieces are already placed." : "Everything is already placed." }}
    </p>

    <template #actions>
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
      <button
        type="button"
        class="btn btn-primary"
        :disabled="copiesInvalid || paddingInvalid || nothingToDo"
        @click="run"
      >
        Place
      </button>
    </template>
  </Modal>
</template>
