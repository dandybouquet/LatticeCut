<script setup lang="ts">
import { computed, ref } from "vue";
import { palette } from "../model/palette";
import { walk } from "../model/tree";
import { useDocument } from "../stores/document";
import Modal from "./Modal.vue";

/** Picks a color: the file's palette, the other colors already in the file, or any other. */
const props = withDefaults(defineProps<{ current: string | null; title?: string }>(), { title: "Color" });
const emit = defineEmits<{ pick: [color: string]; close: [] }>();

const doc = useDocument();
const custom = ref(props.current ?? "#000000");
const current = computed(() => props.current?.toLowerCase() ?? null);

/** The file's named colors, in tree order. */
const named = computed(() => palette(doc.project.nodes));
const nameOf = (color: string) => named.value.find((e) => e.color === color.toLowerCase())?.name ?? null;

/** Other colors pieces use, with how many pieces use each, most used first. */
const swatches = computed(() => {
  const inPalette = new Set(named.value.map((e) => e.color));
  const counts = new Map<string, number>();
  walk(doc.project.nodes, (n) => {
    if (n.kind !== "piece" || n.action === "palette") return;
    const c = n.color.toLowerCase();
    if (!inPalette.has(c)) counts.set(c, (counts.get(c) ?? 0) + 1);
  });
  return [...counts].sort((a, b) => b[1] - a[1]).map(([color, count]) => ({ color, count }));
});

function pick(color: string) {
  emit("pick", color);
  emit("close");
}
</script>

<template>
  <Modal :title="title" @close="emit('close')">
    <template v-if="named.length">
      <p class="text-xs text-zinc-500">Palette</p>
      <div class="flex flex-wrap gap-1.5" role="listbox" aria-label="Palette">
        <button
          type="button"
          v-for="e in named"
          :key="e.color"
          role="option"
          :aria-selected="e.color === current"
          class="flex max-w-48 items-center gap-1.5 rounded-md border border-zinc-300 py-0.5 pr-2 pl-0.5 text-xs outline-offset-2 hover:border-zinc-400 focus-visible:outline-2 focus-visible:outline-accent-500 dark:border-zinc-700 dark:hover:border-zinc-500"
          :class="{ 'border-accent-500 ring-1 ring-accent-500 dark:border-accent-500': e.color === current }"
          :title="`${e.name} · ${e.color}`"
          @click="pick(e.color)"
        >
          <span class="size-5 shrink-0 rounded border border-black/15" :style="{ background: e.color }" />
          <span class="truncate">{{ e.name }}</span>
        </button>
      </div>
    </template>
    <p class="text-xs text-zinc-500">{{ named.length ? "Other colors in this file" : "Colors in this file" }}</p>
    <div v-if="swatches.length" class="grid grid-cols-8 gap-1.5" role="listbox" aria-label="Colors in this file">
      <button
        type="button"
        v-for="s in swatches"
        :key="s.color"
        role="option"
        :aria-selected="s.color === current"
        class="aspect-square rounded border border-black/15 outline-offset-2 hover:scale-110 focus-visible:outline-2 focus-visible:outline-accent-500"
        :class="{
          'ring-2 ring-accent-500 ring-offset-1 dark:ring-offset-zinc-900': s.color === current,
        }"
        :style="{ background: s.color }"
        :title="`${s.color} · ${s.count} piece(s)`"
        :aria-label="s.color"
        @click="pick(s.color)"
      />
    </div>
    <p v-else class="text-xs text-zinc-400">{{ named.length ? "None." : "No pieces yet." }}</p>
    <div class="flex items-center gap-2 border-t border-zinc-200 pt-3 dark:border-zinc-800">
      <label class="flex flex-1 items-center gap-2 text-xs text-zinc-500">
        Other
        <input
          v-model="custom"
          type="color"
          class="h-7 w-10 cursor-pointer rounded border border-zinc-300 bg-transparent dark:border-zinc-700"
        >
        <span class="font-mono">{{ custom }}</span>
        <span v-if="nameOf(custom)" class="truncate text-zinc-700 dark:text-zinc-300">{{ nameOf(custom) }}</span>
      </label>
    </div>
    <template #actions>
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
      <button type="button" class="btn btn-primary" @click="pick(custom)">Use {{ nameOf(custom) ?? custom }}</button>
    </template>
  </Modal>
</template>
