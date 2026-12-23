<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watchEffect } from "vue";
import { useCommands } from "../app/commands";
import { useFiles } from "../app/files";
import { usePanelWidth } from "../app/panels";
import CanvasStage from "../canvas/CanvasStage.vue";
import { canvasScene } from "../canvas/scene";
import CanvasToolbar from "../components/CanvasToolbar.vue";
import HierarchyTree from "../components/HierarchyTree.vue";
import Inspector from "../components/Inspector.vue";
import Splitter from "../components/Splitter.vue";
import { findNode, subtreeIds } from "../model/tree";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";

const doc = useDocument();
const editor = useEditor();
const files = useFiles();
const commands = useCommands();
const CANVAS_MENU = [
  "copy",
  "paste",
  "duplicate",
  "delete",
  "rename",
  "reveal",
  "-",
  "group",
  "ungroup",
  "attach",
  "-",
  "flip_h",
  "flip_v",
  "rotate_ccw",
  "rotate_cw",
  "-",
  "align_left",
  "align_hcenter",
  "align_right",
  "align_top",
  "align_vcenter",
  "align_bottom",
];
const CANVAS_EMPTY_MENU = [
  "paste",
  "-",
  "select_all",
  "deselect",
  "-",
  "fit",
  "zoom_in",
  "zoom_out",
  "-",
  "toggle_grid",
  "toggle_snap_grid",
  "toggle_snap_objects",
  "toggle_rulers",
  "toggle_wireframe",
  "toggle_fill",
];
const stage = ref<InstanceType<typeof CanvasStage>>();
const rightWidth = usePanelWidth("canvas.right", 288);

// Dropping SVG files on the canvas imports them; pictures become print pieces
// where they land. Internal drags (e.g. in the pieces tree) carry no files and
// are ignored.
const dropActive = ref(false);
const hasFiles = (e: DragEvent) => e.dataTransfer?.types.includes("Files") ?? false;

function onDragOver(e: DragEvent) {
  if (!hasFiles(e)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
  dropActive.value = true;
}

function onDragLeave(e: DragEvent) {
  // Ignore leaving into a child element.
  if (!(e.currentTarget as Element).contains(e.relatedTarget as globalThis.Node | null)) dropActive.value = false;
}

function onDrop(e: DragEvent) {
  if (!hasFiles(e)) return;
  e.preventDefault();
  dropActive.value = false;
  const dropped = [...(e.dataTransfer?.files ?? [])];
  if (stage.value) void files.importDroppedFiles(dropped, stage.value.toWorld(e));
}
const scene = computed(() => canvasScene(doc));

/** Pieces of the node Alt-hovered in the hierarchy; everything else is drawn faded. */
const peekPieces = computed(() => {
  const node = editor.peekId ? findNode(doc.project, editor.peekId) : null;
  return node ? new Set(subtreeIds(node)) : null;
});

watchEffect(() => {
  editor.scene = scene.value;
  const s = stage.value;
  editor.stage = s ? { fit: () => s.fit(), zoomBy: (f: number) => s.zoomBy(f) } : null;
});
// Shortcuts must not act on a view that is no longer shown.
onBeforeUnmount(() => {
  editor.scene = null;
  editor.stage = null;
});
</script>

<template>
  <div class="flex h-full flex-col">
    <CanvasToolbar lock-toggle @fit="stage?.fit()" @zoom="(f) => stage?.zoomBy(f)" />
    <Inspector />
    <div class="flex min-h-0 flex-1">
      <!-- biome-ignore lint/a11y/noStaticElementInteractions: drop zone for drag-and-drop; File > Open covers keyboard users -->
      <div
        class="relative min-w-0 flex-1"
        @dragenter="onDragOver"
        @dragover="onDragOver"
        @dragleave="onDragLeave"
        @drop="onDrop"
      >
        <CanvasStage
          ref="stage"
          :scene="scene"
          :filled="editor.showFill && !editor.wireframe"
          :hide-images="editor.wireframe"
          :rulers="editor.showRulers"
          :focus-items="peekPieces"
          @menu="(e, hit) => editor.openMenu(e, commands.entries(hit ? CANVAS_MENU : CANVAS_EMPTY_MENU))"
        />
        <div
          v-if="dropActive"
          class="pointer-events-none absolute inset-3 grid place-items-center rounded-xl border-2 border-dashed border-accent-500 bg-accent-500/10"
        >
          <span class="rounded-lg bg-zinc-900/90 px-3 py-1.5 text-sm text-zinc-100"
            >Drop SVG files or pictures to import</span
          >
        </div>
      </div>
      <Splitter v-model="rightWidth" side="right" label="Resize pieces panel" />
      <aside class="pane min-h-0 shrink-0" :style="{ width: `${rightWidth}px` }">
        <HierarchyTree />
      </aside>
    </div>
  </div>
</template>
