import {
  type AlignMode,
  alignDeltas,
  type BoundsOf,
  type Delta,
  distributeDeltas,
  flipDelta,
  rotateDelta,
  selectionBounds,
  uniform,
} from "../canvas/ops";
import type { Action } from "../generated/Action";
import type { Project } from "../generated/Project";
import type { Matrix } from "../geometry/matrix";
import { translation } from "../geometry/matrix";
import { type AutoPlaceOptions, type AutoPlaceResult, autoPlace } from "../model/autoplace";
import { groupNodes, ungroupNodes } from "../model/grouping";
import { copyInstances, copyMat, extraCopies, pasteInstances, pasteMats } from "../model/layout";
import { findNode, isGroup, parentMap, pasteParent, pieces, topLevel, walk } from "../model/tree";
import { canvasGeometry, copyNodes, pasteNodes } from "../model/view";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";
import { confirmDialog } from "./dialogs";

/**
 * Edits shared by the toolbar, inspectors and keyboard shortcuts. Transform
 * edits act on the active scene's selection (canvas nodes or layout
 * instances). Each edit records one undo step.
 */
export function useActions() {
  const doc = useDocument();
  const editor = useEditor();

  function withSelection(label: string, make: (ids: string[], bounds: BoundsOf) => Delta[]) {
    const scene = editor.scene;
    if (!scene?.selected.length) return;
    const deltas = make(scene.selected, scene.bounds);
    if (!deltas.length) return;
    const apply = scene.transformer();
    doc.mutate(label, (d) => {
      for (const [id, delta] of deltas) apply(d as Project, [id], delta);
    });
  }

  /** Whether edits act on the current mat (the layout view's mat list has focus). */
  const onMats = () => editor.activeView === "layout" && editor.matFocus;
  const activeMat = () => doc.activeLayout?.mats.find((m) => m.id === doc.activeMatId) ?? null;

  /** Edits the active layout (on a draft). */
  function editLayout(label: string, fn: (l: Project["layouts"][number]) => void) {
    const id = doc.activeLayout?.id;
    if (!id) return;
    doc.mutate(label, (d) => {
      const l = (d as Project).layouts.find((x) => x.id === id);
      if (l) fn(l);
    });
  }

  /** Pastes `clip` mats into the active layout at `index`, making the first current. */
  function insertMats(label: string, clip: ReturnType<typeof copyMat>[], index: number) {
    const mats = clip.filter((c) => !!c);
    if (!mats.length) return;
    let created: string[] = [];
    editLayout(label, (l) => void (created = pasteMats(doc.project, l, mats, index)));
    if (created[0]) doc.setActiveMat(created[0]);
  }

  const mats = {
    /** Copies the current mat and what is placed on it. */
    copy() {
      const l = doc.activeLayout;
      const m = activeMat();
      const clip = l && m ? copyMat(l, m.id) : null;
      if (clip) editor.matClipboard = [clip];
    },
    /** Pastes copied mats above the current mat (at the end if there is none). */
    paste() {
      const l = doc.activeLayout;
      if (!l || !editor.matClipboard.length) return;
      const i = l.mats.findIndex((m) => m.id === doc.activeMatId);
      insertMats("Paste mat", editor.matClipboard, i < 0 ? l.mats.length : i);
    },
    /** Copies the current mat right below it. */
    duplicate() {
      const l = doc.activeLayout;
      const m = activeMat();
      if (!l || !m) return;
      insertMats("Duplicate mat", [copyMat(l, m.id)], l.mats.indexOf(m) + 1);
    },
    /** Removes the current mat and its placements; asks first if anything is on it. */
    async remove(ask = true) {
      const l = doc.activeLayout;
      const mat = activeMat();
      if (!l || !mat) return;
      const count = l.instances.filter((i) => i.mat_id === mat.id).length;
      const message = `Delete ${mat.name}? Its ${count} item(s) will be removed from this layout.`;
      if (ask && count && !(await confirmDialog(message, "Delete"))) return;
      // The mat below becomes current; the one above if this was the last.
      const index = l.mats.findIndex((m) => m.id === mat.id);
      const next = l.mats[index + 1] ?? l.mats[index - 1] ?? null;
      editLayout(ask ? "Delete mat" : "Cut mat", (x) => {
        x.mats = x.mats.filter((m) => m.id !== mat.id);
        x.instances = x.instances.filter((i) => i.mat_id !== mat.id);
      });
      if (next) doc.setActiveMat(next.id);
    },
    /** Moves the current mat `step` places up (negative) or down the list. */
    move(step: number) {
      const l = doc.activeLayout;
      const m = activeMat();
      if (!l || !m) return;
      const from = l.mats.indexOf(m);
      const to = from + step;
      if (to < 0 || to >= l.mats.length) return;
      editLayout("Reorder mats", (x) => {
        const [moved] = x.mats.splice(from, 1);
        x.mats.splice(to, 0, moved);
      });
    },
    rename(id: string, name: string) {
      const trimmed = name.trim();
      if (!trimmed) return;
      editLayout("Rename mat", (l) => {
        const m = l.mats.find((x) => x.id === id);
        if (m && m.name !== trimmed) m.name = trimmed;
      });
    },
    setColor(id: string, color: string) {
      editLayout("Mat color", (l) => {
        const m = l.mats.find((x) => x.id === id);
        if (m) m.color = color;
      });
    },
    /** Moves the selected placements to another mat of the layout, keeping them selected. */
    moveSelectionTo(matId: string) {
      const ids = [...doc.layoutSelection];
      if (!ids.length) return;
      editLayout("Move to mat", (l) => {
        for (const inst of l.instances) if (ids.includes(inst.id)) inst.mat_id = matId;
      });
      doc.setActiveMat(matId);
      doc.selectInstances(ids);
    },
    /**
     * Runs Auto Place on the active layout with `options` (remembered for
     * next time), only on the units `only` names if given, and reports it.
     */
    autoPlace(options: AutoPlaceOptions, only?: ReadonlySet<string>) {
      const id = doc.activeLayout?.id;
      if (!id) return;
      editor.autoPlace = options;
      let result: AutoPlaceResult = { placed: 0, newMats: 0, removedMats: 0, oversize: 0 };
      doc.mutate(
        "Auto Place",
        (d) => void (result = autoPlace(d as Project, id, editor.appCutSettings, options, only)),
      );
      const parts = [`Placed ${result.placed} item(s)`];
      if (result.removedMats) parts.push(`replaced ${result.removedMats} mat(s)`);
      if (result.newMats) parts.push(`${result.newMats} new mat(s)`);
      const oversize = result.oversize
        ? ` ${result.oversize} item(s) are bigger than a mat and reach past its edge.`
        : "";
      useNotices().info(`${parts.join(", ")}.${oversize}`);
    },
    /** Selected placements that repeat a unit another selected placement already places. */
    extraCopies(): string[] {
      const l = doc.activeLayout;
      return l ? extraCopies(l, doc.layoutSelection) : [];
    },
    /** Removes the selection's extra copies, leaving one of each unit selected. */
    deleteExtraCopies() {
      const extra = new Set(mats.extraCopies());
      if (!extra.size) return;
      const kept = doc.layoutSelection.filter((id) => !extra.has(id));
      editLayout("Delete extra copies", (l) => {
        l.instances = l.instances.filter((i) => !extra.has(i.id));
      });
      doc.selectInstances(kept);
    },
  };

  /** Copies the scene's selection into the clipboard of its view. */
  function copyPieces() {
    const scene = editor.scene;
    if (!scene?.selected.length) return;
    if (scene.kind === "canvas") {
      editor.canvasClipboard = copyNodes(doc.project, canvasGeometry(doc.project), scene.selected);
      return;
    }
    const layout = doc.activeLayout;
    if (layout) editor.layoutClipboard = copyInstances(layout, scene.selected);
  }

  function selectedPieces(project: Project) {
    const ids = new Set(doc.selection);
    const out: ReturnType<typeof pieces> = [];
    walk(project.nodes, (node) => {
      if (ids.has(node.id)) out.push(...pieces([node]));
    });
    return [...new Set(out)];
  }

  return {
    mats,
    /** Whether edits act on the current mat rather than placed pieces. */
    onMats,
    nudge(dx: number, dy: number) {
      withSelection("Nudge", (ids) => uniform(ids, translation(dx, dy)));
    },
    align(mode: AlignMode) {
      withSelection("Align", (ids, bounds) => alignDeltas(bounds, ids, mode));
    },
    distribute(axis: "x" | "y") {
      withSelection("Distribute", (ids, bounds) => distributeDeltas(bounds, ids, axis));
    },
    flip(axis: "horizontal" | "vertical") {
      if (!editor.scene?.canFlip) return;
      withSelection("Flip", (ids, bounds) => {
        const b = selectionBounds(bounds, ids);
        return b ? uniform(ids, flipDelta(b, axis)) : [];
      });
    },
    rotate(degrees: number) {
      withSelection("Rotate", (ids, bounds) => {
        const b = selectionBounds(bounds, ids);
        return b ? uniform(ids, rotateDelta(b, degrees)) : [];
      });
    },
    /** Applies one world-space change to the whole selection (inspector edits). */
    transformSelection(label: string, delta: Matrix) {
      withSelection(label, (ids) => uniform(ids, delta));
    },
    deleteSelection() {
      if (onMats()) {
        void mats.remove();
        return;
      }
      const scene = editor.scene;
      if (!scene?.selected.length) return;
      const ids = scene.selected;
      doc.mutate(scene.kind === "canvas" ? "Delete" : "Remove from layout", (d) => scene.remove(d as Project, ids));
      scene.clear();
    },
    duplicateSelection() {
      if (onMats()) {
        mats.duplicate();
        return;
      }
      const scene = editor.scene;
      if (!scene?.selected.length) return;
      const ids = scene.selected;
      let created: string[] = [];
      doc.mutate("Duplicate", (d) => void (created = scene.duplicate(d as Project, ids)));
      scene.select(created);
    },
    /**
     * Copies the selection into the active view's clipboard: canvas nodes and
     * layout instances are kept apart, so each pastes only where it came from.
     */
    copy() {
      if (onMats()) {
        mats.copy();
        return;
      }
      copyPieces();
    },
    /** Pastes the active view's clipboard: onto the canvas, or onto the current mat. */
    paste() {
      if (onMats()) {
        mats.paste();
        return;
      }
      const scene = editor.scene;
      if (scene?.kind === "canvas") {
        const clip = editor.canvasClipboard;
        if (!clip.length) return;
        const geometry = canvasGeometry(doc.project);
        const parent = pasteParent(doc.project, doc.selection);
        let pasted: string[] = [];
        doc.mutate("Paste", (d) => void (pasted = pasteNodes(d as Project, geometry, clip, parent)));
        if (pasted.length) doc.select(pasted);
        return;
      }
      const layoutId = doc.activeLayout?.id;
      const matId = doc.activeMatId;
      const clip = editor.layoutClipboard;
      if (scene?.kind !== "layout" || !layoutId || !matId || !clip.length) return;
      let created: string[] = [];
      doc.mutate("Paste", (d) => {
        const project = d as Project;
        const layout = project.layouts.find((l) => l.id === layoutId);
        if (layout) created = pasteInstances(project, layout, matId, clip);
      });
      if (created.length) doc.selectInstances(created);
    },
    /** Copies the selection (or the current mat), then removes it. */
    cut() {
      if (onMats()) {
        mats.copy();
        void mats.remove(false);
        return;
      }
      const scene = editor.scene;
      if (!scene?.selected.length) return;
      copyPieces();
      const ids = scene.selected;
      doc.mutate("Cut", (d) => scene.remove(d as Project, ids));
      scene.clear();
    },
    selectAll() {
      editor.scene?.selectAll();
    },
    clearSelection() {
      editor.scene?.clear();
    },
    rename(id: string, name: string) {
      const trimmed = name.trim();
      if (trimmed) doc.mutate("Rename", (d) => void (findNode(d as Project, id)!.name = trimmed));
    },
    /** Sets the color of every selected piece, including pieces inside selected groups. */
    setColor(color: string) {
      doc.mutate("Set color", (d) => {
        for (const p of selectedPieces(d as Project)) p.color = color;
      });
    },
    setAction(action: Action) {
      doc.mutate("Set action", (d) => {
        for (const p of selectedPieces(d as Project)) p.action = action;
      });
    },
    /** Groups the canvas selection (Ctrl+G), or groups it as an attachment (Alt+A). */
    group(attached = false) {
      if (editor.scene?.kind !== "canvas") return;
      const ids = topLevel(doc.project, doc.selection);
      if (!ids.length) return;
      // A lone group, or the whole contents of one group, just turns that
      // group into an attachment.
      const only = ids.length === 1 ? findNode(doc.project, ids[0]) : null;
      const parentId = parentMap(doc.project).get(ids[0]) ?? null;
      const parent = parentId ? findNode(doc.project, parentId) : null;
      const wholeGroup =
        parent &&
        isGroup(parent) &&
        parent.children.length === ids.length &&
        ids.every((i) => parent.children.some((c) => c.id === i));
      const target = only && isGroup(only) ? only : wholeGroup ? parent : null;
      if (attached && target) {
        const id = target.id;
        doc.mutate("Attach", (d) => {
          const node = findNode(d as Project, id);
          if (node?.kind === "group") node.attached = true;
        });
        return;
      }
      const geometry = canvasGeometry(doc.project);
      let created: string | null = null;
      doc.mutate(
        attached ? "Attach" : "Group",
        (d) => void (created = groupNodes(d as Project, geometry, ids, attached)),
      );
      if (created) doc.select([created]);
    },
    /** Replaces selected groups with their contents (Ctrl+Shift+G). */
    ungroup() {
      if (editor.scene?.kind !== "canvas") return;
      const ids = topLevel(doc.project, doc.selection).filter((id) => {
        const n = findNode(doc.project, id);
        return n && isGroup(n);
      });
      if (!ids.length) return;
      let freed: string[] = [];
      doc.mutate("Ungroup", (d) => void (freed = ungroupNodes(d as Project, ids)));
      doc.select(freed);
    },
    /**
     * Turns attachments back into plain groups (Alt+Shift+A): the selected
     * attached groups, or else the nearest attachment holding the selection.
     */
    detach() {
      if (editor.scene?.kind !== "canvas") return;
      const parents = parentMap(doc.project);
      const ids = new Set<string>();
      for (const id of topLevel(doc.project, doc.selection)) {
        const node = findNode(doc.project, id);
        if (node && isGroup(node) && node.attached) ids.add(id);
      }
      if (!ids.size) {
        for (const id of doc.selection) {
          for (let p = parents.get(id); p; p = parents.get(p)) {
            const node = findNode(doc.project, p);
            if (node && isGroup(node) && node.attached) {
              ids.add(p);
              break;
            }
          }
        }
      }
      if (!ids.size) return;
      doc.mutate("Detach", (d) => {
        for (const id of ids) {
          const node = findNode(d as Project, id);
          if (node?.kind === "group") node.attached = false;
        }
      });
    },
    /** Marks a group as an attachment (placed on mats as one unit) or not. */
    setAttached(id: string, attached: boolean) {
      doc.mutate(attached ? "Attach" : "Detach", (d) => {
        const node = findNode(d as Project, id);
        if (node?.kind === "group") node.attached = attached;
      });
    },
  };
}
