<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch, watchEffect } from "vue";
import { useCommands } from "../app/commands";
import { useFiles } from "../app/files";
import { usePanelWidth } from "../app/panels";
import { setPrintPaper } from "../bridge";
import CanvasStage from "../canvas/CanvasStage.vue";
import { staticScene } from "../canvas/scene";
import CanvasToolbar from "../components/CanvasToolbar.vue";
import EdgeRulers from "../components/EdgeRulers.vue";
import MatPicker from "../components/MatPicker.vue";
import Splitter from "../components/Splitter.vue";
import { layoutGeometry, matCutSettings } from "../model/layout";
import {
  allMatPages,
  croppedSvg,
  itemOutlineSvg,
  itemSvg,
  matPrint,
  type PrintItem,
  type PrintPage,
  paintImages,
  pdfPages,
  printArea,
  printDocument,
  type Side,
} from "../model/print";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";

const doc = useDocument();
const editor = useEditor();
const notices = useNotices();
const leftWidth = usePanelWidth("print.left", 256);

const layout = computed(() => doc.activeLayout);
const mat = computed(() => layout.value?.mats.find((m) => m.id === doc.activeMatId) ?? null);
const placed = computed(() =>
  layout.value ? [...layoutGeometry(doc.project, layout.value, editor.appCutSettings).values()] : [],
);
const settings = computed(() =>
  layout.value && mat.value
    ? matCutSettings(doc.project, layout.value, mat.value, editor.appCutSettings)
    : editor.appCutSettings,
);
const paper = computed(() => settings.value.paper_size);
const printMargin = computed(() => settings.value.print_margin);

const SIDES: { side: Side; label: string }[] = [
  { side: "front", label: "Front" },
  { side: "back", label: "Back" },
];
const pages = computed<Record<Side, PrintItem[]>>(() => {
  const m = mat.value;
  if (!m) return { front: [], back: [] };
  const { front, back } = matPrint(placed.value, m.id, settings.value);
  return { front, back };
});
/**
 * A side's preview markup, cropped to the print margin like the printed page. In
 * wireframe, each item's whole outline instead, past the paper's edges too;
 * without fill, vector items are outlines and pictures still show.
 */
const markup = (items: PrintItem[]) => {
  if (editor.wireframe) return items.map(itemOutlineSvg).join("");
  const body = items.map((i) => (i.image || editor.showFill ? itemSvg(i) : itemOutlineSvg(i))).join("");
  return croppedSvg(paper.value, printMargin.value, body);
};

/** Nothing on the stages is selectable; the pages are drawn in their slots. */
const scene = staticScene([]);
/** The page; the grid covers exactly this. */
const pageArea = computed(() => ({ minX: 0, minY: 0, maxX: paper.value.width, maxY: paper.value.height }));
/** Room around the page for its rulers, inches. */
const PAGE_BORDER = 0.6;
/** The page and room for its rulers, for fitting the view. */
const frame = computed(() => ({
  minX: -PAGE_BORDER,
  minY: -PAGE_BORDER,
  maxX: paper.value.width + PAGE_BORDER,
  maxY: paper.value.height + PAGE_BORDER,
}));

/** Each side's stage: its own zoom and pan, like the layout view's front and back. */
const stages = ref<Partial<Record<Side, InstanceType<typeof CanvasStage> | null>>>({});
const eachStage = (f: (s: InstanceType<typeof CanvasStage>) => void) =>
  SIDES.forEach(({ side }) => {
    const s = stages.value[side];
    if (s) f(s);
  });
const fitAll = () => eachStage((s) => s.fit());
const zoomAll = (factor: number) => eachStage((s) => s.zoomBy(factor));

watchEffect(() => {
  editor.stage = mat.value ? { fit: fitAll, zoomBy: zoomAll } : null;
});
onBeforeUnmount(() => {
  editor.stage = null;
});
// Show the whole page when switching mats or paper sizes.
watch(
  () => [doc.activeMatId, doc.activeLayoutId, paper.value.width, paper.value.height],
  // Two frames: the panes resize (ResizeObserver) after the first.
  () => requestAnimationFrame(() => requestAnimationFrame(fitAll)),
);

const commands = useCommands();
const STAGE_MENU = [
  "fit",
  "zoom_in",
  "zoom_out",
  "-",
  "toggle_grid",
  "toggle_rulers",
  "toggle_wireframe",
  "toggle_fill",
];

/** Every mat of the layout, as pages to print (see `allMatPages`). */
const allPages = computed(() => {
  const l = layout.value;
  if (!l) return [];
  return allMatPages(
    l.mats.map((m) => ({
      name: m.name,
      print: matPrint(placed.value, m.id, matCutSettings(doc.project, l, m, editor.appCutSettings)),
    })),
  );
});
const allSheets = computed(() => allPages.value.filter((p) => p.side === "front").length);
const allDuplex = computed(() => allPages.value.some((p) => p.side === "back"));

/** Prints `sides` of the current mat's paper, one page per side, at real size. */
function print(sides: Side[]) {
  const m = mat.value;
  if (!m) return;
  printPages(
    m.name,
    sides.map((side) => ({ side, items: pages.value[side], margin: printMargin.value })),
  );
}

/** Prints every mat of the layout that has something to print. */
function printAll() {
  if (layout.value && allPages.value.length) printPages(layout.value.name, allPages.value);
}

const files = useFiles();
const exporting = ref(false);

/** Exports the pages {@link printAll} prints as a PDF. */
async function exportAll() {
  const l = layout.value;
  if (!l || !allPages.value.length) return;
  exporting.value = true;
  try {
    await files.exportPdfAs(l.name, pdfPages(paper.value, allPages.value, editor.printOffsets));
  } finally {
    exporting.value = false;
  }
}

/** Prints `pages` from a hidden frame, at real size. */
function printPages(title: string, list: PrintPage[]) {
  const size = list[0]?.paper ?? paper.value;
  const html = printDocument(title, paper.value, list, editor.printOffsets);
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true");
  frame.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden";
  document.body.appendChild(frame);
  const win = frame.contentWindow;
  if (!win) {
    frame.remove();
    notices.error("Couldn't open the print preview.");
    return;
  }
  win.document.open();
  win.document.write(html);
  win.document.close();
  const go = (removeImages: () => void) => {
    win.focus();
    win.print();
    // Printing is synchronous in most webviews; leave time for the dialog otherwise.
    setTimeout(() => {
      frame.remove();
      removeImages();
    }, 60_000);
  };
  setPrintPaper(size)
    .then(() => paintImages(win.document, document))
    .then(go)
    .catch((e) => {
      frame.remove();
      notices.error(`Couldn't print: ${e}`);
    });
}
</script>

<template>
  <div class="flex h-full flex-col">
    <CanvasToolbar view-only @fit="fitAll" @zoom="zoomAll">
      <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
      <div class="flex gap-1.5">
        <button
          type="button"
          class="btn px-2 py-1 text-xs"
          :disabled="!mat || !pages.front.length"
          @click="print(['front'])"
        >
          Print front
        </button>
        <button
          type="button"
          class="btn px-2 py-1 text-xs"
          :disabled="!mat || !pages.back.length"
          @click="print(['back'])"
        >
          Print back
        </button>
        <button
          type="button"
          class="btn btn-primary px-2 py-1 text-xs"
          :disabled="!mat || !pages.front.length || !pages.back.length"
          title="Two pages; print double-sided, flipping on the long edge"
          @click="print(['front', 'back'])"
        >
          Print double-sided
        </button>
        <button
          type="button"
          class="btn px-2 py-1 text-xs"
          :disabled="!allSheets"
          :title="
            allDuplex
              ? `Every mat in this layout: ${allSheets} sheet(s), front then back for each; print double-sided, flipping on the long edge`
              : `Every mat in this layout: ${allSheets} page(s), fronts only`
          "
          @click="printAll"
        >
          Print all ({{ allSheets }})
        </button>
        <button
          type="button"
          class="btn px-2 py-1 text-xs"
          :disabled="!allSheets || exporting"
          :title="
            allDuplex
              ? `Every mat in this layout as one PDF: front then back for each, to print double-sided`
              : `Every mat in this layout as one PDF, fronts only`
          "
          @click="exportAll"
        >
          {{ exporting ? "Exporting…" : "Export to PDF" }}
        </button>
      </div>
    </CanvasToolbar>

    <div class="flex min-h-0 flex-1">
      <aside class="pane min-h-0 shrink-0" :style="{ width: `${leftWidth}px` }">
        <MatPicker title="Mats to print" print />
      </aside>
      <Splitter v-model="leftWidth" side="left" label="Resize mats panel" />

      <section class="flex min-h-0 min-w-0 flex-1 flex-col">
        <div v-if="mat" class="flex min-h-0 flex-1">
          <div
            v-for="s in SIDES"
            :key="s.side"
            class="relative min-w-0 flex-1"
            :class="{ 'border-l border-zinc-700': s.side === 'back' }"
          >
            <span
              class="pointer-events-none absolute top-2 left-2 z-10 rounded bg-zinc-900/70 px-1.5 py-0.5 text-[11px] text-zinc-200"
            >
              {{ s.label }}<span v-if="s.side === 'back'"> (sheet turned over left to right)</span>
              · {{ pages[s.side].length ? `${pages[s.side].length} item(s)` : "nothing to print" }}
            </span>
            <CanvasStage
              :ref="(el) => (stages[s.side] = el as InstanceType<typeof CanvasStage> | null)"
              :scene="scene"
              :frame="frame"
              :grid-area="pageArea"
              readonly
              paper-grid
              :aria-label="`${s.label} of ${mat.name}`"
              @menu="(e) => editor.openMenu(e, commands.entries(STAGE_MENU))"
            >
              <template #under>
                <rect
                  :width="paper.width"
                  :height="paper.height"
                  fill="#ffffff"
                  class="stroke-zinc-400"
                  stroke-width="1"
                  vector-effect="non-scaling-stroke"
                />
                <EdgeRulers v-if="editor.showRulers" :size="paper" />
              </template>
              <template #over>
                <rect
                  v-if="printMargin > 0"
                  v-bind="printArea(paper, printMargin)"
                  fill="none"
                  class="stroke-zinc-400"
                  stroke-width="1"
                  stroke-dasharray="4 4"
                  vector-effect="non-scaling-stroke"
                  pointer-events="none"
                />
                <!-- Markup from itemSvg and itemOutlineSvg, with attributes escaped. -->
                <g v-html="markup(pages[s.side])" />
              </template>
            </CanvasStage>
          </div>
        </div>
        <div v-else class="grid flex-1 place-items-center text-sm text-zinc-500">Select a mat.</div>
      </section>
    </div>
  </div>
</template>
