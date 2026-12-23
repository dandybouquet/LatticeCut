import { defineStore } from "pinia";
import { computed, ref, shallowRef, watch } from "vue";
import type { Scene } from "../canvas/scene";
import type { CutSettings } from "../generated/CutSettings";
import type { MaterialPreset } from "../generated/MaterialPreset";
import type { PrintOffsets } from "../generated/PrintOffsets";
import {
  type AutoPlaceOptions,
  DEFAULT_AUTO_PLACE_OPTIONS,
  DEFAULT_PACK_OPTIONS,
  type PackSelectionOptions,
} from "../model/autoplace";
import { type ClipInstance, type ClipMat, DEFAULT_CUT_SETTINGS } from "../model/layout";
import type { ClipNode } from "../model/view";

const STORAGE_KEY = "latticecut.editor";

export type ViewId = "canvas" | "layout" | "print" | "cut";

/** A material preset with its key in the library. */
export interface MaterialEntry extends MaterialPreset {
  key: string;
}

/**
 * The preset `id` names: a key, or (for settings and projects from before
 * keys) a name, exactly or followed by " - " or " (", as Rust's
 * `MaterialLibrary::get` resolves it.
 */
export function findMaterial(materials: MaterialEntry[], id: string): MaterialEntry | undefined {
  const name = id.trim().toLowerCase();
  return (
    materials.find((m) => m.key === id) ??
    materials.find((m) => m.name.toLowerCase() === name) ??
    materials.find((m) => {
      const rest = m.name.toLowerCase().slice(name.length);
      return m.name.toLowerCase().startsWith(name) && (rest.startsWith(" - ") || rest.startsWith(" ("));
    })
  );
}
export const VIEW_ORDER: ViewId[] = ["canvas", "layout", "print", "cut"];

/** What a view shows; each view remembers its own. */
export interface ViewDisplay {
  /** The grid (over the mat or page outside the canvas view). */
  grid: boolean;
  /** Rulers: along the window edges on the canvas, around the mat or page elsewhere. */
  rulers: boolean;
  /** Outlines only, without fills or pictures. */
  wireframe: boolean;
  /** Fill vector shapes; pictures show either way. */
  fill: boolean;
}

const DEFAULT_DISPLAY: Record<ViewId, ViewDisplay> = {
  canvas: { grid: true, rulers: true, wireframe: false, fill: true },
  layout: { grid: true, rulers: true, wireframe: false, fill: true },
  print: { grid: false, rulers: true, wireframe: false, fill: true },
  cut: { grid: true, rulers: true, wireframe: false, fill: true },
};

/** Zoom controls of the visible canvas stage. */
export interface StageControls {
  fit(): void;
  zoomBy(factor: number): void;
}

interface Persisted {
  display: Partial<Record<ViewId, Partial<ViewDisplay>>>;
  snapGrid: boolean;
  snapObjects: boolean;
  gridSize: number;
  showBack: boolean;
  lockRatio: boolean;
  autoPlace: AutoPlaceOptions;
  pack: PackSelectionOptions;
}

/** A right-click menu entry; `null` draws a separator. */
export type MenuEntry = {
  label: string;
  shortcut?: string;
  disabled?: boolean;
  checked?: boolean;
  run: () => void;
  /** Entries of a submenu, opened from this entry instead of running it. */
  submenu?: MenuEntry[];
} | null;

/** Settings from before each view had its own display settings. */
interface Legacy {
  showGrid?: boolean;
  showRulers?: boolean;
  wireframe?: boolean;
  showFill?: boolean;
}

function restore(): Partial<Persisted> & Legacy {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}") as Partial<Persisted> & Legacy;
  } catch {
    return {};
  }
}

/** Each view's display settings: saved, else from older shared settings, else defaults. */
function restoreDisplay(saved: Partial<Persisted> & Legacy): Record<ViewId, ViewDisplay> {
  const out = {} as Record<ViewId, ViewDisplay>;
  for (const id of VIEW_ORDER) {
    const legacy: Partial<ViewDisplay> =
      id === "canvas"
        ? { grid: saved.showGrid, rulers: saved.showRulers, wireframe: saved.wireframe, fill: saved.showFill }
        : id === "layout"
          ? { grid: saved.showGrid, rulers: saved.showRulers }
          : {};
    const defined = (o: Partial<ViewDisplay> = {}) =>
      Object.fromEntries(Object.entries(o).filter(([, v]) => typeof v === "boolean"));
    out[id] = { ...DEFAULT_DISPLAY[id], ...defined(legacy), ...defined(saved.display?.[id]) };
  }
  return out;
}

/** Editor preferences (kept per machine in local storage) and UI state. */
export const useEditor = defineStore("editor", () => {
  const saved = restore();
  /** Display settings of every view. */
  const display = ref(restoreDisplay(saved));
  /** The visible main view. */
  const activeView = ref<ViewId>("canvas");
  /** A display setting of the visible view, readable and writable. */
  const shown = (key: keyof ViewDisplay) =>
    computed({
      get: () => display.value[activeView.value][key],
      set: (v: boolean) => void (display.value[activeView.value][key] = v),
    });
  const showGrid = shown("grid");
  const snapGrid = ref(saved.snapGrid ?? true);
  const snapObjects = ref(saved.snapObjects ?? true);
  /** Grid spacing in inches. */
  const gridSize = ref(saved.gridSize ?? 0.25);
  /** Draw outlines only, without fills or images (visible view). */
  const wireframe = shown("wireframe");
  /** Fill vector shapes; images show either way (visible view). */
  const showFill = shown("fill");
  /** Layout view: also show the back of the paper, mirrored. */
  const showBack = ref(saved.showBack ?? false);
  /** Rulers (visible view). */
  const showRulers = shown("rulers");
  /** Resizing keeps the width-to-height ratio. */
  const lockRatio = ref(saved.lockRatio ?? true);
  /** Last Auto Place settings. */
  const autoPlace = ref<AutoPlaceOptions>({ ...DEFAULT_AUTO_PLACE_OPTIONS, ...saved.autoPlace });
  /** Last Pack settings. */
  const pack = ref<PackSelectionOptions>({ ...DEFAULT_PACK_OPTIONS, ...saved.pack });
  /** Open modal dialog, if any. The welcome splash shows at startup. */
  const dialog = ref<"preferences" | "properties" | "splash" | "docs" | null>("splash");
  /** Hierarchy row being renamed in place, if any. */
  const renaming = ref<string | null>(null);
  /**
   * Node hovered in the hierarchy while Alt is held: the canvas draws every
   * piece outside it faded, so it stands out. Null when not previewing.
   */
  const peekId = ref<string | null>(null);
  /**
   * Item under the pointer on a stage while Alt is held, so the lists can
   * show it as hovered. Null when Alt is up or nothing is under the pointer.
   */
  const stageHoverId = ref<string | null>(null);
  /**
   * The latest request to find items in the view's lists (canvas nodes, or
   * layout instances): the lists open their folders and scroll to them.
   * A new object each time, so revealing the same items again still acts.
   */
  const revealRequest = shallowRef<{ ids: string[] } | null>(null);
  /** Asks the visible view's lists to show `ids` (see {@link revealRequest}). */
  function reveal(ids: string[]) {
    if (ids.length) revealRequest.value = { ids };
  }
  /** The open right-click menu, at screen coordinates. */
  const contextMenu = shallowRef<{ x: number; y: number; entries: MenuEntry[] } | null>(null);
  /** Zoom controls of the visible stage, if any. */
  const stage = shallowRef<StageControls | null>(null);
  /** What the toolbar and shortcuts act on; set by the visible view. */
  const scene = shallowRef<Scene | null>(null);
  /** Default cut settings from the app settings (`settings.toml`). */
  const appCutSettings = ref<CutSettings>({ ...DEFAULT_CUT_SETTINGS });
  /** Printed-page offsets from the app settings, as seen from the front. */
  const printOffsets = ref<PrintOffsets>({ front: { x: 0, y: 0 }, back: { x: 0, y: 0 } });
  /** Material presets from the app config (bundled defaults in the browser). */
  const materials = shallowRef<MaterialEntry[]>([]);
  /**
   * Canvas and layout copy (Ctrl+C) into separate clipboards: canvas nodes
   * paste only on the canvas, layout instances only onto mats (of any layout).
   */
  const canvasClipboard = shallowRef<ClipNode[]>([]);
  const layoutClipboard = shallowRef<ClipInstance[]>([]);
  /** Copied mats (with their placements); they paste into any layout. */
  const matClipboard = shallowRef<ClipMat[]>([]);
  /**
   * The layout view's mat list has the user's attention (a mat was clicked
   * there): copy, cut, paste, duplicate, delete and rename act on the
   * current mat instead of placed pieces.
   */
  const matFocus = ref(false);
  /**
   * Group expand/collapse state, kept here so it survives switching views.
   * Canvas tree: open groups, and every group it has seen (new groups open
   * to two levels). Layout pieces list: folders the user closed.
   */
  const canvasExpanded = ref(new Set<string>());
  const canvasSeen = new Set<string>();
  const layoutCollapsed = ref(new Set<string>());

  watch(
    [display, snapGrid, snapObjects, gridSize, showBack, lockRatio, autoPlace, pack],
    () => {
      try {
        const value: Persisted = {
          display: display.value,
          snapGrid: snapGrid.value,
          snapObjects: snapObjects.value,
          gridSize: gridSize.value,
          showBack: showBack.value,
          lockRatio: lockRatio.value,
          autoPlace: autoPlace.value,
          pack: pack.value,
        };
        localStorage.setItem(STORAGE_KEY, JSON.stringify(value));
      } catch {
        // Storage unavailable: preferences just don't persist.
      }
    },
    { deep: true },
  );

  /** Switches to the next (or previous) main view. */
  function cycleView(step: number) {
    const i = VIEW_ORDER.indexOf(activeView.value);
    activeView.value = VIEW_ORDER[(i + step + VIEW_ORDER.length) % VIEW_ORDER.length];
  }

  /** Opens a right-click menu at the mouse. */
  function openMenu(e: MouseEvent, entries: MenuEntry[]) {
    e.preventDefault();
    e.stopPropagation();
    contextMenu.value = { x: e.clientX, y: e.clientY, entries };
  }

  return {
    display,
    showGrid,
    snapGrid,
    snapObjects,
    gridSize,
    wireframe,
    showFill,
    showBack,
    showRulers,
    lockRatio,
    autoPlace,
    pack,
    renaming,
    peekId,
    stageHoverId,
    revealRequest,
    reveal,
    contextMenu,
    openMenu,
    activeView,
    dialog,
    stage,
    scene,
    appCutSettings,
    printOffsets,
    materials,
    canvasClipboard,
    layoutClipboard,
    matClipboard,
    matFocus,
    canvasExpanded,
    canvasSeen,
    layoutCollapsed,
    cycleView,
  };
});
