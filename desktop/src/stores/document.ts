import { applyPatches, type Draft, enablePatches, type Patch, produce, produceWithPatches } from "immer";
import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { appLog } from "../bridge";
import type { Project } from "../generated/Project";
import { normalizeLayouts } from "../model/layout";
import { emptyProject } from "../model/project";
import { collapseToGroups, parentMap } from "../model/tree";
import { useEditor } from "./editor";

enablePatches();

/** Edits a draft of the project in place. */
export type Recipe = (draft: Draft<Project>) => void;

/** Runs a recipe, then brings layouts back in line with the piece tree. */
function normalized(recipe: Recipe): Recipe {
  return (draft) => {
    recipe(draft);
    normalizeLayouts(draft as Project, useEditor().appCutSettings);
  };
}

export interface HistoryEntry {
  label: string;
  patches: Patch[];
  inverse: Patch[];
}

/** Maximum undo depth. */
const HISTORY_LIMIT = 200;

/**
 * The open project and its edit history.
 *
 * The project is immutable: every change goes through `mutate` (or a
 * gesture), which records immer patches for undo/redo. Gestures (drags)
 * re-run their recipe against the state at the start of the gesture on every
 * move, and record a single history entry when they end.
 */
export const useDocument = defineStore("document", () => {
  const project = shallowRef<Project>(emptyProject());
  const path = ref<string | null>(null);
  const undoStack = shallowRef<HistoryEntry[]>([]);
  const redoStack = shallowRef<HistoryEntry[]>([]);
  /** Top of the undo stack when last saved or loaded. */
  const savedAt = shallowRef<HistoryEntry | null>(null);
  /** Selected node ids (canvas view). */
  const selection = ref<string[]>([]);
  /** Selected instance ids in the active layout (layout view). */
  const layoutSelection = ref<string[]>([]);
  const activeMatId = ref<string | null>(null);
  const activeLayoutId = ref(project.value.layouts[0]?.id ?? "");
  /** Incremented whenever a project is opened, so views can reset. */
  const loads = ref(0);

  let gestureBase: Project | null = null;

  const dirty = computed(() => (undoStack.value.at(-1) ?? null) !== savedAt.value);
  const canUndo = computed(() => undoStack.value.length > 0);
  const canRedo = computed(() => redoStack.value.length > 0);
  const fileName = computed(() => (path.value ? path.value.split(/[\\/]/).pop()! : "Untitled"));
  const activeLayout = computed(
    () => project.value.layouts.find((l) => l.id === activeLayoutId.value) ?? project.value.layouts[0] ?? null,
  );

  function record(entry: HistoryEntry) {
    // Every edit is one labelled history entry, which makes it the log line.
    appLog(`edit: ${entry.label}`);
    undoStack.value = [...undoStack.value, entry].slice(-HISTORY_LIMIT);
    redoStack.value = [];
  }

  /** Drops selected ids that no longer exist and fixes the active layout. */
  function reconcile() {
    const ids = parentMap(project.value);
    if (selection.value.some((id) => !ids.has(id))) {
      selection.value = selection.value.filter((id) => ids.has(id));
    }
    if (!project.value.layouts.some((l) => l.id === activeLayoutId.value)) {
      activeLayoutId.value = project.value.layouts[0]?.id ?? "";
    }
    const layout = activeLayout.value;
    const instances = new Set(layout?.instances.map((i) => i.id));
    if (layoutSelection.value.some((id) => !instances.has(id))) {
      layoutSelection.value = layoutSelection.value.filter((id) => instances.has(id));
    }
    if (!layout?.mats.some((m) => m.id === activeMatId.value)) {
      activeMatId.value = layout?.mats[0]?.id ?? null;
    }
  }

  /** Applies an edit and records it for undo. Returns false if nothing changed. */
  function mutate(label: string, recipe: Recipe): boolean {
    if (gestureBase) cancelGesture();
    const [next, patches, inverse] = produceWithPatches(project.value, normalized(recipe));
    if (!patches.length) return false;
    project.value = next;
    record({ label, patches, inverse });
    reconcile();
    return true;
  }

  /** Replaces the whole project as one undoable step (e.g. after an import). */
  function replace(label: string, next: Project): void {
    if (gestureBase) cancelGesture();
    const [result, patches, inverse] = produceWithPatches(project.value, () => next);
    if (!patches.length) return;
    project.value = result;
    record({ label, patches, inverse });
    reconcile();
  }

  function beginGesture() {
    gestureBase = project.value;
  }

  /** Shows the gesture's current result without recording it. */
  function updateGesture(recipe: Recipe) {
    if (gestureBase) project.value = produce(gestureBase, normalized(recipe));
  }

  /** Commits the gesture's final result as one history entry. */
  function endGesture(label: string, recipe: Recipe) {
    const base = gestureBase;
    if (!base) return;
    gestureBase = null;
    const [next, patches, inverse] = produceWithPatches(base, normalized(recipe));
    project.value = next;
    if (patches.length) record({ label, patches, inverse });
  }

  function cancelGesture() {
    if (gestureBase) project.value = gestureBase;
    gestureBase = null;
  }

  const inGesture = () => gestureBase !== null;

  function undo() {
    cancelGesture();
    const entry = undoStack.value.at(-1);
    if (!entry) return;
    appLog(`undo: ${entry.label}`);
    project.value = applyPatches(project.value, entry.inverse);
    undoStack.value = undoStack.value.slice(0, -1);
    redoStack.value = [...redoStack.value, entry];
    reconcile();
  }

  function redo() {
    cancelGesture();
    const entry = redoStack.value.at(-1);
    if (!entry) return;
    appLog(`redo: ${entry.label}`);
    project.value = applyPatches(project.value, entry.patches);
    redoStack.value = redoStack.value.slice(0, -1);
    undoStack.value = [...undoStack.value, entry];
    reconcile();
  }

  /** Opens a project, clearing history and selection. */
  function load(next: Project, file: string | null) {
    appLog(file ? `loaded project ${file}` : "new project");
    gestureBase = null;
    project.value = next;
    path.value = file;
    undoStack.value = [];
    redoStack.value = [];
    savedAt.value = null;
    selection.value = [];
    layoutSelection.value = [];
    activeLayoutId.value = next.layouts[0]?.id ?? "";
    activeMatId.value = next.layouts[0]?.mats[0]?.id ?? null;
    loads.value++;
  }

  function markSaved(file: string) {
    path.value = file;
    savedAt.value = undoStack.value.at(-1) ?? null;
  }

  /** Sets the canvas selection; a group whose children are all selected is selected instead. */
  function select(ids: string[]) {
    selection.value = collapseToGroups(project.value, [...new Set(ids)]);
  }

  function selectInstances(ids: string[]) {
    layoutSelection.value = [...new Set(ids)];
  }

  /** Switches layout, clearing the layout selection. */
  function setActiveLayout(id: string) {
    activeLayoutId.value = id;
    layoutSelection.value = [];
    reconcile();
  }

  function setActiveMat(id: string) {
    activeMatId.value = id;
    layoutSelection.value = layoutSelection.value.filter(
      (i) => activeLayout.value?.instances.find((inst) => inst.id === i)?.mat_id === id,
    );
  }

  return {
    project,
    path,
    selection,
    layoutSelection,
    activeMatId,
    activeLayoutId,
    activeLayout,
    loads,
    dirty,
    canUndo,
    canRedo,
    fileName,
    undoStack,
    redoStack,
    mutate,
    replace,
    beginGesture,
    updateGesture,
    endGesture,
    cancelGesture,
    inGesture,
    undo,
    redo,
    load,
    markSaved,
    select,
    selectInstances,
    setActiveLayout,
    setActiveMat,
  };
});
