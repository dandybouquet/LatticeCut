<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { imageSrc } from "../bridge";
import type { Project } from "../generated/Project";
import { type Bounds, center, fromCorners, height, union, width } from "../geometry/bounds";
import { type Matrix, multiply, rotation, scaling, toSvg, translation, type Vec } from "../geometry/matrix";
import { backArtFlip, isPrint, outlineClipId, printsOn, type Side } from "../model/print";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import { selectionBounds } from "./ops";
import type { Scene } from "./scene";
import { type SnapGuide, snapMove } from "./snapping";

const props = defineProps<{
  scene: Scene;
  /** Area to show when fitting the view (e.g. a mat and its border), in inches. */
  frame?: Bounds | null;
  /** Limits the grid to this area (e.g. the mat); also snapped to. Whole view when omitted. */
  gridArea?: Bounds | null;
  /** Limits moves so the selection stays inside this area. */
  clamp?: Bounds | null;
  /** Fill the filled shapes (fill only, no outline); outlines only when false. */
  filled?: boolean;
  /** Leave out pictures (wireframe). */
  hideImages?: boolean;
  /**
   * Which side of the paper is shown. Print images show only on the sides
   * they print on; the back is drawn mirrored about the paper's center line.
   */
  side?: Side;
  /** Paper width, the mirror line for the back side. */
  paperWidth?: number;
  /** Rulers along the top and left edges. */
  rulers?: boolean;
  /** Opacity of fills, except printed ones (default 1). */
  fillOpacity?: number;
  /** Opacity of pictures and of fills printed on the side shown (default 1). */
  printOpacity?: number;
  /** Look only: dragging pans, and nothing can be selected or moved. */
  readonly?: boolean;
  /** The grid is on white paper: light lines in either theme. */
  paperGrid?: boolean;
  /** Items to bring out: every other item is drawn faded. Nothing is faded when null. */
  focusItems?: Set<string> | null;
}>();

const emit = defineEmits<{
  /** Right-click; `hit` is whether it was on an item (now selected). */
  menu: [e: MouseEvent, hit: boolean];
}>();

const doc = useDocument();
const editor = useEditor();

const host = ref<HTMLDivElement>();
const size = ref({ width: 800, height: 600 });
/** Screen pixels per inch. */
const zoom = ref(60);
/** Screen position of the world origin. */
const pan = ref({ x: 40, y: 40 });
const cursor = ref<Vec | null>(null);
const marquee = ref<Bounds | null>(null);
const guides = ref<SnapGuide[]>([]);
const spaceDown = ref(false);
/** Selectable item under the pointer, and whether Alt is held: together they set `editor.stageHoverId`. */
const hoverItem = ref<string | null>(null);
const altDown = ref(false);
const altHover = computed(() => (altDown.value && !props.readonly ? hoverItem.value : null));
// Only on change, so another stage left idle doesn't clear this one's.
watch(altHover, (id) => {
  editor.stageHoverId = id;
});

const HANDLE = 8;
const MIN_ZOOM = 5;
const MAX_ZOOM = 3000;
const DRAG_THRESHOLD = 3;
/** Opacity of symmetric copies, so they read as following their piece. */
const GHOST_OPACITY = 0.5;
/** Opacity of items outside `focusItems`. */
const UNFOCUSED_OPACITY = 0.5;

/** Shapes bottom-most first: the first shape in the hierarchy draws on top. */
const renderPieces = computed(() =>
  [...props.scene.shapes].reverse().map((s) => ({
    id: s.key,
    itemId: s.itemId,
    path: s.path,
    color: s.color,
    filled: s.filled,
    image: s.image && (!props.side || !isPrint(s.action) || printsOn(s.action, props.side)) ? s.image : null,
    action: s.action,
    /** A print piece shown on a side it prints on: drawn filled, like the print. */
    printed: !!props.side && printsOn(s.action, props.side),
    /** Drawn as a fill in the piece color, without an outline. */
    showFill: s.filled && (!!props.filled || (!!props.side && printsOn(s.action, props.side) && !props.hideImages)),
    transform: toSvg(s.matrix),
    imageTransform:
      props.side === "back"
        ? toSvg(multiply(backArtFlip(s.action, props.scene.bounds(s.itemId)), s.matrix))
        : toSvg(s.matrix),
    selected: s.selected,
    ghost: !!s.ghost,
    /** Opacity factor: symmetric copies and items outside the focus are faded. */
    fade: (s.ghost ? GHOST_OPACITY : 1) * (props.focusItems && !props.focusItems.has(s.itemId) ? UNFOCUSED_OPACITY : 1),
  })),
);

/** Mirror line (x = mirror / 2) when showing the back, else null. */
const mirror = computed(() => (props.side === "back" ? (props.paperWidth ?? 0) : null));
/** World x to view x (and back): mirrored on the back side. */
const mx = (x: number) => (mirror.value === null ? x : mirror.value - x);

/** Distinct item ids, in drawing order. */
const items = computed(() => [...new Set(props.scene.shapes.map((s) => s.itemId))]);
const selBounds = computed(() => selectionBounds(props.scene.bounds, props.scene.selected));

function toScreen(p: Vec): Vec {
  return { x: mx(p.x) * zoom.value + pan.value.x, y: p.y * zoom.value + pan.value.y };
}

function toWorld(e: { clientX: number; clientY: number }): Vec {
  const r = host.value!.getBoundingClientRect();
  return { x: mx((e.clientX - r.left - pan.value.x) / zoom.value), y: (e.clientY - r.top - pan.value.y) / zoom.value };
}

const selRect = computed(() => {
  const b = selBounds.value;
  if (!b || props.readonly) return null;
  const a = toScreen({ x: b.minX, y: b.minY });
  const z = toScreen({ x: b.maxX, y: b.maxY });
  return { x: Math.min(a.x, z.x), y: a.y, width: Math.abs(z.x - a.x), height: z.y - a.y };
});

type HandleId = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
const handles = computed(() => {
  const r = selRect.value;
  if (!r) return [];
  const xs = { w: r.x, c: r.x + r.width / 2, e: r.x + r.width };
  const ys = { n: r.y, c: r.y + r.height / 2, s: r.y + r.height };
  const list: { id: HandleId; x: number; y: number; cursor: string }[] = [
    { id: "nw", x: xs.w, y: ys.n, cursor: "nwse-resize" },
    { id: "n", x: xs.c, y: ys.n, cursor: "ns-resize" },
    { id: "ne", x: xs.e, y: ys.n, cursor: "nesw-resize" },
    { id: "e", x: xs.e, y: ys.c, cursor: "ew-resize" },
    { id: "se", x: xs.e, y: ys.s, cursor: "nwse-resize" },
    { id: "s", x: xs.c, y: ys.s, cursor: "ns-resize" },
    { id: "sw", x: xs.w, y: ys.s, cursor: "nesw-resize" },
    { id: "w", x: xs.w, y: ys.c, cursor: "ew-resize" },
  ];
  if (!props.scene.canScale) return [];
  // Hide edge handles when the box is too small to grab them separately.
  return list.filter((h) => h.id.length === 2 || (h.id === "n" || h.id === "s" ? r.width > 30 : r.height > 30));
});

const rotateHandle = computed(() => {
  const r = selRect.value;
  return r ? { x: r.x + r.width / 2, y: r.y - 24 } : null;
});

/** Grid lines covering the visible area, as path data in inches. */
const grid = computed(() => {
  if (!editor.showGrid) return null;
  let x0 = Math.min(mx(-pan.value.x / zoom.value), mx((size.value.width - pan.value.x) / zoom.value));
  let y0 = -pan.value.y / zoom.value;
  let x1 = Math.max(mx(-pan.value.x / zoom.value), mx((size.value.width - pan.value.x) / zoom.value));
  let y1 = (size.value.height - pan.value.y) / zoom.value;
  const area = props.gridArea;
  if (area) {
    x0 = Math.max(x0, area.minX);
    y0 = Math.max(y0, area.minY);
    x1 = Math.min(x1, area.maxX);
    y1 = Math.min(y1, area.maxY);
    if (x0 >= x1 || y0 >= y1) return null;
  }
  let step = editor.gridSize;
  while (step * zoom.value < 8) step *= 2;
  const lines = (major: boolean) => {
    const s = major ? Math.max(1, step) : step;
    let d = "";
    // Small epsilon so lines on the area edges are kept.
    for (let x = Math.ceil(x0 / s - 1e-9) * s; x <= x1 + 1e-9; x += s) d += `M${x} ${y0}V${y1}`;
    for (let y = Math.ceil(y0 / s - 1e-9) * s; y <= y1 + 1e-9; y += s) d += `M${x0} ${y}H${x1}`;
    return d;
  };
  return { minor: step < 1 ? lines(false) : "", major: lines(true) };
});

// ---- Interaction -------------------------------------------------------

interface Drag {
  mode: "pan" | "marquee" | "move" | "scale" | "rotate";
  pointerId: number;
  start: Vec;
  startScreen: Vec;
  ids: string[];
  apply: (draft: Project, ids: string[], delta: Matrix) => void;
  baseBounds: Bounds | null;
  handle?: HandleId;
  started: boolean;
  delta: Matrix;
  additive: boolean;
  /** Item clicked while already selected: a click without a drag steps into its group. */
  clickedSelected?: string;
}
const drag = shallowRef<Drag | null>(null);

function snapTargets(ids: string[]): Bounds[] {
  if (!editor.snapObjects) return [];
  // Everything not part of the selection being moved.
  const moving = new Set([...ids, ...props.scene.shapes.filter((s) => s.selected).map((s) => s.itemId)]);
  const out: Bounds[] = [];
  for (const id of items.value) {
    const b = moving.has(id) ? null : props.scene.bounds(id);
    if (b) out.push(b);
  }
  const edges = props.gridArea ?? props.frame;
  if (edges) out.push(edges);
  return out;
}

function clampMove(b: Bounds, dx: number, dy: number): [number, number] {
  const c = props.clamp;
  if (!c) return [dx, dy];
  const fit = (lo: number, hi: number, min: number, max: number, d: number) =>
    hi - lo > max - min ? min - lo : Math.min(Math.max(d, min - lo), max - hi);
  return [fit(b.minX, b.maxX, c.minX, c.maxX, dx), fit(b.minY, b.maxY, c.minY, c.maxY, dy)];
}

function onPointerDown(e: PointerEvent) {
  const target = e.target as Element;
  // The stage takes keyboard edits from whatever had focus (a field commits its change on blur).
  if (document.activeElement instanceof HTMLElement && document.activeElement !== document.body) {
    document.activeElement.blur();
  }
  (e.currentTarget as Element).setPointerCapture(e.pointerId);
  const start = toWorld(e);
  const base: Drag = {
    mode: "marquee",
    pointerId: e.pointerId,
    start,
    startScreen: { x: e.clientX, y: e.clientY },
    ids: [],
    apply: props.scene.transformer(),
    baseBounds: null,
    started: false,
    delta: [1, 0, 0, 1, 0, 0],
    additive: e.shiftKey || e.ctrlKey,
  };

  if (e.button === 1 || (e.button === 0 && (spaceDown.value || props.readonly))) {
    drag.value = { ...base, mode: "pan" };
    return;
  }
  if (e.button !== 0) return;

  const handle = target.closest("[data-handle]")?.getAttribute("data-handle");
  if (handle) {
    drag.value = {
      ...base,
      mode: handle === "rotate" ? "rotate" : "scale",
      handle: handle as HandleId,
      ids: props.scene.selected,
      baseBounds: selBounds.value,
    };
    return;
  }

  const itemId = target.closest("[data-item-id]")?.getAttribute("data-item-id");
  if (itemId) {
    const scene = props.scene;
    const wasSelected = scene.shapes.some((s) => s.itemId === itemId && s.selected);
    // The scene prop updates on the next render, so the click says what to move.
    const ids = scene.click(itemId, base.additive);
    // A toggle click doesn't start a move.
    if (base.additive) return;
    drag.value = {
      ...base,
      mode: "move",
      ids,
      baseBounds: selectionBounds(scene.bounds, ids),
      clickedSelected: wasSelected ? itemId : undefined,
    };
    return;
  }

  if (!base.additive) props.scene.clear();
  drag.value = base;
}

/** Right-clicking an unselected item selects it first, so the menu acts on it. */
function onContextMenu(e: MouseEvent) {
  if (props.readonly) {
    emit("menu", e, false);
    return;
  }
  const itemId = (e.target as Element).closest("[data-item-id]")?.getAttribute("data-item-id");
  if (itemId && !props.scene.shapes.some((s) => s.itemId === itemId && s.selected)) props.scene.click(itemId, false);
  emit("menu", e, !!itemId || props.scene.selected.length > 0);
}

function onPointerMove(e: PointerEvent) {
  const p = toWorld(e);
  cursor.value = p;
  hoverItem.value = (e.target as Element).closest("[data-item-id]")?.getAttribute("data-item-id") ?? null;
  altDown.value = e.altKey;
  const d = drag.value;
  if (!d || e.pointerId !== d.pointerId) return;

  if (d.mode === "pan") {
    pan.value = { x: pan.value.x + e.movementX, y: pan.value.y + e.movementY };
    return;
  }
  if (!d.started) {
    if (Math.hypot(e.clientX - d.startScreen.x, e.clientY - d.startScreen.y) < DRAG_THRESHOLD) return;
    d.started = true;
    if (d.mode !== "marquee") doc.beginGesture();
  }
  if (d.mode === "marquee") {
    marquee.value = fromCorners(d.start, p);
    return;
  }

  const b = d.baseBounds;
  if (!b) return;
  let delta: Matrix = [1, 0, 0, 1, 0, 0];
  guides.value = [];
  if (d.mode === "move") {
    let dx = p.x - d.start.x;
    let dy = p.y - d.start.y;
    if (!e.altKey && (editor.snapGrid || editor.snapObjects)) {
      const snapped = snapMove(b, dx, dy, {
        grid: editor.snapGrid ? editor.gridSize : null,
        objects: snapTargets(d.ids),
        threshold: 8 / zoom.value,
      });
      dx = snapped.dx;
      dy = snapped.dy;
      guides.value = snapped.guides;
    }
    [dx, dy] = clampMove(b, dx, dy);
    delta = translation(dx, dy);
  } else if (d.mode === "scale" && d.handle) {
    const h = d.handle;
    const ax = h.includes("w") ? b.maxX : h.includes("e") ? b.minX : center(b).x;
    const ay = h.includes("n") ? b.maxY : h.includes("s") ? b.minY : center(b).y;
    const w = width(b) || 1e-9;
    const hgt = height(b) || 1e-9;
    let sx = h.includes("e") || h.includes("w") ? Math.abs(p.x - ax) / w : 1;
    let sy = h.includes("n") || h.includes("s") ? Math.abs(p.y - ay) / hgt : 1;
    if (h.length === 2 && !e.shiftKey) sx = sy = Math.max(sx, sy);
    sx = Math.max(sx, 0.01);
    sy = Math.max(sy, 0.01);
    delta = scaling(sx, sy, { x: ax, y: ay });
  } else if (d.mode === "rotate") {
    const c = center(b);
    let angle = ((Math.atan2(p.y - c.y, p.x - c.x) - Math.atan2(d.start.y - c.y, d.start.x - c.x)) * 180) / Math.PI;
    if (e.shiftKey) angle = Math.round(angle / 15) * 15;
    delta = rotation(angle, c);
  }
  d.delta = delta;
  doc.updateGesture((draft) => d.apply(draft as Project, d.ids, delta));
}

const LABELS = { move: "Move", scale: "Resize", rotate: "Rotate" } as const;

function onPointerUp(e: PointerEvent) {
  const d = drag.value;
  if (!d || e.pointerId !== d.pointerId) return;
  drag.value = null;
  guides.value = [];
  if (d.mode === "marquee") {
    const box = marquee.value;
    marquee.value = null;
    if (!box) return;
    props.scene.selectRect(box, d.additive);
    return;
  }
  if (d.mode === "move" && !d.started && d.clickedSelected) {
    props.scene.clickSelected?.(d.clickedSelected);
    return;
  }
  if (d.mode !== "pan" && d.started) {
    const { apply, ids, delta } = d;
    doc.endGesture(LABELS[d.mode], (draft) => apply(draft as Project, ids, delta));
  }
}

function onPointerCancel(e: PointerEvent) {
  if (drag.value?.pointerId !== e.pointerId) return;
  if (drag.value.started) doc.cancelGesture();
  drag.value = null;
  marquee.value = null;
  guides.value = [];
}

function onWheel(e: WheelEvent) {
  const r = host.value!.getBoundingClientRect();
  const sx = e.clientX - r.left;
  const sy = e.clientY - r.top;
  if (!e.ctrlKey && e.shiftKey) {
    pan.value = { x: pan.value.x - e.deltaY, y: pan.value.y };
    return;
  }
  const world = { x: (sx - pan.value.x) / zoom.value, y: (sy - pan.value.y) / zoom.value };
  const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom.value * Math.exp(-e.deltaY * 0.0015)));
  zoom.value = next;
  pan.value = { x: sx - world.x * next, y: sy - world.y * next };
}

/** Zooms and pans so the content (or frame) fills the view. */
function fit() {
  const b = union([props.frame ?? null, ...items.value.map((id) => props.scene.bounds(id))]);
  if (!b) {
    zoom.value = 60;
    pan.value = { x: 40, y: 40 };
    return;
  }
  const margin = 40;
  const z = Math.min(
    (size.value.width - 2 * margin) / Math.max(width(b), 0.1),
    (size.value.height - 2 * margin) / Math.max(height(b), 0.1),
  );
  zoom.value = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));
  const c = center(b);
  pan.value = { x: size.value.width / 2 - mx(c.x) * zoom.value, y: size.value.height / 2 - c.y * zoom.value };
}

function zoomBy(factor: number) {
  const c = { x: size.value.width / 2, y: size.value.height / 2 };
  const world = { x: (c.x - pan.value.x) / zoom.value, y: (c.y - pan.value.y) / zoom.value };
  zoom.value = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom.value * factor));
  pan.value = { x: c.x - world.x * zoom.value, y: c.y - world.y * zoom.value };
}

defineExpose({ fit, zoomBy, zoom, toWorld });

function onKey(e: KeyboardEvent) {
  if (e.key === "Alt") {
    altDown.value = e.type === "keydown";
    // Keep a lone Alt tap from moving focus to the window menu while pointing at an item.
    if (hoverItem.value) e.preventDefault();
  }
  if (e.code === "Space" && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) {
    spaceDown.value = e.type === "keydown";
  }
}

function onBlur() {
  altDown.value = false;
}

let observer: ResizeObserver | undefined;
onMounted(() => {
  observer = new ResizeObserver(([entry]) => {
    const next = { width: entry.contentRect.width, height: entry.contentRect.height };
    // Keep what was in the middle of the view in the middle.
    pan.value = {
      x: pan.value.x + (next.width - size.value.width) / 2,
      y: pan.value.y + (next.height - size.value.height) / 2,
    };
    size.value = next;
  });
  observer.observe(host.value!);
  const r = host.value!.getBoundingClientRect();
  size.value = { width: r.width, height: r.height };
  window.addEventListener("keydown", onKey);
  window.addEventListener("keyup", onKey);
  window.addEventListener("blur", onBlur);
  fit();
});
onBeforeUnmount(() => {
  observer?.disconnect();
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("keyup", onKey);
  window.removeEventListener("blur", onBlur);
  if (altHover.value) editor.stageHoverId = null;
});

// Re-fit when a project is opened.
watch(
  () => doc.loads,
  () => requestAnimationFrame(fit),
);

/** Ruler thickness in pixels. */
const RULER = 18;
/** Labelled ruler steps in inches; the smallest at least this many pixels apart is used. */
const RULER_STEPS = [0.125, 0.25, 0.5, 1, 2, 5, 10, 20, 50, 100];
const RULER_MIN_GAP = 56;

/** Ruler tick marks (one path per ruler) and labels, in screen pixels. */
const ruler = computed(() => {
  if (!props.rulers) return null;
  const z = zoom.value;
  const major = RULER_STEPS.find((s) => s * z >= RULER_MIN_GAP) ?? RULER_STEPS.at(-1)!;
  const minor = (major * z) / 8 >= 5 ? major / 8 : (major * z) / 4 >= 5 ? major / 4 : major / 2;
  const fmt = (v: number) => String(Number(v.toFixed(3)));
  const axis = (screenLen: number, toPx: (v: number) => number, fromPx: (px: number) => number) => {
    const [lo, hi] = [fromPx(0), fromPx(screenLen)].sort((a, b) => a - b);
    const ticks: { px: number; len: number }[] = [];
    const labels: { px: number; text: string }[] = [];
    for (let i = Math.ceil(lo / minor); i <= Math.floor(hi / minor); i++) {
      const v = i * minor;
      const px = toPx(v);
      const steps = v / major;
      const isMajor = Math.abs(steps - Math.round(steps)) < 1e-6;
      const isHalf = !isMajor && Math.abs(steps * 2 - Math.round(steps * 2)) < 1e-6;
      ticks.push({ px, len: isMajor ? RULER : isHalf ? RULER * 0.5 : RULER * 0.3 });
      if (isMajor) labels.push({ px, text: fmt(v) });
    }
    return { ticks, labels };
  };
  const x = axis(
    size.value.width,
    (v) => toScreen({ x: v, y: 0 }).x,
    (px) => mx((px - pan.value.x) / z),
  );
  const y = axis(
    size.value.height,
    (v) => v * z + pan.value.y,
    (px) => (px - pan.value.y) / z,
  );
  return {
    top: x.ticks.map((t) => `M${t.px.toFixed(1)} ${RULER} v${-t.len}`).join(""),
    left: y.ticks.map((t) => `M${RULER} ${t.px.toFixed(1)} h${-t.len}`).join(""),
    topLabels: x.labels.filter((l) => l.px > RULER),
    leftLabels: y.labels.filter((l) => l.px > RULER),
  };
});
const cursorScreen = computed(() => (cursor.value ? toScreen(cursor.value) : null));

const dash = (action: string) =>
  action === "score"
    ? "6 4"
    : action === "guide" || action === "none" || action.startsWith("print")
      ? "2 4"
      : undefined;
// Panning (space held or a pan drag) overrides every child's cursor, including handles and items.
const cursorClass = computed(() =>
  drag.value?.mode === "pan"
    ? "panning cursor-grabbing"
    : spaceDown.value || props.readonly
      ? "panning cursor-grab"
      : "cursor-default",
);
</script>

<template>
  <div ref="host" class="relative h-full w-full overflow-hidden bg-zinc-50 dark:bg-zinc-950">
    <svg
      class="absolute inset-0 h-full w-full touch-none select-none"
      role="application"
      aria-label="Design canvas"
      :class="cursorClass"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="onPointerCancel"
      @pointerleave="
        cursor = null;
        hoverItem = null;
      "
      @wheel.prevent="onWheel"
      @contextmenu.prevent="onContextMenu"
    >
      <g
        :transform="`translate(${pan.x} ${pan.y}) scale(${zoom})${mirror === null ? '' : ` translate(${mirror} 0) scale(-1 1)`}`"
      >
        <!-- Backgrounds (e.g. the mat) go under the grid so they don't hide it. -->
        <slot name="under" :zoom="zoom" />
        <g v-if="grid" pointer-events="none">
          <path
            :d="grid.minor"
            :class="paperGrid ? 'stroke-zinc-200' : 'stroke-zinc-200 dark:stroke-zinc-800/70'"
            stroke-width="1"
            vector-effect="non-scaling-stroke"
          />
          <path
            :d="grid.major"
            :class="paperGrid ? 'stroke-zinc-300' : 'stroke-zinc-300 dark:stroke-zinc-700'"
            stroke-width="1"
            vector-effect="non-scaling-stroke"
          />
        </g>

        <!-- Visible shapes -->
        <g pointer-events="none">
          <template v-for="p in renderPieces" :key="p.id">
            <!-- The picture, clipped to the piece's outline (an image clipped in the SVG keeps its clip as its outline). -->
            <g
              v-if="p.image && !hideImages"
              :transform="p.imageTransform"
              :clip-path="`url(#${outlineClipId(p.path)})`"
              :opacity="(printOpacity ?? 1) * p.fade"
            >
              <clipPath :id="outlineClipId(p.path)"><path :d="p.path" /></clipPath>
              <image
                :href="imageSrc(p.image.href)"
                :width="p.image.width"
                :height="p.image.height"
                :transform="`matrix(${p.image.matrix.join(' ')})`"
                preserveAspectRatio="none"
              />
            </g>
            <path
              :d="p.path"
              :transform="p.transform"
              :stroke="p.selected ? undefined : p.showFill ? 'none' : p.color"
              :class="{ 'stroke-accent-500': p.selected }"
              :stroke-dasharray="dash(p.action)"
              :opacity="
                (p.action === 'guide' || p.action.startsWith('print') ? 0.6 : p.action === 'none' ? 0.4 : 1) * p.fade
              "
              :stroke-width="p.selected ? 2.5 : 1.5"
              :fill="p.showFill ? p.color : 'none'"
              :fill-opacity="p.printed ? (printOpacity ?? 1) : (fillOpacity ?? 1)"
              fill-rule="evenodd"
              vector-effect="non-scaling-stroke"
              stroke-linejoin="round"
            />
          </template>
        </g>
        <!-- Fixed overlays above every shape (e.g. alignment marks); not selectable. -->
        <g pointer-events="none">
          <slot name="over" :zoom="zoom" />
        </g>
        <!-- Hit areas: inside closed shapes plus a wide band around strokes. Symmetric copies have none. -->
        <path
          v-for="p in readonly ? [] : renderPieces.filter((r) => !r.ghost)"
          :key="`hit-${p.id}`"
          :d="p.path"
          :transform="p.transform"
          :data-item-id="p.itemId"
          fill="transparent"
          stroke="transparent"
          stroke-width="10"
          vector-effect="non-scaling-stroke"
          class="cursor-move"
        />
      </g>

      <!-- Screen-space overlays -->
      <g v-if="guides.length" pointer-events="none">
        <template v-for="(g, i) in guides" :key="i">
          <line
            v-if="g.axis === 'x'"
            :x1="toScreen({ x: g.value, y: 0 }).x"
            :x2="toScreen({ x: g.value, y: 0 }).x"
            y1="0"
            :y2="size.height"
            class="stroke-fuchsia-500"
            stroke-width="1"
          />
          <line
            v-else
            :y1="toScreen({ x: 0, y: g.value }).y"
            :y2="toScreen({ x: 0, y: g.value }).y"
            x1="0"
            :x2="size.width"
            class="stroke-fuchsia-500"
            stroke-width="1"
          />
        </template>
      </g>
      <g v-if="selRect">
        <rect
          :x="selRect.x"
          :y="selRect.y"
          :width="selRect.width"
          :height="selRect.height"
          fill="none"
          class="stroke-accent-500"
          stroke-width="1"
          stroke-dasharray="4 3"
          pointer-events="none"
        />
        <template v-if="rotateHandle">
          <line
            :x1="rotateHandle.x"
            :y1="rotateHandle.y"
            :x2="rotateHandle.x"
            :y2="selRect.y"
            class="stroke-accent-500"
            pointer-events="none"
          />
          <circle
            :cx="rotateHandle.x"
            :cy="rotateHandle.y"
            r="5"
            data-handle="rotate"
            class="fill-white stroke-accent-600 dark:fill-zinc-900"
            stroke-width="1.5"
            style="cursor: grab;"
          />
        </template>
        <rect
          v-for="h in handles"
          :key="h.id"
          :x="h.x - HANDLE / 2"
          :y="h.y - HANDLE / 2"
          :width="HANDLE"
          :height="HANDLE"
          :data-handle="h.id"
          class="fill-white stroke-accent-600 dark:fill-zinc-900"
          stroke-width="1.5"
          :style="{ cursor: h.cursor }"
        />
      </g>
      <rect
        v-if="marquee"
        :x="Math.min(toScreen({ x: marquee.minX, y: 0 }).x, toScreen({ x: marquee.maxX, y: 0 }).x)"
        :y="toScreen({ x: marquee.minX, y: marquee.minY }).y"
        :width="width(marquee) * zoom"
        :height="height(marquee) * zoom"
        class="fill-accent-500/10 stroke-accent-500"
        stroke-width="1"
        pointer-events="none"
      />
    </svg>

    <svg v-if="ruler" class="pointer-events-none absolute inset-0 h-full w-full select-none" aria-hidden="true">
      <rect x="0" y="0" :width="size.width" :height="RULER" class="fill-white dark:fill-zinc-800" />
      <rect x="0" y="0" :width="RULER" :height="size.height" class="fill-white dark:fill-zinc-800" />
      <path
        :d="`${ruler.top}${ruler.left}`"
        class="stroke-zinc-400 dark:stroke-zinc-600"
        stroke-width="1"
        shape-rendering="crispEdges"
      />
      <g class="fill-zinc-600 dark:fill-zinc-400" font-size="10" font-family="ui-monospace, monospace">
        <text v-for="l in ruler.topLabels" :key="`x${l.text}`" :x="l.px + 2" y="9">{{ l.text }}</text>
        <text
          v-for="l in ruler.leftLabels"
          :key="`y${l.text}`"
          x="9"
          :y="l.px + 2"
          :transform="`rotate(-90 9 ${l.px + 2})`"
          text-anchor="end"
        >
          {{ l.text }}
        </text>
      </g>
      <template v-if="cursorScreen">
        <line :x1="cursorScreen.x" :x2="cursorScreen.x" y1="0" :y2="RULER" class="stroke-accent-500" />
        <line :y1="cursorScreen.y" :y2="cursorScreen.y" x1="0" :x2="RULER" class="stroke-accent-500" />
      </template>
      <line x1="0" :y1="RULER + 0.5" :x2="size.width" :y2="RULER + 0.5" class="stroke-zinc-300 dark:stroke-zinc-700" />
      <line :x1="RULER + 0.5" y1="0" :x2="RULER + 0.5" :y2="size.height" class="stroke-zinc-300 dark:stroke-zinc-700" />
      <rect x="0" y="0" :width="RULER" :height="RULER" class="fill-zinc-100 dark:fill-zinc-700" />
      <text :x="RULER / 2" :y="RULER / 2 + 3" text-anchor="middle" font-size="8" class="fill-zinc-400">in</text>
    </svg>

    <div
      class="pointer-events-none absolute bottom-2 left-2 flex gap-3 rounded bg-white/80 px-2 py-0.5 font-mono text-[11px] text-zinc-500 tabular-nums dark:bg-zinc-900/80"
    >
      <span>{{ Math.round((zoom / 96) * 100) }}%</span>
      <span v-if="cursor">{{ cursor.x.toFixed(2) }}, {{ cursor.y.toFixed(2) }} in</span>
      <span v-if="selBounds">{{ width(selBounds).toFixed(2) }} × {{ height(selBounds).toFixed(2) }} in</span>
    </div>
  </div>
</template>

<style scoped>
/* While panning, override every child cursor, including the handles' inline cursor styles. */
.panning.cursor-grab :deep(*) {
  /* biome-ignore lint/complexity/noImportantStyles: must beat inline cursor styles */
  cursor: grab !important;
}
.panning.cursor-grabbing :deep(*) {
  /* biome-ignore lint/complexity/noImportantStyles: must beat inline cursor styles */
  cursor: grabbing !important;
}
</style>
