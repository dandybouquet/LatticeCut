import { isLinkedImage, reloadLinkedImages } from "../bridge";
import { findNode, isGroup, pieces, topLevel } from "../model/tree";
import { useDocument } from "../stores/document";
import { type MenuEntry, useEditor, type ViewId } from "../stores/editor";
import { useActions } from "./actions";

/** An editor command, run from the menu bar, the keyboard or a right-click menu. */
export interface Command {
  label: string;
  /** Key shown in menus and tooltips, e.g. `Ctrl+G`. */
  shortcut?: string;
  run: () => void;
  /** Whether it can run now (default: always). */
  enabled?: () => boolean;
  /** For toggles: whether it is on. */
  checked?: () => boolean;
}

/** A tooltip naming the shortcut, like "Show grid (G)". */
export function withKey(title: string, shortcut?: string): string {
  return shortcut ? `${title} (${shortcut})` : title;
}

/**
 * Every editor command by id. The ids match the native menu's item ids
 * (`desktop/src-tauri/src/menu.rs`), so menu clicks run them directly.
 */
export function useCommands() {
  const doc = useDocument();
  const editor = useEditor();
  const actions = useActions();

  const count = () => editor.scene?.selected.length ?? 0;
  const atLeast = (n: number) => () => count() >= n;
  const canvas = () => editor.scene?.kind === "canvas";
  /** Something to copy, cut, duplicate or delete: the selection, or the current mat. */
  const selectedOrMat = () => (actions.onMats() ? !!doc.activeMatId : count() >= 1);
  const flips = () => count() >= 1 && !!editor.scene?.canFlip;
  const view = (id: ViewId, label: string): Command => ({
    label,
    run: () => void (editor.activeView = id),
    checked: () => editor.activeView === id,
  });
  const toggle = (
    label: string,
    key: "showGrid" | "snapGrid" | "snapObjects" | "showRulers" | "wireframe" | "showFill" | "showBack" | "lockRatio",
    shortcut?: string,
  ): Command => ({
    label,
    shortcut,
    run: () => void (editor[key] = !editor[key]),
    checked: () => editor[key],
  });
  /** The one selected canvas node, if exactly one is selected. */
  const single = () => {
    if (!canvas()) return null;
    const ids = topLevel(doc.project, doc.selection);
    return ids.length === 1 ? findNode(doc.project, ids[0]) : null;
  };

  const commands: Record<string, Command> = {
    undo: { label: "Undo", shortcut: "Ctrl+Z", run: () => doc.undo() },
    redo: { label: "Redo", shortcut: "Ctrl+Y", run: () => doc.redo() },
    cut: { label: "Cut", shortcut: "Ctrl+X", run: () => actions.cut(), enabled: selectedOrMat },
    copy: { label: "Copy", shortcut: "Ctrl+C", run: () => actions.copy(), enabled: selectedOrMat },
    paste: {
      label: "Paste",
      shortcut: "Ctrl+V",
      run: () => actions.paste(),
      // Each view pastes only from its own clipboard; mats from theirs.
      enabled: () =>
        actions.onMats()
          ? editor.matClipboard.length > 0
          : canvas()
            ? editor.canvasClipboard.length > 0
            : editor.scene?.kind === "layout" && editor.layoutClipboard.length > 0,
    },
    duplicate: {
      label: "Duplicate",
      shortcut: "Ctrl+D",
      run: () => actions.duplicateSelection(),
      enabled: selectedOrMat,
    },
    delete: { label: "Delete", shortcut: "Del", run: () => actions.deleteSelection(), enabled: selectedOrMat },
    rename: {
      label: "Rename",
      shortcut: "F2",
      run: () => {
        if (actions.onMats()) {
          if (doc.activeMatId) editor.renaming = doc.activeMatId;
          return;
        }
        const node = single();
        if (!node) return;
        // Open its row first, so the name field shows even inside a closed group or scrolled away.
        editor.reveal([node.id]);
        editor.renaming = node.id;
      },
      enabled: () => (actions.onMats() ? !!doc.activeMatId : !!single()),
    },
    reveal: {
      label: "Reveal in Hierarchy",
      shortcut: "R",
      run: () => editor.reveal(canvas() ? topLevel(doc.project, doc.selection) : (editor.scene?.selected ?? [])),
      enabled: atLeast(1),
    },
    select_all: { label: "Select all", shortcut: "Ctrl+A", run: () => actions.selectAll() },
    deselect: { label: "Deselect", shortcut: "Esc", run: () => actions.clearSelection(), enabled: atLeast(1) },

    group: { label: "Group", shortcut: "Ctrl+G", run: () => actions.group(), enabled: () => canvas() && count() > 0 },
    ungroup: {
      label: "Ungroup",
      shortcut: "Ctrl+Shift+G",
      run: () => actions.ungroup(),
      enabled: () => canvas() && doc.selection.some((id) => isGroupId(id)),
    },
    attach: {
      label: "Attach",
      shortcut: "Alt+A",
      run: () => {
        const node = single();
        if (node?.kind === "group") actions.setAttached(node.id, !node.attached);
        else actions.group(true);
      },
      enabled: () => canvas() && count() > 0,
      checked: () => {
        const node = single();
        return node?.kind === "group" && node.attached;
      },
    },
    detach: {
      label: "Detach",
      shortcut: "Alt+Shift+A",
      run: () => actions.detach(),
      enabled: () => canvas() && count() > 0,
    },
    align_left: { label: "Align left", run: () => actions.align("left"), enabled: atLeast(2) },
    align_hcenter: { label: "Align centers horizontally", run: () => actions.align("hcenter"), enabled: atLeast(2) },
    align_right: { label: "Align right", run: () => actions.align("right"), enabled: atLeast(2) },
    align_top: { label: "Align top", run: () => actions.align("top"), enabled: atLeast(2) },
    align_vcenter: { label: "Align centers vertically", run: () => actions.align("vcenter"), enabled: atLeast(2) },
    align_bottom: { label: "Align bottom", run: () => actions.align("bottom"), enabled: atLeast(2) },
    distribute_x: { label: "Distribute horizontally", run: () => actions.distribute("x"), enabled: atLeast(3) },
    distribute_y: { label: "Distribute vertically", run: () => actions.distribute("y"), enabled: atLeast(3) },
    flip_h: { label: "Flip horizontally", shortcut: "H", run: () => actions.flip("horizontal"), enabled: flips },
    flip_v: { label: "Flip vertically", shortcut: "V", run: () => actions.flip("vertical"), enabled: flips },
    rotate_ccw: {
      label: "Rotate 90° counter-clockwise",
      shortcut: "Ctrl+[",
      run: () => actions.rotate(-90),
      enabled: atLeast(1),
    },
    rotate_cw: {
      label: "Rotate 90° clockwise",
      shortcut: "Ctrl+]",
      run: () => actions.rotate(90),
      enabled: atLeast(1),
    },
    lock_ratio: toggle("Keep proportions", "lockRatio", "L"),

    view_canvas: view("canvas", "Canvas"),
    view_layout: view("layout", "Layout"),
    view_print: view("print", "Print"),
    view_cut: view("cut", "Cut"),
    view_next: { label: "Next view", shortcut: "Ctrl+Tab", run: () => editor.cycleView(1) },
    zoom_in: {
      label: "Zoom in",
      shortcut: "Ctrl+=",
      run: () => editor.stage?.zoomBy(1.25),
      enabled: () => !!editor.stage,
    },
    zoom_out: {
      label: "Zoom out",
      shortcut: "Ctrl+-",
      run: () => editor.stage?.zoomBy(1 / 1.25),
      enabled: () => !!editor.stage,
    },
    fit: { label: "Fit to view", shortcut: "Home", run: () => editor.stage?.fit(), enabled: () => !!editor.stage },
    toggle_grid: toggle("Show grid", "showGrid", "G"),
    toggle_snap_grid: toggle("Snap to grid", "snapGrid"),
    toggle_snap_objects: toggle("Snap to objects", "snapObjects"),
    toggle_rulers: toggle("Show rulers", "showRulers", "Ctrl+R"),
    toggle_wireframe: toggle("Wireframe: draw outlines only", "wireframe", "W"),
    // Wireframe already hides fills.
    toggle_fill: { ...toggle("Show fill", "showFill", "F"), enabled: () => !editor.wireframe },
    toggle_back: toggle("Show the back of the paper", "showBack", "B"),
    reload_images: {
      label: "Reload linked images",
      shortcut: "Alt+R",
      run: reloadLinkedImages,
      enabled: () => pieces(doc.project.nodes).some((p) => p.image && isLinkedImage(p.image.href)),
    },

    docs: { label: "Documentation", shortcut: "F1", run: () => void (editor.dialog = "docs") },
    welcome: { label: "Welcome screen", shortcut: "F5", run: () => void (editor.dialog = "splash") },
    preferences: { label: "Preferences", shortcut: "Ctrl+,", run: () => void (editor.dialog = "preferences") },
    properties: { label: "Properties", shortcut: "F4", run: () => void (editor.dialog = "properties") },
  };

  function isGroupId(id: string): boolean {
    const n = findNode(doc.project, id);
    return !!n && isGroup(n);
  }

  /** Runs a command by id if it exists and can run; returns whether it existed. */
  function run(id: string): boolean {
    const c = commands[id];
    if (!c) return false;
    if (c.enabled?.() ?? true) c.run();
    return true;
  }

  /** Right-click menu entries for command ids; `"-"` is a separator. */
  function entries(ids: string[]): MenuEntry[] {
    return ids.map((id) => {
      if (id === "-") return null;
      const c = commands[id];
      return {
        label: c.label,
        shortcut: c.shortcut,
        disabled: !(c.enabled?.() ?? true),
        checked: c.checked?.(),
        run: c.run,
      };
    });
  }

  return { commands, run, entries };
}
