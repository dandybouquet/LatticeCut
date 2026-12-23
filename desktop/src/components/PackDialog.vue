<script setup lang="ts">
import { computed, ref } from "vue";
import { type AutoPlaceRotation, DEFAULT_PACK_OPTIONS, type PackSelectionOptions } from "../model/autoplace";
import Modal from "./Modal.vue";

/** Pack settings for the selected pieces on the current mat. `count` is how many are selected. */
const props = defineProps<{ initial: PackSelectionOptions; count: number }>();
const emit = defineEmits<{ run: [options: PackSelectionOptions]; close: [] }>();

const opts = ref<PackSelectionOptions>({ ...DEFAULT_PACK_OPTIONS, ...props.initial });

const ROTATIONS: { id: AutoPlaceRotation; label: string; title: string }[] = [
  { id: "fixed", label: "Fixed", title: "Keep each piece's current rotation" },
  { id: "90", label: "90°", title: "Turn pieces by any number of quarter turns" },
  { id: "any", label: "Any", title: "Turn pieces to any angle" },
];

const paddingInvalid = computed(() => !Number.isFinite(Number(opts.value.padding)) || Number(opts.value.padding) < 0);

function run() {
  if (paddingInvalid.value) return;
  emit("run", { ...opts.value, padding: Number(opts.value.padding) });
}
</script>

<template>
  <Modal title="Pack" @close="emit('close')">
    <p class="text-xs text-zinc-500">
      Packs the {{ count }} selected piece(s) together on this mat, around the pieces that aren't selected.
    </p>

    <label class="block">
      <span class="field-label">Algorithm</span>
      <select v-model="opts.algorithm" class="field">
        <option value="nesting">Nesting: fit shapes together tightly</option>
        <option value="rows">Rows: bounding boxes in rows (fast)</option>
      </select>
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
          <input v-model="opts.rotation" type="radio" name="pack-rotation" :value="r.id" class="sr-only">
          {{ r.label }}
        </label>
      </div>
    </fieldset>

    <template #actions>
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
      <button type="button" class="btn btn-primary" :disabled="paddingInvalid" @click="run">Pack</button>
    </template>
  </Modal>
</template>
