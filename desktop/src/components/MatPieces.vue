<script setup lang="ts">
import { storeToRefs } from "pinia";
import { computed, nextTick, ref, shallowRef, watch } from "vue";
import { useActions } from "../app/actions";
import { usePeek } from "../app/peek";
import type { Mat } from "../generated/Mat";
import type { Node } from "../generated/Node";
import type { Project } from "../generated/Project";
import { type AutoPlaceOptions, isAutoPlaceable, packSelection } from "../model/autoplace";
import {
  layoutUnits,
  matCutSettings,
  newInstance,
  type PlacedInstance,
  parseCopyId,
  unitColor,
  visibleUnits,
} from "../model/layout";
import { showsInLayout } from "../model/palette";
import { findNode, parentMap, subtreeIds } from "../model/tree";
import { useDocument } from "../stores/document";
import { type MenuEntry, useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";
import AutoPlaceDialog from "./AutoPlaceDialog.vue";
import Icon from "./Icon.vue";

const props = defineProps<{ mat: Mat | null; placed: PlacedInstance[] }>();

const doc = useDocument();
const editor = useEditor();
const notices = useNotices();
const layout = computed(() => doc.activeLayout!);
const selected = computed(() => new Set(doc.layoutSelection));
// Alt + hover a row of either list: fade everything else on the mat.
const peek = usePeek();

/** The instances on this mat; their symmetric copies follow them and aren't listed. */
const onMat = computed(() => props.placed.filter((p) => p.instance.mat_id === props.mat?.id && !p.copyOf));
/** Copies of each unit in the layout, symmetric copies included. */
const copies = computed(() => {
  const out = new Map<string, number>();
  for (const p of props.placed) out.set(p.unit.id, (out.get(p.unit.id) ?? 0) + 1);
  return out;
});
const units = computed(() => visibleUnits(doc.project.nodes));
const unplacedCount = computed(() => units.value.filter((u) => !copies.value.get(u.id)).length);

function toggle(id: string) {
  doc.selectInstances(
    selected.value.has(id) ? doc.layoutSelection.filter((s) => s !== id) : [...doc.layoutSelection, id],
  );
}

// Roving focus: one option is in the tab order; arrow keys move it.
const list = ref<HTMLElement>();
const active = ref<string | null>(null);
/** The option that takes Tab focus: the last one used, else the first selected, else the first. */
const focusId = computed(() => {
  const ids = onMat.value.map((p) => p.instance.id);
  if (active.value && ids.includes(active.value)) return active.value;
  return ids.find((id) => selected.value.has(id)) ?? ids[0] ?? null;
});

function onClick(e: MouseEvent) {
  const id = (e.target as Element).closest<HTMLElement>("[data-id]")?.dataset.id;
  if (!id) return;
  active.value = id;
  if (e.ctrlKey || e.metaKey || e.shiftKey) toggle(id);
  else doc.selectInstances([id]);
}

async function moveTo(id: string, e: KeyboardEvent) {
  active.value = id;
  if (e.shiftKey) {
    if (!selected.value.has(id)) doc.selectInstances([...doc.layoutSelection, id]);
  } else if (!(e.ctrlKey || e.metaKey)) {
    doc.selectInstances([id]);
  }
  await nextTick();
  list.value?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`)?.focus();
}

/** Arrows/Home/End move (Shift adds to the selection, Ctrl moves only); Space toggles. */
function onKeydown(e: KeyboardEvent) {
  const ids = onMat.value.map((p) => p.instance.id);
  const cur = focusId.value;
  if (!cur) return;
  const i = ids.indexOf(cur);
  let next: string | undefined;
  if (e.key === "ArrowDown") next = ids[Math.min(i + 1, ids.length - 1)];
  else if (e.key === "ArrowUp") next = ids[Math.max(i - 1, 0)];
  else if (e.key === "Home") next = ids[0];
  else if (e.key === "End") next = ids[ids.length - 1];
  else if (e.key === " ") {
    e.preventDefault();
    toggle(cur);
    return;
  } else return;
  // Keep the canvas shortcuts (nudge, fit) from also acting on these keys.
  e.preventDefault();
  e.stopPropagation();
  if (next) void moveTo(next, e);
}

function place(unit: Node) {
  const mat = props.mat;
  if (!mat) return;
  const inst = newInstance(unit.id, mat, matCutSettings(doc.project, layout.value, mat, editor.appCutSettings));
  const layoutId = layout.value.id;
  doc.mutate(`Place ${unit.name}`, (d) => void d.layouts.find((l) => l.id === layoutId)?.instances.push(inst));
  doc.selectInstances([inst.id]);
}

// Full piece list as a folder tree: plain (non-attached) groups are folders;
// pieces and attached groups are the units that get placed.

/** Only list pieces whose color matches the mat's. */
const matchColor = ref(false);
const matColor = computed(() => props.mat?.color?.toLowerCase() ?? null);
const filtering = computed(() => matchColor.value && matColor.value !== null);
const { layoutCollapsed: collapsed } = storeToRefs(editor);

/**
 * Pieces-list rows picked by a click. They stay highlighted (even with
 * nothing placed) while the selection is still the one that click made.
 */
const picked = shallowRef<{ ids: Set<string>; selection: string[] } | null>(null);
watch(
  () => doc.layoutSelection,
  (sel) => {
    const p = picked.value;
    if (p && !(sel.length === p.selection.length && sel.every((id, i) => id === p.selection[i]))) picked.value = null;
  },
);

/** Pieces-list rows shown selected: the units of selected items, and rows picked by a click. */
const selectedRows = computed(() => {
  const out = new Set(picked.value?.ids);
  for (const p of props.placed) if (!p.copyOf && selected.value.has(p.instance.id)) out.add(p.unit.id);
  return out;
});

/** Items on this mat placed from the pieces under node `id`. */
function placementsOf(id: string): string[] {
  const node = findNode(doc.project, id);
  if (!node) return [];
  const under = new Set(subtreeIds(node));
  return onMat.value.filter((p) => under.has(p.unit.id)).map((p) => p.instance.id);
}

/** Items on this mat placed from the pieces under any of the nodes `ids`. */
function placementsOfAll(ids: Iterable<string>): string[] {
  return [...new Set([...ids].flatMap(placementsOf))];
}

/** The row the last plain or Ctrl click picked: where a Shift click's range starts. */
const anchor = ref<string | null>(null);

/** Picks the rows `ids`, selecting their placements on this mat (and `keep`'s). */
function pickRows(ids: Set<string>, keep: string[] = []) {
  editor.matFocus = false;
  doc.selectInstances([...keep, ...placementsOfAll(ids)]);
  picked.value = { ids, selection: [...doc.layoutSelection] };
}

/**
 * A click on a piece (or folder) selects it and every copy of it on this
 * mat. Ctrl adds it to the selection, or takes it out; Shift picks every
 * row from the last one clicked to this one (Ctrl+Shift adds them).
 */
function onPieceClick(e: MouseEvent) {
  const id = (e.target as Element).closest<HTMLElement>("[data-id]")?.dataset.id;
  if (!id) return;
  const additive = e.ctrlKey || e.metaKey;
  const order = rows.value.map((r) => r.node.id);
  const from = anchor.value ? order.indexOf(anchor.value) : -1;
  if (e.shiftKey && from >= 0) {
    const to = order.indexOf(id);
    const range = order.slice(Math.min(from, to), Math.max(from, to) + 1);
    if (additive) pickRows(new Set([...selectedRows.value, ...range]), doc.layoutSelection);
    else pickRows(new Set(range));
    return;
  }
  anchor.value = id;
  if (!additive) {
    pickRows(new Set([id]));
    return;
  }
  const ids = new Set(selectedRows.value);
  const current = new Set(doc.layoutSelection);
  const adding = !ids.has(id);
  if (adding) ids.add(id);
  else ids.delete(id);
  for (const i of placementsOf(id)) {
    if (adding) current.add(i);
    else current.delete(i);
  }
  editor.matFocus = false;
  doc.selectInstances([...current]);
  picked.value = { ids, selection: [...doc.layoutSelection] };
}

/** The units the rows `ids` stand for: a folder's listed pieces, else the piece itself. */
function unitsOfRows(ids: Iterable<string>): Node[] {
  const out = new Map<string, Node>();
  for (const id of ids) {
    const node = findNode(doc.project, id);
    if (!node) continue;
    if (isFolder(node) && node.kind === "group") for (const u of shownUnits(node.children)) out.set(u.id, u);
    else if (showsInLayout(node)) out.set(node.id, node);
  }
  return [...out.values()];
}

const actions = useActions();
/** Units the open Auto Place dialog is limited to, fixed when it opened. */
const autoPlaceUnits = shallowRef<Set<string> | null>(null);
const autoPlaceUnplaced = computed(() => {
  const only = autoPlaceUnits.value;
  if (!only) return 0;
  const placedIds = new Set(layout.value.instances.map((i) => i.node_id));
  return [...only].filter((id) => !placedIds.has(id)).length;
});

function runAutoPlace(options: AutoPlaceOptions) {
  const only = autoPlaceUnits.value;
  autoPlaceUnits.value = null;
  if (only) actions.mats.autoPlace(options, only);
}

/** Takes every copy of `units` off this mat. */
function removeFromMat(units: Node[]) {
  const ids = new Set(units.map((u) => u.id));
  const gone = new Set(onMat.value.filter((p) => ids.has(p.unit.id)).map((p) => p.instance.id));
  if (!gone.size) return;
  const layoutId = layout.value.id;
  const kept = doc.layoutSelection.filter((id) => !gone.has(id));
  doc.mutate(`Remove from ${props.mat?.name ?? "mat"}`, (d) => {
    const l = d.layouts.find((x) => x.id === layoutId);
    if (l) l.instances = l.instances.filter((i) => !gone.has(i.id));
  });
  doc.selectInstances(kept);
}

/** Right-click on the pieces list: pick the row (unless it is picked already), then act on the picked rows. */
function onPieceMenu(e: MouseEvent) {
  const id = (e.target as Element).closest<HTMLElement>("[data-id]")?.dataset.id;
  if (!id) return;
  if (!selectedRows.value.has(id)) {
    anchor.value = id;
    pickRows(new Set([id]));
  }
  const units = unitsOfRows(selectedRows.value);
  const placeable = units.filter(isAutoPlaceable);
  const mat = props.mat;
  const ids = new Set(units.map((u) => u.id));
  const here = onMat.value.filter((p) => ids.has(p.unit.id)).length;
  const entries: MenuEntry[] = [
    {
      label: placeable.length > 1 ? `Auto Place ${placeable.length} Pieces…` : "Auto Place…",
      disabled: !placeable.length,
      run: () => void (autoPlaceUnits.value = new Set(placeable.map((u) => u.id))),
    },
    null,
    {
      label: mat ? `Place All on ${mat.name}` : "Place All on Mat",
      disabled: !mat || !units.length,
      run: () => placeUnits(units.length === 1 ? `Place ${units[0].name}` : "Place all", units),
    },
    {
      label: mat ? `Remove from ${mat.name}${here ? ` (${here})` : ""}` : "Remove from Mat",
      disabled: !here,
      run: () => removeFromMat(units),
    },
  ];
  editor.openMenu(e, entries);
}

/**
 * The item Alt-hovered on the mat (a symmetric copy counts as its piece):
 * its rows in both lists show the hover highlight.
 */
const stageHover = computed(() => {
  const key = editor.stageHoverId;
  if (!key) return null;
  const id = parseCopyId(key).id;
  const p = props.placed.find((q) => q.instance.id === id);
  return p ? { instance: id, unit: p.unit.id } : null;
});

/** Background of a row: selected, else hovered (by the pointer, or from the mat with Alt). */
function rowClass(isSelected: boolean, stageHovered: boolean): string {
  if (isSelected) return "bg-accent-500/15 text-zinc-900 dark:text-white";
  return stageHovered ? "bg-zinc-100 dark:bg-zinc-800/60" : "hover:bg-zinc-100 dark:hover:bg-zinc-800/60";
}

// Reveal in Hierarchy: scroll to the items on this mat, and in the pieces
// list open their folders (and drop the color filter if it hides them) and
// scroll to the first.
const piecesList = ref<HTMLElement>();
watch(
  () => editor.revealRequest,
  async (req) => {
    if (!req) return;
    const ids = new Set(req.ids.map((id) => parseCopyId(id).id));
    const unitIds = props.placed.filter((p) => !p.copyOf && ids.has(p.instance.id)).map((p) => p.unit.id);
    const units = unitIds.map((id) => findNode(doc.project, id)).filter((n): n is Node => !!n);
    if (units.some((u) => !shown(u))) matchColor.value = false;
    const parents = parentMap(doc.project);
    const next = new Set(collapsed.value);
    for (const id of unitIds) for (let p = parents.get(id); p; p = parents.get(p)) next.delete(p);
    if (next.size !== collapsed.value.size) collapsed.value = next;
    await nextTick();
    const scrollTo = (el: HTMLElement | undefined, order: string[]) => {
      const first = order.find((id) => ids.has(id) || unitIds.includes(id));
      if (first) el?.querySelector(`[data-id="${CSS.escape(first)}"]`)?.scrollIntoView({ block: "nearest" });
    };
    scrollTo(
      list.value,
      onMat.value.map((p) => p.instance.id),
    );
    scrollTo(
      piecesList.value,
      rows.value.map((r) => r.node.id),
    );
  },
);

function isFolder(n: Node): boolean {
  return n.kind === "group" && !n.attached;
}

function shown(unit: Node): boolean {
  if (!showsInLayout(unit)) return false;
  return !filtering.value || unitColor(unit).toLowerCase() === matColor.value;
}

/** The units under `nodes` that the list shows. */
function shownUnits(nodes: Node[]): Node[] {
  return layoutUnits(nodes).filter(shown);
}

type Row = { kind: "folder"; node: Node; depth: number; units: Node[] } | { kind: "unit"; node: Node; depth: number };

const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const visit = (nodes: Node[], depth: number) => {
    for (const n of nodes) {
      if (isFolder(n) && n.kind === "group") {
        const units = shownUnits(n.children);
        if (!units.length) continue;
        out.push({ kind: "folder", node: n, depth, units });
        if (!collapsed.value.has(n.id)) visit(n.children, depth + 1);
      } else if (shown(n)) {
        out.push({ kind: "unit", node: n, depth });
      }
    }
  };
  visit(doc.project.nodes, 0);
  return out;
});

function toggleFolder(id: string) {
  const next = new Set(collapsed.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  collapsed.value = next;
}

/** Places one copy of each of `units`, packed together on the mat, and selects them. */
function placeUnits(label: string, units: Node[]) {
  const mat = props.mat;
  if (!mat || !units.length) return;
  const cs = matCutSettings(doc.project, layout.value, mat, editor.appCutSettings);
  const insts = units.map((u) => newInstance(u.id, mat, cs));
  const ids = insts.map((i) => i.id);
  const layoutId = layout.value.id;
  let unfit = 0;
  doc.mutate(label, (d) => {
    d.layouts.find((l) => l.id === layoutId)?.instances.push(...insts);
    unfit = packSelection(d as Project, layoutId, mat.id, ids, editor.appCutSettings, editor.pack).unfit;
  });
  doc.selectInstances(ids);
  if (unfit) notices.info(`Placed ${ids.length} item(s); ${unfit} didn't fit and sit at the mat's corner.`);
}

/** Places one copy of each listed unit in a folder. */
function placeAll(folder: Node, units: Node[]) {
  placeUnits(`Place all of ${folder.name}`, units);
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col">
    <div class="pane-title flex items-center justify-between">
      <span>On this mat</span>
      <span class="font-normal normal-case tabular-nums">{{ onMat.length }}</span>
    </div>
    <ul
      ref="list"
      class="max-h-[40%] min-h-12 overflow-auto py-1"
      role="listbox"
      aria-label="Items on this mat"
      aria-multiselectable="true"
      @click="onClick"
      @keydown="onKeydown"
      @pointermove="peek.onPointerMove"
      @pointerleave="peek.onPointerLeave"
    >
      <li
        v-for="p in onMat"
        :key="p.instance.id"
        :data-id="p.instance.id"
        role="option"
        :aria-selected="selected.has(p.instance.id)"
        :tabindex="p.instance.id === focusId ? 0 : -1"
        class="flex h-7 cursor-default items-center gap-1.5 px-3 text-sm outline-none focus-visible:ring-2 focus-visible:ring-accent-500/40 focus-visible:ring-inset"
        :class="rowClass(selected.has(p.instance.id), stageHover?.instance === p.instance.id)"
      >
        <span class="size-3 shrink-0 rounded-sm border border-black/10" :style="{ background: unitColor(p.unit) }" />
        <Icon v-if="p.unit.kind === 'group'" name="paperclip" :size="12" class="shrink-0 text-accent-600" />
        <span class="min-w-0 flex-1 truncate">{{ p.unit.name }}</span>
        <span
          v-if="(copies.get(p.unit.id) ?? 0) > 1"
          class="shrink-0 text-[10px] text-zinc-500"
          title="Copies in this layout"
        >
          ×{{ copies.get(p.unit.id) }}
        </span>
        <span v-if="p.instance.rotation" class="shrink-0 font-mono text-[10px] text-zinc-500"
          >{{ Math.round(p.instance.rotation) }}°</span
        >
      </li>
      <li v-if="!onMat.length" class="px-3 py-3 text-xs text-zinc-400">Nothing on this mat.</li>
    </ul>

    <div class="pane-title flex items-center gap-2 border-t border-zinc-200 dark:border-zinc-800">
      <span class="flex-1">Pieces</span>
      <button
        type="button"
        class="tool -my-1 h-6 shrink-0 gap-1 px-1.5 text-[11px] font-normal normal-case"
        :class="{ 'bg-accent-500/15 text-accent-700 dark:text-accent-400': matchColor }"
        :aria-pressed="matchColor"
        :disabled="!matColor"
        :title="matColor ? 'Only show pieces that match this mat\'s color' : 'This mat has no color'"
        @click="matchColor = !matchColor"
      >
        <span class="size-2.5 rounded-sm border border-black/10" :style="{ background: mat?.color ?? 'transparent' }" />
        Match color
      </button>
      <span class="font-normal normal-case tabular-nums" title="Not placed in this layout"
        >{{ unplacedCount }} not placed</span
      >
    </div>
    <!-- biome-ignore lint/a11y/useKeyWithClickEvents: selecting a piece's placements is a pointer shortcut; "On this mat" selects by keyboard -->
    <ul
      ref="piecesList"
      class="min-h-0 flex-1 overflow-auto py-1"
      aria-label="Pieces in this project"
      @click="onPieceClick"
      @contextmenu="onPieceMenu"
      @pointermove="peek.onPointerMove"
      @pointerleave="peek.onPointerLeave"
    >
      <template v-for="r in rows" :key="r.node.id">
        <li
          v-if="r.kind === 'folder'"
          :data-id="r.node.id"
          class="group flex h-7 cursor-default items-center gap-1 pr-3 text-sm text-zinc-600 dark:text-zinc-300"
          :class="
            rowClass(
              selectedRows.has(r.node.id),
              !!stageHover && collapsed.has(r.node.id) && r.units.some((u) => u.id === stageHover?.unit),
            )
          "
          :style="{ paddingLeft: `${r.depth * 14 + 4}px` }"
        >
          <button
            type="button"
            class="grid size-4 shrink-0 place-items-center text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"
            :aria-expanded="!collapsed.has(r.node.id)"
            :aria-label="collapsed.has(r.node.id) ? 'Expand' : 'Collapse'"
            @click.stop="toggleFolder(r.node.id)"
          >
            <Icon
              name="chevron"
              :size="12"
              class="transition-transform"
              :class="{ 'rotate-90': !collapsed.has(r.node.id) }"
            />
          </button>
          <Icon name="folder" :size="14" class="shrink-0 text-zinc-400" />
          <span class="min-w-0 flex-1 truncate">{{ r.node.name }}</span>
          <button
            type="button"
            class="tool -mr-1 h-6 shrink-0 px-1.5 text-xs"
            :disabled="!mat"
            :title="mat ? `Place one copy of each of ${r.units.length} item(s) on ${mat.name}` : 'Add a mat first'"
            @click.stop="placeAll(r.node, r.units)"
          >
            <Icon name="plus" :size="12" />Place all
          </button>
        </li>
        <li
          v-else
          :data-id="r.node.id"
          class="group flex h-7 cursor-default items-center gap-1.5 pr-3 text-sm text-zinc-600 dark:text-zinc-300"
          :class="rowClass(selectedRows.has(r.node.id), stageHover?.unit === r.node.id)"
          :style="{ paddingLeft: `${r.depth * 14 + 24}px` }"
        >
          <span class="size-3 shrink-0 rounded-sm border border-black/10" :style="{ background: unitColor(r.node) }" />
          <Icon v-if="r.node.kind === 'group'" name="paperclip" :size="12" class="shrink-0 text-accent-600" />
          <span
            class="min-w-0 flex-1 truncate"
            :class="{ 'text-zinc-400 dark:text-zinc-500': copies.get(r.node.id) }"
            >{{
              r.node.name
            }}</span
          >
          <span v-if="copies.get(r.node.id)" class="shrink-0 text-[10px] text-zinc-500" title="Copies in this layout"
            >×{{ copies.get(r.node.id) }}</span
          >
          <button
            type="button"
            class="tool -mr-1 h-6 shrink-0 px-1.5 text-xs"
            :disabled="!mat"
            :title="
              mat
                ? copies.get(r.node.id)
                  ? `Place another copy on ${mat.name}`
                  : `Place on ${mat.name}`
                : 'Add a mat first'
            "
            @click.stop="place(r.node)"
          >
            <Icon name="plus" :size="12" />Place
          </button>
        </li>
      </template>
      <li v-if="!units.length" class="px-3 py-3 text-xs text-zinc-400">No pieces in this project.</li>
      <li v-else-if="!rows.length" class="px-3 py-3 text-xs text-zinc-400">No pieces match this mat's color.</li>
    </ul>
    <AutoPlaceDialog
      v-if="autoPlaceUnits"
      :initial="editor.autoPlace"
      :unplaced="autoPlaceUnplaced"
      :selected="autoPlaceUnits.size"
      @run="runAutoPlace"
      @close="autoPlaceUnits = null"
    />
  </div>
</template>
