<script setup lang="ts">
import { storeToRefs } from "pinia";
import { computed, nextTick, ref, watch } from "vue";
import { useActions } from "../app/actions";
import { useCommands } from "../app/commands";
import { usePeek } from "../app/peek";
import type { Node } from "../generated/Node";
import { isAncestorOrSelf, locate, moveNodes, parentMap, walk } from "../model/tree";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import TreeRow, { type DropPosition } from "./TreeRow.vue";

const doc = useDocument();
const actions = useActions();
const commands = useCommands();
const editor = useEditor();

/** Right-click on a row: select it (unless already selected) and show what can be done. */
function onMenu(id: string, e: MouseEvent) {
  if (!doc.selection.includes(id)) doc.select([id]);
  anchor = id;
  editor.openMenu(
    e,
    commands.entries([
      "rename",
      "copy",
      "paste",
      "duplicate",
      "delete",
      "-",
      "group",
      "ungroup",
      "attach",
      "-",
      "select_all",
      "deselect",
    ]),
  );
}

const { canvasExpanded: expanded } = storeToRefs(editor);
const selected = computed(() => new Set(doc.selection));
const dropHint = ref<{ id: string; position: DropPosition } | null>(null);
let dragging: string[] = [];
/** Anchor for shift-click range selection. */
let anchor: string | null = null;

// Expand the first two levels of newly seen groups.
const seen = editor.canvasSeen;
watch(
  () => doc.project.nodes,
  (nodes) => {
    const next = new Set(expanded.value);
    const visit = (list: Node[], depth: number) => {
      for (const n of list) {
        if (n.kind !== "group") continue;
        if (!seen.has(n.id)) {
          seen.add(n.id);
          if (depth < 2) next.add(n.id);
        }
        visit(n.children, depth + 1);
      }
    };
    visit(nodes, 0);
    expanded.value = next;
  },
  { immediate: true },
);

// Reveal selected nodes by expanding their ancestors.
watch(
  () => doc.selection,
  (sel) => {
    const parents = parentMap(doc.project);
    const next = new Set(expanded.value);
    for (const id of sel) for (let p = parents.get(id); p; p = parents.get(p)) next.add(p);
    if (next.size !== expanded.value.size) expanded.value = next;
  },
);

// Reveal in Hierarchy (and rename from the canvas): open the groups around the nodes, then scroll to them.
watch(
  () => editor.revealRequest,
  async (req) => {
    if (!req) return;
    const parents = parentMap(doc.project);
    const next = new Set(expanded.value);
    for (const id of req.ids) for (let p = parents.get(id); p; p = parents.get(p)) next.add(p);
    if (next.size !== expanded.value.size) expanded.value = next;
    await nextTick();
    const first = visibleOrder().find((id) => req.ids.includes(id));
    if (first) tree.value?.querySelector(`[data-id="${CSS.escape(first)}"]`)?.scrollIntoView({ block: "nearest" });
  },
);

function visibleOrder(): string[] {
  const out: string[] = [];
  const visit = (list: Node[]) => {
    for (const n of list) {
      out.push(n.id);
      if (n.kind === "group" && expanded.value.has(n.id)) visit(n.children);
    }
  };
  visit(doc.project.nodes);
  return out;
}

type Modifiers = Pick<MouseEvent, "shiftKey" | "ctrlKey" | "metaKey">;

function onSelect(id: string, e: Modifiers) {
  if (e.shiftKey && anchor) {
    const order = visibleOrder();
    const [a, b] = [order.indexOf(anchor), order.indexOf(id)].sort((x, y) => x - y);
    if (a >= 0) {
      doc.select(order.slice(a, b + 1));
      return;
    }
  }
  if (e.ctrlKey || e.metaKey) {
    doc.select(doc.selection.includes(id) ? doc.selection.filter((s) => s !== id) : [...doc.selection, id]);
  } else {
    doc.select([id]);
  }
  anchor = id;
}

// Roving focus: one treeitem is in the tab order; the keyboard moves it.
const tree = ref<HTMLElement>();
const active = ref<string | null>(null);
/** The treeitem that takes Tab focus: the last one used, else the first selected, else the first. */
const focusId = computed(() => {
  const order = visibleOrder();
  if (active.value && order.includes(active.value)) return active.value;
  return order.find((id) => selected.value.has(id)) ?? order[0] ?? null;
});

function rowId(e: Event) {
  return (e.target as Element).closest<HTMLElement>("[data-id]")?.dataset.id;
}

/** Clicks on rows select (Ctrl toggles, Shift selects a range); a click on empty space deselects. */
function onClick(e: MouseEvent) {
  const id = rowId(e);
  if (!id) {
    if (e.target === e.currentTarget) doc.select([]);
    return;
  }
  active.value = id;
  onSelect(id, e);
}

function onDblClick(e: MouseEvent) {
  const id = rowId(e);
  if (id) editor.renaming = id;
}

async function focusRow(id: string) {
  active.value = id;
  await nextTick();
  tree.value?.querySelector<HTMLElement>(`[role=treeitem][data-tree-id="${CSS.escape(id)}"]`)?.focus();
}

/** Moves focus, selecting as a click would: Shift extends the range, Ctrl moves only. */
function moveTo(id: string, e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey)) onSelect(id, { shiftKey: e.shiftKey, ctrlKey: false, metaKey: false });
  void focusRow(id);
}

/** WAI-ARIA tree keys: Up/Down/Home/End move, Right expands or enters, Left collapses or leaves, Space selects. */
function onKeydown(e: KeyboardEvent) {
  const cur = focusId.value;
  if (!cur || (e.target as Element).closest("input")) return;
  const order = visibleOrder();
  const i = order.indexOf(cur);
  const node = locate(doc.project.nodes, cur)?.node;
  const isOpenGroup = node?.kind === "group" && expanded.value.has(cur);
  switch (e.key) {
    case "ArrowDown":
      if (i < order.length - 1) moveTo(order[i + 1], e);
      break;
    case "ArrowUp":
      if (i > 0) moveTo(order[i - 1], e);
      break;
    case "Home":
      moveTo(order[0], e);
      break;
    case "End":
      moveTo(order[order.length - 1], e);
      break;
    case "ArrowRight":
      if (node?.kind !== "group") break;
      if (!isOpenGroup) onToggle(cur);
      else if (node.children.length) moveTo(node.children[0].id, e);
      break;
    case "ArrowLeft": {
      if (isOpenGroup) {
        onToggle(cur);
        break;
      }
      const parent = parentMap(doc.project).get(cur);
      if (parent) moveTo(parent, e);
      break;
    }
    case " ":
      onSelect(cur, { shiftKey: e.shiftKey, ctrlKey: e.ctrlKey, metaKey: e.metaKey });
      active.value = cur;
      break;
    default:
      return;
  }
  // Keep the canvas shortcuts (nudge, fit) from also acting on these keys.
  e.preventDefault();
  e.stopPropagation();
}

function onToggle(id: string) {
  const next = new Set(expanded.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  expanded.value = next;
}

function onDragStart(id: string, e: DragEvent) {
  dragging = doc.selection.includes(id) ? [...doc.selection] : [id];
  if (!doc.selection.includes(id)) doc.select([id]);
  e.dataTransfer?.setData("text/plain", id);
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
}

function validTarget(id: string): boolean {
  return !dragging.some((d) => isAncestorOrSelf(doc.project, d, id));
}

function onDragOver(id: string, position: DropPosition, e: DragEvent) {
  const ok = dragging.length > 0 && validTarget(id);
  dropHint.value = ok ? { id, position } : null;
  if (e.dataTransfer) e.dataTransfer.dropEffect = ok ? "move" : "none";
}

function onDrop(id: string, position: DropPosition) {
  dropHint.value = null;
  const moving = dragging;
  dragging = [];
  if (!moving.length || !validTarget(id)) return;
  const hit = locate(doc.project.nodes, id);
  if (!hit) return;
  const target =
    position === "inside"
      ? { parentId: id, index: hit.node.kind === "group" ? hit.node.children.length : 0 }
      : { parentId: hit.parent?.id ?? null, index: hit.index + (position === "after" ? 1 : 0) };
  doc.mutate("Move in tree", (d) => void moveNodes(d, moving, target));
  if (position === "inside") expanded.value = new Set([...expanded.value, id]);
}

function onDropRoot() {
  dropHint.value = null;
  const moving = dragging;
  dragging = [];
  if (moving.length)
    doc.mutate("Move in tree", (d) => void moveNodes(d, moving, { parentId: null, index: d.nodes.length }));
}

// Alt + hover a row: fade everything else on the canvas.
const peek = usePeek();

const count = computed(() => {
  let n = 0;
  walk(doc.project.nodes, (node) => void (node.kind === "piece" && n++));
  return n;
});
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col">
    <div class="pane-title flex items-center justify-between">
      <span>Pieces</span>
      <span class="font-normal normal-case tabular-nums">{{ count }}</span>
    </div>
    <ul
      ref="tree"
      role="tree"
      aria-label="Pieces"
      aria-multiselectable="true"
      class="min-h-0 flex-1 overflow-auto py-1"
      @dragover.prevent
      @drop.self.prevent="onDropRoot"
      @dragend="dropHint = null"
      @click="onClick"
      @dblclick="onDblClick"
      @keydown="onKeydown"
      @pointermove="peek.onPointerMove"
      @pointerleave="peek.onPointerLeave"
      @contextmenu.self.prevent="editor.openMenu($event, commands.entries(['select_all', 'deselect']))"
    >
      <TreeRow
        v-for="node in doc.project.nodes"
        :key="node.id"
        :node="node"
        :depth="0"
        :selected="selected"
        :expanded="expanded"
        :drop-hint="dropHint"
        :focus-id="focusId"
        @toggle="onToggle"
        @rename="actions.rename"
        @menu="onMenu"
        @dragstart="onDragStart"
        @dragover="onDragOver"
        @drop="onDrop"
      />
      <li v-if="!doc.project.nodes.length" class="px-3 py-6 text-center text-xs text-zinc-400">
        Import an SVG to add pieces.
      </li>
    </ul>
  </div>
</template>
