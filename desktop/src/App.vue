<script setup lang="ts">
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { message } from "@tauri-apps/plugin-dialog";
import { type Component, onBeforeUnmount, onMounted, watch, watchEffect } from "vue";
import { useCommands } from "./app/commands";
import { loadConfig } from "./app/config";
import { useFiles } from "./app/files";
import { keyedRecently, useShortcuts } from "./app/shortcuts";
import { APP_VERSION } from "./app/version";
import logo from "./assets/logo.svg";
import { backendVersion, inTauri, takeStartupFile } from "./bridge";
import ContextMenu from "./components/ContextMenu.vue";
import DeviceBar from "./components/DeviceBar.vue";
import DocsDialog from "./components/DocsDialog.vue";
import PreferencesDialog from "./components/PreferencesDialog.vue";
import PropertiesDialog from "./components/PropertiesDialog.vue";
import SplashDialog from "./components/SplashDialog.vue";
import type { MenuAction } from "./generated/MenuAction";
import { useDevice } from "./stores/device";
import { useDocument } from "./stores/document";
import { useEditor, type ViewId } from "./stores/editor";
import { useNotices } from "./stores/notices";
import CanvasView from "./views/CanvasView.vue";
import CutView from "./views/CutView.vue";
import LayoutView from "./views/LayoutView.vue";
import PrintView from "./views/PrintView.vue";

const views: { id: ViewId; label: string; component: Component }[] = [
  { id: "canvas", label: "Canvas", component: CanvasView },
  { id: "layout", label: "Layout", component: LayoutView },
  { id: "print", label: "Print", component: PrintView },
  { id: "cut", label: "Cut", component: CutView },
];

const doc = useDocument();
const editor = useEditor();
const notices = useNotices();
const files = useFiles();
const device = useDevice();
const commands = useCommands();
useShortcuts();

const title = () => `${doc.fileName}${doc.dirty ? " •" : ""} — LatticeCut ${APP_VERSION}`;
watchEffect(() => {
  const t = title();
  document.title = t;
  if (inTauri) void getCurrentWindow().setTitle(t);
});

// The welcome splash (shown at startup, or with F5) closes once a project is
// created, opened or imported into.
watch(
  () => doc.project,
  () => {
    if (editor.dialog === "splash") editor.dialog = null;
  },
);

const cleanups: (() => void)[] = [];

/**
 * Files dropped outside a drop target would make the webview open them,
 * losing the project; swallow those drops. The canvas handles its own drops
 * before they get here.
 */
function blockFileDrop(e: DragEvent) {
  if (!e.defaultPrevented && e.dataTransfer?.types.includes("Files")) {
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
  }
}

onMounted(async () => {
  window.addEventListener("dragover", blockFileDrop);
  window.addEventListener("drop", blockFileDrop);
  cleanups.push(() => {
    window.removeEventListener("dragover", blockFileDrop);
    window.removeEventListener("drop", blockFileDrop);
  });
  void loadConfig();
  void device.init();
  if (!inTauri) return;
  cleanups.push(
    await listen<MenuAction>("menu", ({ payload }) => {
      if (keyedRecently(payload.id)) return;
      switch (payload.id) {
        case "new":
          return files.newFile();
        case "open":
          return files.openFile();
        case "open_recent":
          return payload.path && files.openFile(payload.path);
        case "save":
          return files.saveFile();
        case "save_as":
          return files.saveFileAs();
        case "import_svg":
          return files.importSvgFile();
        case "load_demo":
          return files.loadDemo();
        case "exit":
          return getCurrentWindow().close();
        case "about":
          return showAbout();
        default:
          commands.run(payload.id);
      }
    }),
    await getCurrentWindow().onCloseRequested(async (event) => {
      if (!(await files.confirmDiscard())) event.preventDefault();
    }),
  );
  // Open a project passed on the command line (double-clicked .lcut file).
  const startup = await takeStartupFile();
  if (startup) await files.openFile(startup);
});
onBeforeUnmount(() => {
  for (const cleanup of cleanups) cleanup();
});

async function showAbout() {
  const version = await backendVersion();
  await message(`LatticeCut ${version ?? ""}\n\nLay out SVG pieces on mats and cut them. No accounts, cloud or ads.`, {
    title: "About LatticeCut",
    kind: "info",
  });
}
</script>

<template>
  <div class="flex h-full flex-col">
    <header
      class="flex items-center gap-4 border-b border-zinc-200 bg-zinc-100 px-3 py-1.5 dark:border-zinc-800 dark:bg-zinc-950"
    >
      <span class="flex items-center gap-1.5 font-semibold tracking-tight"
        ><img :src="logo" alt="" class="size-5">LatticeCut<span
          class="text-xs font-normal tracking-normal text-zinc-500"
          >v{{ APP_VERSION }}</span
        ></span
      >
      <nav class="flex gap-1 rounded-lg bg-zinc-200/70 p-0.5 dark:bg-zinc-900" aria-label="Views">
        <button
          type="button"
          v-for="view in views"
          :key="view.id"
          class="tab"
          :class="{ 'tab-active': editor.activeView === view.id }"
          :aria-current="editor.activeView === view.id ? 'page' : undefined"
          @click="editor.activeView = view.id"
        >
          {{ view.label }}
        </button>
      </nav>
      <!-- The desktop app opens these from the menu bar. -->
      <div v-if="!inTauri" class="flex items-center gap-1">
        <button type="button" class="tool text-xs" @click="files.loadDemo()">Demo</button>
        <button type="button" class="tool text-xs" title="File properties (F4)" @click="editor.dialog = 'properties'">
          Properties
        </button>
        <button type="button" class="tool text-xs" title="Preferences (Ctrl+,)" @click="editor.dialog = 'preferences'">
          Preferences
        </button>
        <button type="button" class="tool text-xs" title="Documentation (F1)" @click="editor.dialog = 'docs'">
          Docs
        </button>
      </div>
      <DeviceBar class="ml-auto" />
    </header>

    <main class="min-h-0 flex-1">
      <component :is="views.find((v) => v.id === editor.activeView)!.component" />
    </main>

    <footer class="flex justify-between border-t border-zinc-200 px-3 py-1 text-xs text-zinc-500 dark:border-zinc-800">
      <span class="truncate">{{ doc.path ?? doc.fileName }}<span v-if="doc.dirty"> • unsaved</span></span>
      <span v-if="!inTauri">browser preview (no backend)</span>
    </footer>

    <PreferencesDialog v-if="editor.dialog === 'preferences'" @close="editor.dialog = null" />
    <PropertiesDialog v-if="editor.dialog === 'properties'" @close="editor.dialog = null" />
    <SplashDialog v-if="editor.dialog === 'splash'" @close="editor.dialog = null" />
    <DocsDialog v-if="editor.dialog === 'docs'" @close="editor.dialog = null" />
    <ContextMenu />

    <div class="pointer-events-none fixed right-3 bottom-8 flex w-80 flex-col gap-2" aria-live="polite">
      <div
        v-for="n in notices.items"
        :key="n.id"
        role="status"
        class="pointer-events-auto flex items-start gap-2 rounded-lg border px-3 py-2 text-sm shadow-sm"
        :class="
          n.kind === 'error'
            ? 'border-red-300 bg-red-50 text-red-800 dark:border-red-900 dark:bg-red-950 dark:text-red-200'
            : 'border-zinc-200 bg-white text-zinc-700 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200'
        "
      >
        <span class="flex-1">{{ n.text }}</span>
        <button
          type="button"
          class="text-zinc-400 hover:text-zinc-700"
          aria-label="Dismiss"
          @click="notices.dismiss(n.id)"
        >
          ×
        </button>
      </div>
    </div>
  </div>
</template>
