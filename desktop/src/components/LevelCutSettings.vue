<script setup lang="ts">
import { computed } from "vue";
import type { CutSettingsOverride } from "../generated/CutSettingsOverride";
import type { Project } from "../generated/Project";
import { resolveCutSettings } from "../model/layout";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import CutSettingsFields from "./CutSettingsFields.vue";

/** Cut-settings overrides for the whole file or for the active layout. */
const props = defineProps<{
  level: "file" | "layout";
  /** Inside a tabbed panel: always open, with a short note instead of a title. */
  embedded?: boolean;
}>();

const doc = useDocument();
const editor = useEditor();
const layout = computed(() => doc.activeLayout!);

const settings = computed(() => (props.level === "file" ? doc.project.cut_settings : layout.value.cut_settings));
const inherited = computed(() =>
  props.level === "file" ? editor.appCutSettings : resolveCutSettings(editor.appCutSettings, doc.project.cut_settings),
);
const overrides = computed(() => Object.keys(settings.value).length);

function target(d: Project): CutSettingsOverride | undefined {
  return props.level === "file" ? d.cut_settings : d.layouts.find((l) => l.id === layout.value.id)?.cut_settings;
}

function edit(label: string, fn: (cs: CutSettingsOverride) => void) {
  const prefix = props.level === "file" ? "File" : "Layout";
  doc.mutate(`${prefix} ${label.toLowerCase()}`, (d) => {
    const cs = target(d);
    if (cs) fn(cs);
  });
}
</script>

<template>
  <div v-if="embedded" class="space-y-2.5 p-3 text-sm">
    <p class="text-[11px] text-zinc-500">
      {{ level === "file" ? "For the whole file" : "For every mat in this layout" }}; each mat can override them.
      <template v-if="overrides">{{ overrides }} set here.</template>
    </p>
    <CutSettingsFields :settings="settings" :inherited="inherited" @edit="edit" />
  </div>
  <details v-else class="group border-t border-zinc-200 dark:border-zinc-800">
    <summary class="pane-title flex cursor-pointer list-none items-center justify-between">
      <span>{{ level === "file" ? "File cut settings" : "Layout cut settings" }}</span>
      <span class="font-normal normal-case text-zinc-500">{{ overrides ? `${overrides} set` : "defaults" }}</span>
    </summary>
    <div class="space-y-2.5 p-3 text-sm">
      <CutSettingsFields :settings="settings" :inherited="inherited" @edit="edit" />
    </div>
  </details>
</template>
