<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useActions } from "../app/actions";
import { useCommands } from "../app/commands";
import type { Mat } from "../generated/Mat";
import type { Project } from "../generated/Project";
import { type AutoPlaceOptions, isAutoPlaceable } from "../model/autoplace";
import { matCutSettings, matSize, type PlacedInstance, unplacedUnits, visibleUnits } from "../model/layout";
import { paletteName } from "../model/palette";
import { newMat } from "../model/project";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";
import AutoPlaceDialog from "./AutoPlaceDialog.vue";
import ColorDialog from "./ColorDialog.vue";
import Icon from "./Icon.vue";
import MatThumb from "./MatThumb.vue";

const props = defineProps<{ placed: PlacedInstance[] }>();

const doc = useDocument();
const editor = useEditor();
const layout = computed(() => doc.activeLayout!);
const dragging = ref<string | null>(null);
const dropIndex = ref<number | null>(null);

const unplacedCount = computed(() => unplacedUnits(doc.project, layout.value).filter(isAutoPlaceable).length);
/** Whether anything can be auto placed (unplaced, or placed again from scratch). */
const placeable = computed(() => visibleUnits(doc.project.nodes).some(isAutoPlaceable));
const autoPlaceOpen = ref(false);

const byMat = computed(() => {
  const out = new Map<string, PlacedInstance[]>();
  for (const p of props.placed) out.set(p.instance.mat_id, [...(out.get(p.instance.mat_id) ?? []), p]);
  return out;
});

const activeMat = computed(() => layout.value.mats.find((m) => m.id === doc.activeMatId) ?? null);
const activeIndex = computed(() => layout.value.mats.findIndex((m) => m.id === doc.activeMatId));
const actions = useActions();
const commands = useCommands();

/** Makes a mat current and gives the list the focus: edits now act on the mat, not pieces. */
function selectMat(mat: Mat) {
  doc.setActiveMat(mat.id);
  doc.selectInstances([]);
  editor.matFocus = true;
}

/** The mat being renamed in place, if any. */
const renamingId = ref<string | null>(null);
const listEl = ref<HTMLElement>();
const renameInput = ref<HTMLInputElement[]>([]);

// F2 (or Edit > Rename) asks for the current mat to be renamed.
watch(
  () => editor.renaming,
  (id) => {
    if (!id || !layout.value.mats.some((m) => m.id === id)) return;
    editor.renaming = null;
    void startRename(id);
  },
  { immediate: true },
);

async function startRename(id: string) {
  renamingId.value = id;
  await nextTick();
  renameInput.value[0]?.select();
}

function finishRename(save: boolean) {
  const id = renamingId.value;
  if (!id) return;
  const name = renameInput.value[0]?.value ?? "";
  renamingId.value = null;
  if (save) actions.mats.rename(id, name);
  // Back to the mat, so F2 and the edit keys keep working.
  void nextTick().then(() => listEl.value?.querySelector<HTMLElement>(`[data-mat-id="${id}"]`)?.focus());
}

/** The mat whose color is being picked, if any. */
const coloring = ref<Mat | null>(null);
const colorName = (mat: Mat) => paletteName(doc.project.nodes, mat.color);

function sizeOf(mat: Mat) {
  return matSize(doc.project, layout.value, mat, editor.appCutSettings.mat_size);
}

function editLayout(label: string, fn: (l: Project["layouts"][number]) => void) {
  const id = layout.value.id;
  doc.mutate(label, (d) => {
    const l = d.layouts.find((x) => x.id === id);
    if (l) fn(l);
  });
}

function addMat() {
  const mat = newMat(`Mat ${layout.value.mats.length + 1}`, null);
  editLayout("Add mat", (l) => void l.mats.push(mat));
  doc.setActiveMat(mat.id);
  editor.matFocus = true;
}

const notices = useNotices();

function openAutoPlace() {
  if (!placeable.value) {
    notices.info("There is nothing to place.");
    return;
  }
  autoPlaceOpen.value = true;
}

function runAutoPlace(options: AutoPlaceOptions) {
  autoPlaceOpen.value = false;
  actions.mats.autoPlace(options);
}

/** Right-click on a mat: make it current, then offer what can be done with it. */
function onMatMenu(mat: Mat, e: MouseEvent) {
  selectMat(mat);
  const index = layout.value.mats.findIndex((m) => m.id === mat.id);
  editor.openMenu(e, [
    ...commands.entries(["cut", "copy", "paste", "duplicate", "rename"]),
    null,
    { label: "Move up", run: () => actions.mats.move(-1), disabled: index === 0 },
    { label: "Move down", run: () => actions.mats.move(1), disabled: index === layout.value.mats.length - 1 },
    null,
    { label: `Delete ${mat.name}`, run: () => void actions.mats.remove() },
    null,
    { label: "Add mat", run: addMat },
    { label: "Auto Place…", run: openAutoPlace, disabled: !placeable.value },
  ]);
}

/** Right-click on the list around the mats. */
function onListMenu(e: MouseEvent) {
  editor.matFocus = true;
  editor.openMenu(e, [
    { label: "Add mat", run: addMat },
    ...commands.entries(["paste"]),
    { label: "Auto Place…", run: openAutoPlace, disabled: !placeable.value },
  ]);
}

function onDrop(index: number) {
  const id = dragging.value;
  dragging.value = null;
  dropIndex.value = null;
  if (!id) return;
  editLayout("Reorder mats", (l) => {
    const from = l.mats.findIndex((m) => m.id === id);
    if (from < 0) return;
    const [mat] = l.mats.splice(from, 1);
    l.mats.splice(from < index ? index - 1 : index, 0, mat);
  });
}

function onDragOver(index: number, e: DragEvent) {
  if (!dragging.value) return;
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  dropIndex.value = e.clientY - r.top < r.height / 2 ? index : index + 1;
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col">
    <div class="pane-title flex items-center gap-0.5">
      <span class="flex-1">Mats</span>
      <button
        type="button"
        class="tool -my-1 px-1.5 text-xs font-medium normal-case"
        title="Place pieces on mats automatically"
        @click="openAutoPlace"
      >
        <Icon name="wand" :size="14" />Auto Place
      </button>
      <button
        type="button"
        class="tool -my-1"
        :disabled="activeIndex <= 0"
        title="Move mat up"
        aria-label="Move mat up"
        @click="actions.mats.move(-1)"
      >
        <Icon name="chevron" :size="14" class="-rotate-90" />
      </button>
      <button
        type="button"
        class="tool -my-1"
        :disabled="activeIndex < 0 || activeIndex >= layout.mats.length - 1"
        title="Move mat down"
        aria-label="Move mat down"
        @click="actions.mats.move(1)"
      >
        <Icon name="chevron" :size="14" class="rotate-90" />
      </button>
      <button type="button" class="tool -my-1" title="Add mat" aria-label="Add mat" @click="addMat">
        <Icon name="plus" :size="14" />
      </button>
      <button
        type="button"
        class="tool -my-1 text-red-700 dark:text-red-400"
        :disabled="!activeMat"
        :title="activeMat ? `Delete ${activeMat.name}` : 'Delete mat'"
        aria-label="Delete mat"
        @click="actions.mats.remove()"
      >
        <Icon name="trash" :size="14" />
      </button>
    </div>
    <ol
      ref="listEl"
      data-mat-list
      class="min-h-0 flex-1 space-y-1 overflow-auto p-2"
      aria-label="Mats"
      @contextmenu.self.prevent="onListMenu"
      @dragover.prevent
      @dragleave.self="dropIndex = null"
    >
      <li
        v-for="(mat, i) in layout.mats"
        :key="mat.id"
        class="relative"
        :draggable="renamingId !== mat.id"
        @dragstart="dragging = mat.id"
        @dragend="
          dragging = null;
          dropIndex = null;
        "
        @dragover.prevent="onDragOver(i, $event)"
        @drop.prevent="onDrop(dropIndex ?? i)"
      >
        <div v-if="dropIndex === i" class="absolute inset-x-0 -top-0.5 h-0.5 rounded bg-accent-500" />
        <div
          v-if="dropIndex === i + 1 && i === layout.mats.length - 1"
          class="absolute inset-x-0 -bottom-0.5 h-0.5 rounded bg-accent-500"
        />
        <!-- biome-ignore lint/a11y/noStaticElementInteractions: right-click menu; its actions also have keys and toolbar buttons -->
        <div
          class="flex items-center gap-1 rounded-lg border pr-1.5 transition"
          :class="
            mat.id === doc.activeMatId
              ? editor.matFocus
                ? 'border-accent-500 bg-accent-500/15'
                : 'border-accent-500/60 bg-accent-500/5'
              : 'border-transparent hover:border-zinc-300 hover:bg-zinc-50 dark:hover:border-zinc-700 dark:hover:bg-zinc-800/50'
          "
          @contextmenu.prevent.stop="onMatMenu(mat, $event)"
        >
          <component
            :is="renamingId === mat.id ? 'div' : 'button'"
            :type="renamingId === mat.id ? undefined : 'button'"
            :data-mat-id="mat.id"
            class="flex min-w-0 flex-1 items-center gap-2 p-1.5 text-left outline-none"
            :aria-current="mat.id === doc.activeMatId ? 'true' : undefined"
            :title="renamingId === mat.id ? undefined : 'Double-click or F2 to rename'"
            @click="selectMat(mat)"
            @dblclick="startRename(mat.id)"
          >
            <span class="text-zinc-500">{{ i + 1 }}.</span>
            <div class="size-14 shrink-0">
              <MatThumb
                :mat="mat"
                :settings="matCutSettings(doc.project, layout, mat, editor.appCutSettings)"
                :shapes="(byMat.get(mat.id) ?? []).flatMap((p) => p.shapes)"
              />
            </div>
            <div class="min-w-0 flex-1">
              <input
                v-if="renamingId === mat.id"
                ref="renameInput"
                class="w-full min-w-0 rounded border border-accent-500 bg-white px-1 text-sm font-medium outline-none dark:bg-zinc-950"
                aria-label="Mat name"
                :value="mat.name"
                @click.stop
                @dblclick.stop
                @keydown.enter="finishRename(true)"
                @keydown.escape.stop="finishRename(false)"
                @blur="finishRename(true)"
              >
              <div v-else class="truncate text-sm font-medium">{{ mat.name }}</div>
              <div class="mt-0.5 truncate text-[11px] text-zinc-500">
                {{ sizeOf(mat).width }}×{{ sizeOf(mat).height }}"<template v-if="colorName(mat)">
                  · <span class="text-zinc-700 dark:text-zinc-300">{{ colorName(mat) }}</span></template
                >
              </div>
            </div>
          </component>
          <button
            type="button"
            class="size-6 shrink-0 cursor-pointer rounded-md border border-black/20 shadow-inner outline-none focus-visible:ring-2 focus-visible:ring-accent-500 dark:border-white/20"
            :style="{ background: mat.color ?? 'transparent' }"
            :title="`Color of ${mat.name}: ${colorName(mat) ?? mat.color ?? 'none'}`"
            :aria-label="`Color of ${mat.name}`"
            aria-haspopup="dialog"
            @click="coloring = mat"
          />
        </div>
      </li>
      <li v-if="!layout.mats.length" class="px-2 py-6 text-center text-xs text-zinc-400">No mats yet.</li>
    </ol>
    <ColorDialog
      v-if="coloring"
      :title="`Color of ${coloring.name}`"
      :current="coloring.color"
      @pick="(c) => coloring && actions.mats.setColor(coloring.id, c)"
      @close="coloring = null"
    />
    <AutoPlaceDialog
      v-if="autoPlaceOpen"
      :initial="editor.autoPlace"
      :unplaced="unplacedCount"
      @run="runAutoPlace"
      @close="autoPlaceOpen = false"
    />
  </div>
</template>
