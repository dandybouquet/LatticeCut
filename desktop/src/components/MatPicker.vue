<script setup lang="ts">
import { computed } from "vue";
import type { Mat } from "../generated/Mat";
import { layoutGeometry, matCutSettings } from "../model/layout";
import { paletteName } from "../model/palette";
import { croppedSvg, itemSvg, printItems } from "../model/print";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import MatThumb from "./MatThumb.vue";

/** The active layout's mats as a pickable list (print and cut views). */
defineProps<{
  title: string;
  /** Stops switching layouts (e.g. while cutting). */
  locked?: boolean;
  /** Show each mat's printed page (front, else back) and gray out mats with nothing to print. */
  print?: boolean;
}>();
defineSlots<{ badge(props: { mat: Mat }): unknown }>();

const doc = useDocument();
const editor = useEditor();
const layout = computed(() => doc.activeLayout);
const placed = computed(() =>
  layout.value ? [...layoutGeometry(doc.project, layout.value, editor.appCutSettings).values()] : [],
);

const settingsOf = (m: Mat) => matCutSettings(doc.project, layout.value!, m, editor.appCutSettings);
/** The page to show for a mat in print mode: the front, or the back if only that prints. */
function printPage(m: Mat) {
  const { paper_size: paper, print_margin: margin } = settingsOf(m);
  const front = printItems(placed.value, m.id, "front", paper);
  const items = front.length ? front : printItems(placed.value, m.id, "back", paper);
  return { paper, items, markup: croppedSvg(paper, margin, items.map(itemSvg).join("")) };
}
const pages = computed(() => new Map((layout.value?.mats ?? []).map((m) => [m.id, printPage(m)])));
const pageOf = (m: Mat) => pages.value.get(m.id)!;
</script>

<template>
  <div class="pane-title flex items-center gap-2">
    <span class="flex-1">Layout</span>
    <select
      v-if="doc.project.layouts.length > 1"
      class="-my-1 max-w-32 rounded border border-zinc-700 bg-transparent px-1 py-0.5 text-xs font-normal normal-case"
      aria-label="Layout"
      :disabled="locked"
      :value="doc.activeLayoutId"
      @change="doc.setActiveLayout(($event.target as HTMLSelectElement).value)"
    >
      <option v-for="l in doc.project.layouts" :key="l.id" :value="l.id">{{ l.name }}</option>
    </select>
  </div>
  <ol class="min-h-0 flex-1 space-y-1 overflow-auto p-2" aria-label="Mats">
    <li v-for="(m, i) in layout?.mats ?? []" :key="m.id">
      <button
        type="button"
        class="flex w-full items-center gap-2 rounded-lg border p-1.5 text-left"
        :class="
          m.id === doc.activeMatId
            ? 'border-accent-500 bg-accent-500/10'
            : 'border-transparent hover:border-zinc-700 hover:bg-zinc-800/50'
        "
        :aria-current="m.id === doc.activeMatId ? 'true' : undefined"
        @click="doc.setActiveMat(m.id)"
      >
        <span class="text-zinc-500">{{ i + 1 }}.</span>
        <template v-if="print">
          <div class="size-12 shrink-0" :class="{ 'opacity-40': !pageOf(m).items.length }">
            <svg
              :viewBox="`-0.25 -0.25 ${pageOf(m).paper.width + 0.5} ${pageOf(m).paper.height + 0.5}`"
              class="h-full w-full"
              aria-hidden="true"
            >
              <rect
                :width="pageOf(m).paper.width"
                :height="pageOf(m).paper.height"
                fill="#ffffff"
                class="stroke-zinc-400"
                stroke-width="0.05"
              />
              <!-- Markup from itemSvg, with attributes escaped. -->
              <g v-html="pageOf(m).markup" />
            </svg>
          </div>
        </template>
        <div v-else class="size-12 shrink-0">
          <MatThumb
            :mat="m"
            :settings="settingsOf(m)"
            :shapes="placed.filter((p) => p.instance.mat_id === m.id).flatMap((p) => p.shapes)"
          />
        </div>
        <div
          class="min-w-0 flex-1 truncate text-sm font-medium"
          :class="{ 'text-zinc-500': print && !pageOf(m).items.length }"
        >
          {{ m.name
          }}<span v-if="paletteName(doc.project.nodes, m.color)" class="block text-[11px] font-normal text-zinc-500">{{
            paletteName(doc.project.nodes, m.color)
          }}</span><span v-if="print && !pageOf(m).items.length" class="block text-[11px] font-normal"
            >Nothing to print</span
          >
        </div>
        <slot name="badge" :mat="m" />
      </button>
    </li>
    <li v-if="!layout?.mats.length" class="px-2 py-6 text-center text-xs text-zinc-500">This layout has no mats.</li>
  </ol>
</template>
