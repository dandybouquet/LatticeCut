<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { useFiles } from "../app/files";
import { APP_VERSION } from "../app/version";
import logo from "../assets/logo.svg";
import { getSettings, inTauri } from "../bridge";
import Modal from "./Modal.vue";

/**
 * Shown when the app opens: start a new project or reopen a recent one.
 * The app closes it as soon as a project is created, opened or imported
 * into (from here, the File menu or a shortcut). SVG files dropped on it
 * are imported into a new project.
 */
const emit = defineEmits<{ close: [] }>();
const files = useFiles();

const recent = ref<string[]>([]);
const dropping = ref(false);
const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;
const folder = (path: string) => path.slice(0, path.length - baseName(path).length).replace(/[\\/]$/, "");

const hasFiles = (e: DragEvent) => e.dataTransfer?.types.includes("Files") ?? false;
function onDragOver(e: DragEvent) {
  if (!hasFiles(e)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
  dropping.value = true;
}
function onDragLeave(e: DragEvent) {
  if (!e.relatedTarget) dropping.value = false;
}
async function onDrop(e: DragEvent) {
  if (!hasFiles(e)) return;
  e.preventDefault();
  dropping.value = false;
  const dropped = [...(e.dataTransfer?.files ?? [])];
  await files.newFile();
  await files.importSvgFiles(dropped);
}

onMounted(async () => {
  // Capture, so the drop lands here rather than on the window's blocker.
  window.addEventListener("dragover", onDragOver, true);
  window.addEventListener("dragleave", onDragLeave, true);
  window.addEventListener("drop", onDrop, true);
  if (inTauri) recent.value = (await getSettings().catch(() => null))?.recent_files ?? [];
});
onBeforeUnmount(() => {
  window.removeEventListener("dragover", onDragOver, true);
  window.removeEventListener("dragleave", onDragLeave, true);
  window.removeEventListener("drop", onDrop, true);
});
</script>

<template>
  <Modal title="Welcome to LatticeCut" @close="emit('close')">
    <div class="flex items-center gap-3">
      <div class="flex shrink-0 flex-col items-center gap-1">
        <img :src="logo" alt="LatticeCut" class="size-20">
        <span class="text-xs text-zinc-500">Version {{ APP_VERSION }}</span>
      </div>
      <div class="flex min-w-0 flex-1 flex-col gap-2">
        <!-- biome-ignore lint/a11y/noAutofocus: focus the main action when the splash dialog opens -->
        <button type="button" class="btn btn-primary w-full py-2" autofocus @click="files.newFile()">
          New Project
        </button>
        <button type="button" v-if="inTauri" class="btn w-full" @click="files.openFile()">Open Project…</button>
        <button type="button" v-else class="btn w-full" @click="files.loadDemo()">Open the demo project</button>
      </div>
    </div>

    <section aria-labelledby="splash-recent" class="border-t border-zinc-200 pt-3 dark:border-zinc-800">
      <h3 id="splash-recent" class="mb-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
        Recent Files
      </h3>
      <p v-if="!recent.length" class="text-xs text-zinc-500">
        {{ inTauri ? "No recent files yet." : "Recent files need the desktop app." }}
      </p>
      <ul v-else class="-mx-2 flex flex-col">
        <li v-for="path in recent" :key="path">
          <button
            type="button"
            class="w-full rounded px-2 py-1.5 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
            :title="path"
            @click="files.openFile(path)"
          >
            <span class="block truncate text-sm">{{ baseName(path) }}</span>
            <span class="block truncate text-[11px] text-zinc-500">{{ folder(path) }}</span>
          </button>
        </li>
      </ul>
    </section>

    <p
      class="rounded-lg border border-dashed px-3 py-2 text-center text-xs"
      :class="
        dropping
          ? 'border-accent-500 bg-accent-500/10 text-accent-600'
          : 'border-zinc-300 text-zinc-500 dark:border-zinc-700'
      "
    >
      Drop SVG files here to start a new project with them
    </p>

    <template #actions>
      <button type="button" class="btn" @click="emit('close')">Close</button>
    </template>
  </Modal>
</template>
