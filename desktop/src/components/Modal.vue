<script setup lang="ts">
import { onMounted, ref } from "vue";

/** A modal dialog (native `<dialog>`: focus is trapped, Esc closes it). */
defineProps<{
  title: string;
  /** Room for a document rather than a form. */
  wide?: boolean;
  /** Room for a form with a sidebar beside it. */
  sidebar?: boolean;
}>();
const emit = defineEmits<{ close: [] }>();

const el = ref<HTMLDialogElement>();
onMounted(() => el.value?.showModal());
</script>

<template>
  <dialog
    ref="el"
    class="m-auto max-w-[calc(100vw-2rem)] rounded-xl border border-zinc-200 bg-white p-0 text-zinc-800 shadow-xl backdrop:bg-black/30 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
    :class="wide ? 'w-[64rem]' : sidebar ? 'w-[72rem]' : 'w-[26rem]'"
    :aria-label="title"
    @cancel.prevent="emit('close')"
  >
    <div class="pane-title">{{ title }}</div>
    <div class="space-y-2.5 overflow-y-auto p-4 text-sm" :class="wide ? 'max-h-[80vh]' : 'max-h-[70vh]'">
      <slot />
    </div>
    <div class="flex justify-end gap-2 border-t border-zinc-200 px-4 py-3 dark:border-zinc-800">
      <slot name="actions" />
    </div>
  </dialog>
</template>
