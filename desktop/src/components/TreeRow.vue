<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import type { Action } from "../generated/Action";
import type { Node } from "../generated/Node";
import { pieces } from "../model/tree";
import { useEditor } from "../stores/editor";
import Icon from "./Icon.vue";

export type DropPosition = "before" | "after" | "inside";

const props = defineProps<{
  node: Node;
  depth: number;
  selected: Set<string>;
  expanded: Set<string>;
  dropHint: { id: string; position: DropPosition } | null;
  /** The treeitem in the tab order (roving focus). */
  focusId: string | null;
}>();

const emit = defineEmits<{
  toggle: [id: string];
  rename: [id: string, name: string];
  menu: [id: string, e: MouseEvent];
  dragstart: [id: string, e: DragEvent];
  dragover: [id: string, position: DropPosition, e: DragEvent];
  drop: [id: string, position: DropPosition, e: DragEvent];
}>();

const isGroup = computed(() => props.node.kind === "group");
const children = computed(() => (props.node.kind === "group" ? props.node.children : []));
const editing = ref(false);
const rowEl = ref<HTMLElement>();
const input = ref<HTMLInputElement>();
const editor = useEditor();
/** A piece Alt-hovered on the canvas shows as hovered here (stage items are pieces, never groups). */
const stageHovered = computed(() => props.node.kind === "piece" && editor.stageHoverId === props.node.id);

/** A piece's action, a group's when every piece in it shares one, or "mixed". */
const action = computed<Action | "mixed" | null>(() => {
  const list = pieces([props.node]);
  if (!list.length) return null;
  return list.every((p) => p.action === list[0].action) ? list[0].action : "mixed";
});

// F2 (or Edit > Rename) asks for this row to be renamed.
watch(
  () => editor.renaming,
  (id) => {
    if (id !== props.node.id) return;
    editor.renaming = null;
    void startRename();
  },
  { immediate: true },
);

function position(e: DragEvent): DropPosition {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const f = (e.clientY - r.top) / r.height;
  if (isGroup.value) return f < 0.25 ? "before" : f > 0.75 ? "after" : "inside";
  return f < 0.5 ? "before" : "after";
}

async function startRename() {
  editing.value = true;
  await nextTick();
  input.value?.select();
}

function finishRename(save: boolean) {
  if (!editing.value) return;
  editing.value = false;
  if (save && input.value) emit("rename", props.node.id, input.value.value);
  // Back to the row, so F2 and arrow keys keep working.
  rowEl.value?.closest<HTMLElement>("[role=treeitem]")?.focus();
}

const ACTION_LABEL = {
  mixed: "Mixed",
  cut: "Cut",
  score: "Score",
  draw: "Draw",
  guide: "Guide",
  print: "Print",
  print_front: "Print front",
  print_back: "Print back",
  none: "None",
  palette: "Palette",
} as const;
</script>

<template>
  <li
    role="treeitem"
    :data-tree-id="node.id"
    :aria-expanded="isGroup ? expanded.has(node.id) : undefined"
    :aria-selected="selected.has(node.id)"
    :tabindex="node.id === focusId ? 0 : -1"
    class="outline-none [&:focus-visible>div]:ring-2 [&:focus-visible>div]:ring-accent-500/40 [&:focus-visible>div]:ring-inset"
    @contextmenu.prevent.stop="emit('menu', node.id, $event)"
  >
    <!-- biome-ignore lint/a11y/noStaticElementInteractions: drag-and-drop reordering is pointer-only -->
    <div
      ref="rowEl"
      :data-id="node.id"
      class="group relative flex h-7 cursor-default items-center gap-1 pr-2 text-sm"
      :class="
        selected.has(node.id)
          ? 'bg-accent-500/15 text-zinc-900 dark:text-white'
          : stageHovered
            ? 'bg-zinc-100 dark:bg-zinc-800/60'
            : 'hover:bg-zinc-100 dark:hover:bg-zinc-800/60'
      "
      :style="{ paddingLeft: `${depth * 14 + 4}px` }"
      draggable="true"
      @dragstart="emit('dragstart', node.id, $event)"
      @dragover.prevent="emit('dragover', node.id, position($event), $event)"
      @drop.prevent="emit('drop', node.id, position($event), $event)"
    >
      <div
        v-if="dropHint?.id === node.id"
        class="pointer-events-none absolute inset-x-1 border-accent-500"
        :class="{
          'top-0 border-t-2': dropHint.position === 'before',
          'bottom-0 border-b-2': dropHint.position === 'after',
          'inset-y-0 rounded border-2': dropHint.position === 'inside',
        }"
      />
      <button
        type="button"
        v-if="isGroup"
        class="grid size-4 place-items-center text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"
        :aria-label="expanded.has(node.id) ? 'Collapse' : 'Expand'"
        @click.stop="emit('toggle', node.id)"
      >
        <Icon name="chevron" :size="12" class="transition-transform" :class="{ 'rotate-90': expanded.has(node.id) }" />
      </button>
      <span v-else class="size-4" />

      <Icon
        v-if="node.kind === 'group'"
        :name="node.attached ? 'paperclip' : 'folder'"
        :size="14"
        class="shrink-0"
        :class="node.attached ? 'text-accent-600 dark:text-accent-500' : 'text-zinc-400'"
        :title="node.attached ? 'Attached: placed on mats as one piece' : undefined"
      />
      <span
        v-else-if="node.kind === 'piece'"
        class="size-3 shrink-0 rounded-sm border border-black/10"
        :style="{ background: node.color }"
        :title="node.color"
      />

      <input
        v-if="editing"
        ref="input"
        class="min-w-0 flex-1 rounded border border-accent-500 bg-white px-1 text-sm outline-none dark:bg-zinc-950"
        :value="node.name"
        @click.stop
        @keydown.enter="finishRename(true)"
        @keydown.escape.stop="finishRename(false)"
        @blur="finishRename(true)"
      >
      <span v-else class="min-w-0 flex-1 truncate">{{ node.name }}</span>

      <span
        v-if="action"
        class="shrink-0 rounded px-1 text-[10px] uppercase"
        :class="
          action === 'cut'
            ? 'bg-accent-500/15 text-accent-700 dark:text-accent-400'
            : action === 'mixed'
              ? 'border border-dashed border-zinc-400 text-zinc-500 dark:border-zinc-600 dark:text-zinc-400'
              : action === 'score'
                ? 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300'
                : action === 'draw'
                  ? 'bg-violet-100 text-violet-800 dark:bg-violet-950 dark:text-violet-300'
                  : action.startsWith('print')
                    ? 'bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300'
                    : action === 'palette'
                      ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                      : 'bg-zinc-200 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400'
        "
        :title="
          !isGroup
            ? undefined
            : action === 'mixed'
              ? 'Pieces in this group have different actions'
              : `Every piece in this group: ${ACTION_LABEL[action]}`
        "
      >
        {{ ACTION_LABEL[action] }}
      </span>
    </div>

    <!-- biome-ignore lint/a11y/useSemanticElements: WAI-ARIA tree group; no HTML equivalent -->
    <ul v-if="isGroup && expanded.has(node.id)" role="group">
      <TreeRow
        v-for="child in children"
        :key="child.id"
        :node="child"
        :depth="depth + 1"
        :selected="selected"
        :expanded="expanded"
        :drop-hint="dropHint"
        :focus-id="focusId"
        @toggle="(id) => emit('toggle', id)"
        @rename="(id, name) => emit('rename', id, name)"
        @menu="(id, e) => emit('menu', id, e)"
        @dragstart="(id, e) => emit('dragstart', id, e)"
        @dragover="(id, p, e) => emit('dragover', id, p, e)"
        @drop="(id, p, e) => emit('drop', id, p, e)"
      />
    </ul>
  </li>
</template>
