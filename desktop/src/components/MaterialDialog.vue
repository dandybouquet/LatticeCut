<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import { type MaterialEntry, useEditor } from "../stores/editor";
import Modal from "./Modal.vue";

/**
 * Picks a material preset: type to filter (every word must appear in the
 * name or type), Enter takes the top match, Esc cancels. `inherited` is the
 * name shown for "Default", which clears the setting.
 */
defineProps<{ selected: string | null; inherited: string }>();
const emit = defineEmits<{ pick: [key: string | null]; close: [] }>();

const editor = useEditor();
const query = ref("");
const search = ref<HTMLInputElement>();

const matches = computed<MaterialEntry[]>(() => {
  const words = query.value.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return editor.materials;
  const hits = editor.materials.filter((m) => {
    const text = `${m.name} ${m.type}`.toLowerCase();
    return words.every((w) => text.includes(w));
  });
  // Names that start with the query come first.
  const starts = (m: MaterialEntry) => (m.name.toLowerCase().startsWith(query.value.trim().toLowerCase()) ? 0 : 1);
  return [...hits].sort((a, b) => starts(a) - starts(b));
});

/** The matches grouped by type, in order; flat while searching. */
const groups = computed(() => {
  if (query.value.trim()) return [["", matches.value] as const];
  const map = new Map<string, MaterialEntry[]>();
  for (const m of matches.value) map.set(m.type, [...(map.get(m.type) ?? []), m]);
  return [...map];
});

function onEnter() {
  const top = matches.value[0];
  if (top) emit("pick", top.key);
}

onMounted(async () => {
  await nextTick();
  search.value?.focus();
});
</script>

<template>
  <Modal title="Material" @close="emit('close')">
    <input
      ref="search"
      v-model="query"
      type="search"
      class="field"
      placeholder="Search materials"
      aria-label="Search materials"
      @keydown.enter.prevent="onEnter"
    >
    <div class="-mx-1 max-h-[50vh] overflow-y-auto" role="listbox" aria-label="Materials">
      <button
        type="button"
        v-if="!query.trim()"
        class="flex w-full items-baseline justify-between gap-2 rounded px-2 py-1 text-left text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800"
        :class="{ 'bg-accent-500/15': selected === null }"
        role="option"
        :aria-selected="selected === null"
        @click="emit('pick', null)"
      >
        <span>Default ({{ inherited }})</span>
      </button>
      <template v-for="[ type, list ] in groups" :key="type">
        <div v-if="type" class="px-2 pt-2 pb-0.5 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">
          {{ type }}
        </div>
        <button
          type="button"
          v-for="(m, i) in list"
          :key="m.key"
          class="flex w-full items-baseline justify-between gap-2 rounded px-2 py-1 text-left text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800"
          :class="{
            'bg-accent-500/15': selected === m.key,
            'ring-1 ring-accent-500/60': query.trim() && type === '' && i === 0,
          }"
          role="option"
          :aria-selected="selected === m.key"
          @click="emit('pick', m.key)"
        >
          <span class="min-w-0 truncate">{{ m.name }}</span>
          <span class="shrink-0 text-xs text-zinc-500 tabular-nums">{{ m.force }} gf</span>
        </button>
      </template>
      <p v-if="!matches.length" class="px-2 py-3 text-xs text-zinc-500">No materials match “{{ query }}”.</p>
    </div>
    <template #actions>
      <span class="mr-auto self-center text-xs text-zinc-500"
        >{{ matches.length }} of {{ editor.materials.length }}</span
      >
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
    </template>
  </Modal>
</template>
