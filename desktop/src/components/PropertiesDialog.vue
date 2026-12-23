<script setup lang="ts">
import { computed } from "vue";
import type { CutSettingsOverride } from "../generated/CutSettingsOverride";
import { pieces } from "../model/tree";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import CutSettingsFields from "./CutSettingsFields.vue";
import Modal from "./Modal.vue";

/** File > Properties: file-wide settings. Edits apply at once and can be undone. */
const emit = defineEmits<{ close: [] }>();

const doc = useDocument();
const editor = useEditor();

const pieceCount = computed(() => pieces(doc.project.nodes).length);

function edit(label: string, fn: (cs: CutSettingsOverride) => void) {
  doc.mutate(`File ${label.toLowerCase()}`, (d) => fn(d.cut_settings));
}
</script>

<template>
  <Modal title="File properties" @close="emit('close')">
    <dl class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
      <dt class="text-zinc-500">File</dt>
      <dd class="truncate" :title="doc.path ?? undefined">{{ doc.path ?? doc.fileName }}</dd>
      <dt class="text-zinc-500">Contents</dt>
      <dd>{{ pieceCount }} piece(s), {{ doc.project.layouts.length }} layout(s)</dd>
    </dl>

    <div class="space-y-2.5 border-t border-zinc-200 pt-3 dark:border-zinc-800">
      <div>
        <div class="field-label">Cut settings</div>
        <p class="text-xs text-zinc-500">
          Override the app preferences for this file. Layouts and mats can override these.
        </p>
      </div>
      <CutSettingsFields :settings="doc.project.cut_settings" :inherited="editor.appCutSettings" @edit="edit" />
    </div>

    <template #actions>
      <button type="button" class="btn btn-primary" @click="emit('close')">Done</button>
    </template>
  </Modal>
</template>
