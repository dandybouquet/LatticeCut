<script setup lang="ts">
import { computed } from "vue";
import type { Mat } from "../generated/Mat";
import type { MatSymmetry } from "../generated/MatSymmetry";
import type { Project } from "../generated/Project";
import { applySymmetry, isSquare, matCutSettings, resolveCutSettings } from "../model/layout";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import CutSettingsFields from "./CutSettingsFields.vue";

const props = defineProps<{
  mat: Mat;
  /** Inside a tabbed panel: no title or top border of its own. */
  embedded?: boolean;
}>();

const doc = useDocument();
const editor = useEditor();
const layout = computed(() => doc.activeLayout!);

const inherited = computed(() =>
  resolveCutSettings(editor.appCutSettings, doc.project.cut_settings, layout.value.cut_settings),
);

const paper = computed(() => matCutSettings(doc.project, layout.value, props.mat, editor.appCutSettings).paper_size);
const symmetry = computed<MatSymmetry>(() => props.mat.symmetry ?? "none");
const square = computed(() => isSquare(paper.value));
const hasPieces = computed(() => layout.value.instances.some((i) => i.mat_id === props.mat.id));

const SYMMETRIES: { id: MatSymmetry; label: string; title: string }[] = [
  { id: "none", label: "None", title: "No symmetric copies" },
  { id: "half_turn", label: "2×", title: "Each piece also appears turned half a turn about the paper's center" },
  {
    id: "quarter_turn",
    label: "4×",
    title: "Each piece also appears turned by each quarter turn about the paper's center (square paper only)",
  },
];

function setSymmetry(value: MatSymmetry) {
  if (value === "quarter_turn" && !square.value) return;
  edit("Mat symmetry", (m) => void (m.symmetry = value));
}

function apply() {
  const layoutId = layout.value.id;
  const matId = props.mat.id;
  doc.mutate("Apply symmetry", (d) => {
    const l = d.layouts.find((x) => x.id === layoutId);
    if (l) applySymmetry(d as Project, l, matId, editor.appCutSettings);
  });
}

function edit(label: string, fn: (m: Mat) => void) {
  const layoutId = layout.value.id;
  const matId = props.mat.id;
  doc.mutate(label, (d) => {
    const m = d.layouts.find((l) => l.id === layoutId)?.mats.find((x) => x.id === matId);
    if (m) fn(m);
  });
}
</script>

<template>
  <div :class="embedded ? '' : 'border-t border-zinc-200 dark:border-zinc-800'">
    <div v-if="!embedded" class="pane-title">Mat settings</div>
    <div class="space-y-2.5 p-3 text-sm">
      <fieldset>
        <legend class="field-label">Symmetry</legend>
        <div class="flex gap-1">
          <button
            v-for="s in SYMMETRIES"
            :key="s.id"
            type="button"
            class="btn flex-1 py-1 text-xs"
            :class="{ 'btn-primary': symmetry === s.id }"
            :aria-pressed="symmetry === s.id"
            :disabled="s.id === 'quarter_turn' && !square && symmetry !== s.id"
            :title="s.id === 'quarter_turn' && !square ? '4× needs square paper' : s.title"
            @click="setSymmetry(s.id)"
          >
            {{ s.label }}
          </button>
        </div>
        <p v-if="symmetry === 'quarter_turn' && !square" class="mt-1 text-xs text-amber-500">
          4× needs square paper; this paper isn't, so pieces are copied 2×.
        </p>
        <div v-if="symmetry !== 'none'" class="mt-1.5 flex items-center justify-between gap-2">
          <span class="text-xs text-zinc-500">Copies follow their pieces. Auto Place skips this mat.</span>
          <button
            type="button"
            class="btn shrink-0 py-0.5 text-xs"
            :disabled="!hasPieces"
            title="Make the copies ordinary pieces and turn symmetry off"
            @click="apply"
          >
            Apply
          </button>
        </div>
      </fieldset>
      <CutSettingsFields
        :settings="mat.cut_settings"
        :inherited="inherited"
        @edit="(label, fn) => edit(label, (m) => fn(m.cut_settings))"
      />
    </div>
  </div>
</template>
