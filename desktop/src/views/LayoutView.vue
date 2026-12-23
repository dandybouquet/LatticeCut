<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch, watchEffect } from "vue";
import { useActions } from "../app/actions";
import { useCommands } from "../app/commands";
import { confirmDialog } from "../app/dialogs";
import { usePanelWidth } from "../app/panels";
import CanvasStage from "../canvas/CanvasStage.vue";
import { layoutScene } from "../canvas/scene";
import AlignmentMarks from "../components/AlignmentMarks.vue";
import CanvasToolbar from "../components/CanvasToolbar.vue";
import Icon from "../components/Icon.vue";
import LayoutTransformFields from "../components/LayoutTransformFields.vue";
import LevelCutSettings from "../components/LevelCutSettings.vue";
import MatBackdrop from "../components/MatBackdrop.vue";
import MatList from "../components/MatList.vue";
import MatPieces from "../components/MatPieces.vue";
import MatSettings from "../components/MatSettings.vue";
import PackDialog from "../components/PackDialog.vue";
import Splitter from "../components/Splitter.vue";
import type { Layout } from "../generated/Layout";
import type { Project } from "../generated/Project";
import { matAlignment } from "../model/alignment";
import { isAutoPlaceable, type PackSelectionOptions, packSelection } from "../model/autoplace";
import { layoutGeometry, matCutSettings, matSize, outsideMargin, usableArea } from "../model/layout";
import { paletteName } from "../model/palette";
import { newId, newLayout } from "../model/project";
import { findNode, subtreeIds } from "../model/tree";
import { useDocument } from "../stores/document";
import { type MenuEntry, useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";

const doc = useDocument();
const editor = useEditor();
const stage = ref<InstanceType<typeof CanvasStage>>();
const backStage = ref<InstanceType<typeof CanvasStage>>();
const leftWidth = usePanelWidth("layout.left", 272);
const rightWidth = usePanelWidth("layout.right", 272);

const layout = computed(() => doc.activeLayout!);
const mat = computed(() => layout.value.mats.find((m) => m.id === doc.activeMatId) ?? null);
const placed = computed(() => [...layoutGeometry(doc.project, layout.value, editor.appCutSettings).values()]);
const size = computed(() =>
  mat.value ? matSize(doc.project, layout.value, mat.value, editor.appCutSettings.mat_size) : null,
);
const scene = computed(() => (mat.value ? layoutScene(doc, layout.value, mat.value, editor.appCutSettings) : null));
/**
 * Stage items for the row Alt-hovered in the pieces panel; everything else
 * is drawn faded. A placed item brings out itself and its symmetric copies;
 * a piece or folder, every placed copy of the pieces under it.
 */
const peekItems = computed(() => {
  const id = editor.peekId;
  if (!id) return null;
  const node = findNode(doc.project, id);
  const units = node ? new Set(subtreeIds(node)) : null;
  const hit = placed.value.filter((p) => (units ? units.has(p.unit.id) : (p.copyOf?.id ?? p.instance.id) === id));
  return new Set(hit.map((p) => p.instance.id));
});
/** Visual border drawn around the mat, inches. Not related to the placement margin. */
const MAT_BORDER = 0.5;
/** The mat itself; the grid covers exactly this. */
const matArea = computed(() =>
  size.value ? { minX: 0, minY: 0, maxX: size.value.width, maxY: size.value.height } : null,
);
/** The mat plus its border, for fitting the view. */
const frame = computed(() => {
  const a = matArea.value;
  return (
    a && { minX: a.minX - MAT_BORDER, minY: a.minY - MAT_BORDER, maxX: a.maxX + MAT_BORDER, maxY: a.maxY + MAT_BORDER }
  );
});
const cutSettings = computed(() =>
  mat.value ? matCutSettings(doc.project, layout.value, mat.value, editor.appCutSettings) : null,
);
const paper = computed(() => cutSettings.value?.paper_size ?? editor.appCutSettings.paper_size);
const margin = computed(() => cutSettings.value?.margin ?? 0);
const usable = computed(() => (cutSettings.value ? usableArea(cutSettings.value) : null));
/** Scan alignment marks printed in the paper's corners, if on (front only). */
const marks = computed(() => (cutSettings.value ? matAlignment(cutSettings.value) : null));
/** Items reaching outside the margin, which the cut leaves out. */
const overflow = computed(() =>
  mat.value ? outsideMargin(doc.project, layout.value, mat.value, editor.appCutSettings) : [],
);

const commands = useCommands();
const actions = useActions();
/** "Move to Mat" with the layout's other mats, for the selected placements. */
function moveToMatEntry(): MenuEntry {
  const others = layout.value.mats.filter((m) => m.id !== doc.activeMatId);
  return {
    label: "Move to Mat",
    disabled: !others.length,
    run: () => {},
    submenu: others.map((m) => {
      const color = paletteName(doc.project.nodes, m.color);
      return { label: color ? `${m.name} (${color})` : m.name, run: () => actions.mats.moveSelectionTo(m.id) };
    }),
  };
}

const notices = useNotices();
/** Selected placements on the current mat that Pack can move. */
const packable = computed(() =>
  placed.value.filter(
    (p) =>
      p.instance.mat_id === doc.activeMatId && doc.layoutSelection.includes(p.instance.id) && isAutoPlaceable(p.unit),
  ),
);
/** Instances the open Pack dialog acts on, fixed when it opened. */
const packIds = ref<string[] | null>(null);

function openPack() {
  if (packable.value.length) packIds.value = packable.value.map((p) => p.instance.id);
}

function runPack(options: PackSelectionOptions) {
  const ids = packIds.value;
  const matId = doc.activeMatId;
  packIds.value = null;
  if (!ids || !matId) return;
  editor.pack = options;
  const layoutId = layout.value.id;
  let result = { packed: 0, unfit: 0 };
  doc.mutate(
    "Pack",
    (d) => void (result = packSelection(d as Project, layoutId, matId, ids, editor.appCutSettings, options)),
  );
  const unfit = result.unfit ? ` ${result.unfit} didn't fit on this mat and stayed where they were.` : "";
  notices.info(`Packed ${result.packed} item(s).${unfit}`);
}

function onStageMenu(e: MouseEvent, hit: boolean) {
  const entries = commands.entries(
    hit
      ? [
          "cut",
          "copy",
          "paste",
          "duplicate",
          "delete",
          "-",
          "reveal",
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
          "-",
          "distribute_x",
          "distribute_y",
        ]
      : [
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
          "toggle_back",
        ],
  );
  const pack: MenuEntry = { label: "Pack…", run: openPack, disabled: !packable.value.length };
  const extras = actions.mats.extraCopies().length;
  const dedupe: MenuEntry = {
    label: extras ? `Delete Extra Copies (${extras})` : "Delete Extra Copies",
    run: () => actions.mats.deleteExtraCopies(),
    disabled: !extras,
  };
  editor.openMenu(e, hit ? [moveToMatEntry(), pack, dedupe, null, ...entries] : entries);
}

// Selecting pieces (or clicking the mat, below) takes edits back from the mat list.
watch(
  () => doc.layoutSelection.length,
  (n) => {
    if (n) editor.matFocus = false;
  },
);
onBeforeUnmount(() => {
  editor.matFocus = false;
});

/** Settings below the mat list: the selected mat's, or the whole layout's. */
const SETTINGS_TABS = [
  { id: "mat", label: "Mat" },
  { id: "layout", label: "Layout" },
] as const;
const settingsTab = ref<"mat" | "layout">("mat");

function fitAll() {
  stage.value?.fit();
  backStage.value?.fit();
}

watchEffect(() => {
  editor.scene = scene.value;
  const s = stage.value;
  const b = backStage.value;
  editor.stage = s
    ? {
        fit: fitAll,
        zoomBy: (f: number) => {
          s.zoomBy(f);
          b?.zoomBy(f);
        },
      }
    : null;
});
// Shortcuts must not act on a view that is no longer shown.
onBeforeUnmount(() => {
  editor.scene = null;
  editor.stage = null;
});

// Show the whole mat when switching mats or layouts.
watch(
  () => [doc.activeMatId, doc.activeLayoutId, editor.showBack],
  // Two frames: the panes resize (ResizeObserver) after the first.
  () => requestAnimationFrame(() => requestAnimationFrame(fitAll)),
);

function addLayout() {
  const l = newLayout(`Layout ${doc.project.layouts.length + 1}`);
  doc.mutate("Add layout", (d) => void d.layouts.push(l));
  doc.setActiveLayout(l.id);
}

/** Copies the current layout with fresh ids. */
function duplicateLayout() {
  const src = layout.value;
  const matIds = new Map(src.mats.map((m) => [m.id, newId()]));
  const copy: Layout = {
    ...structuredClone(src),
    id: newId(),
    name: `${src.name} copy`,
    mats: src.mats.map((m) => ({ ...structuredClone(m), id: matIds.get(m.id)!, completed: false })),
    instances: src.instances.map((i) => ({ ...i, id: newId(), mat_id: matIds.get(i.mat_id)! })),
  };
  doc.mutate("Duplicate layout", (d) => void d.layouts.push(copy));
  doc.setActiveLayout(copy.id);
}

async function deleteLayout() {
  if (doc.project.layouts.length < 2) return;
  if (!(await confirmDialog(`Delete layout "${layout.value.name}"?`, "Delete"))) return;
  const id = layout.value.id;
  doc.mutate("Delete layout", (d) => void (d.layouts = d.layouts.filter((l) => l.id !== id)));
}

function renameLayout(e: Event) {
  const name = (e.target as HTMLInputElement).value.trim();
  const id = layout.value.id;
  if (name) doc.mutate("Rename layout", (d) => void (d.layouts.find((l) => l.id === id)!.name = name));
}
</script>

<template>
  <div class="flex h-full flex-col">
    <CanvasToolbar @fit="editor.stage?.fit()" @zoom="(f) => editor.stage?.zoomBy(f)">
      <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
      <button
        type="button"
        class="tool text-xs"
        :class="{ 'tool-on': editor.showBack }"
        title="Show the back of the paper next to the front (B)"
        :aria-pressed="editor.showBack"
        @click="editor.showBack = !editor.showBack"
      >
        Show back
      </button>
      <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
      <LayoutTransformFields :placed="placed" />
    </CanvasToolbar>

    <div class="flex min-h-0 flex-1">
      <aside class="pane min-h-0 shrink-0" :style="{ width: `${leftWidth}px` }">
        <div class="space-y-1.5 border-b border-zinc-200 p-2 text-sm dark:border-zinc-800">
          <div class="flex items-center gap-1">
            <Icon name="layers" class="shrink-0 text-zinc-400" />
            <select
              class="min-w-0 flex-1 rounded border border-zinc-300 bg-transparent px-1 py-0.5 text-sm dark:border-zinc-700"
              aria-label="Layout"
              :value="layout.id"
              @change="doc.setActiveLayout(($event.target as HTMLSelectElement).value)"
            >
              <option v-for="l in doc.project.layouts" :key="l.id" :value="l.id">{{ l.name }}</option>
            </select>
            <button type="button" class="tool" title="New empty layout" aria-label="New layout" @click="addLayout">
              <Icon name="plus" :size="14" />
            </button>
            <button
              type="button"
              class="tool"
              title="Duplicate this layout"
              aria-label="Duplicate layout"
              @click="duplicateLayout"
            >
              <Icon name="copy" :size="14" />
            </button>
            <button
              type="button"
              class="tool text-red-700 dark:text-red-400"
              :disabled="doc.project.layouts.length < 2"
              title="Delete this layout"
              aria-label="Delete layout"
              @click="deleteLayout"
            >
              <Icon name="trash" :size="14" />
            </button>
          </div>
          <input
            :key="layout.id"
            class="field w-full py-0.5"
            aria-label="Layout name"
            :value="layout.name"
            @change="renameLayout"
          >
        </div>
        <!-- The mat list keeps its own share of the panel; the settings scroll below it. -->
        <div class="flex min-h-40 basis-2/5 flex-col">
          <MatList :placed="placed" />
        </div>
        <div class="flex min-h-0 flex-1 flex-col border-t border-zinc-200 dark:border-zinc-800">
          <nav
            class="flex gap-1 border-b border-zinc-200 px-2 dark:border-zinc-800"
            role="tablist"
            aria-label="Settings"
          >
            <button
              type="button"
              v-for="t in SETTINGS_TABS"
              :key="t.id"
              role="tab"
              class="-mb-px border-b-2 px-2 py-1.5 text-xs font-medium"
              :class="
                settingsTab === t.id
                  ? 'border-accent-500 text-zinc-900 dark:text-zinc-100'
                  : 'border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200'
              "
              :aria-selected="settingsTab === t.id"
              @click="settingsTab = t.id"
            >
              {{ t.label }}
            </button>
          </nav>
          <div class="min-h-0 flex-1 overflow-y-auto">
            <template v-if="settingsTab === 'mat'">
              <MatSettings v-if="mat" :mat="mat" embedded />
              <p v-else class="px-3 py-4 text-xs text-zinc-400">Select a mat.</p>
            </template>
            <LevelCutSettings v-else level="layout" embedded />
          </div>
        </div>
      </aside>

      <Splitter v-model="leftWidth" side="left" label="Resize mats panel" />
      <div v-if="scene && size && mat && frame" class="flex min-w-0 flex-1">
        <div class="relative min-w-0 flex-1" @pointerdown.capture="editor.matFocus = false">
          <span
            v-if="editor.showBack"
            class="pointer-events-none absolute top-2 left-2 z-10 rounded bg-zinc-900/70 px-1.5 py-0.5 text-[11px] text-zinc-200"
            >Front</span
          >
          <p
            v-if="overflow.length"
            role="status"
            class="absolute top-2 left-1/2 z-10 flex max-w-[90%] -translate-x-1/2 items-center gap-1.5 rounded-md border border-amber-700 bg-amber-950/90 px-2 py-1 text-xs text-amber-200"
          >
            <Icon name="warning" :size="14" class="shrink-0" />
            {{ overflow.length }} item(s) reach outside the margin. The parts outside won't be cut.
          </p>
          <CanvasStage
            ref="stage"
            :scene="scene"
            :frame="frame"
            :grid-area="matArea"
            :clamp="usable"
            side="front"
            :paper-width="paper.width"
            :filled="editor.showFill && !editor.wireframe"
            :hide-images="editor.wireframe"
            :fill-opacity="0.5"
            :focus-items="peekItems"
            @menu="onStageMenu"
          >
            <template #under>
              <MatBackdrop
                :frame="frame"
                :size="size"
                :paper="paper"
                :mat="mat"
                :usable="usable"
                :margin="margin"
                :rulers="editor.showRulers"
              />
            </template>
            <template #over>
              <AlignmentMarks v-if="marks" :marks="marks" />
            </template>
          </CanvasStage>
        </div>
        <div
          v-if="editor.showBack"
          class="relative min-w-0 flex-1 border-l border-zinc-700"
          @pointerdown.capture="editor.matFocus = false"
        >
          <span
            class="pointer-events-none absolute top-2 left-2 z-10 rounded bg-zinc-900/70 px-1.5 py-0.5 text-[11px] text-zinc-200"
            >Back (flipped left to right)</span
          >
          <!-- The same mat seen from behind: everything mirrored about the paper's center line. -->
          <CanvasStage
            ref="backStage"
            :scene="scene"
            :frame="frame"
            :grid-area="matArea"
            :clamp="usable"
            side="back"
            :paper-width="paper.width"
            :filled="editor.showFill && !editor.wireframe"
            :hide-images="editor.wireframe"
            :fill-opacity="0.5"
            :focus-items="peekItems"
            @menu="onStageMenu"
          >
            <template #under>
              <MatBackdrop
                :frame="frame"
                :size="size"
                :paper="paper"
                :mat="mat"
                :usable="usable"
                :margin="margin"
                :rulers="editor.showRulers"
                mirrored
              />
            </template>
          </CanvasStage>
        </div>
      </div>
      <div v-else class="relative min-w-0 flex-1">
        <div class="grid h-full place-items-center text-sm text-zinc-400">
          <div class="text-center">
            <p>This layout has no mats.</p>
            <p class="mt-1 text-xs">Add one from the Mats list, or import an SVG.</p>
          </div>
        </div>
      </div>

      <Splitter v-model="rightWidth" side="right" label="Resize placement panel" />
      <aside class="pane min-h-0 shrink-0" :style="{ width: `${rightWidth}px` }">
        <MatPieces :mat="mat" :placed="placed" />
      </aside>
    </div>

    <PackDialog v-if="packIds" :initial="editor.pack" :count="packIds.length" @run="runPack" @close="packIds = null" />
  </div>
</template>
