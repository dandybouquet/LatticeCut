<script setup lang="ts">
import { computed, ref } from "vue";
import type { CutSettings } from "../generated/CutSettings";
import type { CutSettingsOverride } from "../generated/CutSettingsOverride";
import type { Size } from "../generated/Size";
import type { ToolKind } from "../generated/ToolKind";
import { alignmentProblem } from "../model/alignment";
import { findMaterial, useEditor } from "../stores/editor";
import MaterialDialog from "./MaterialDialog.vue";

/**
 * Edits one level of the cut-settings cascade. `inherited` holds the resolved
 * values from the levels above, shown as each field's default.
 */
const props = defineProps<{ settings: CutSettingsOverride; inherited: CutSettings }>();
const emit = defineEmits<{ edit: [label: string, fn: (cs: CutSettingsOverride) => void] }>();

const editor = useEditor();

const MAT_SIZES: Size[] = [
  { width: 12, height: 12 },
  { width: 12, height: 24 },
];
const PAPER_SIZES: { label: string; size: Size }[] = [
  { label: '12 × 12"', size: { width: 12, height: 12 } },
  { label: '12 × 24"', size: { width: 12, height: 24 } },
  { label: 'Letter 8.5 × 11"', size: { width: 8.5, height: 11 } },
  { label: 'Letter landscape 11 × 8.5"', size: { width: 11, height: 8.5 } },
  { label: 'A4 8.27 × 11.69"', size: { width: 8.27, height: 11.69 } },
];
const TOOLS: { kind: ToolKind; label: string }[] = [
  { kind: "blade", label: "Blade" },
  { kind: "scorer", label: "Scoring tool" },
  { kind: "pen", label: "Pen" },
];
const toolName = (k: ToolKind) => TOOLS.find((t) => t.kind === k)?.label ?? k;

/** The preset this level sets, if it names one (a key, or an old name). */
const current = computed(() =>
  props.settings.material ? findMaterial(editor.materials, props.settings.material) : undefined,
);
const materialLabel = (id: string) => findMaterial(editor.materials, id)?.name ?? id;
/** What the material button shows. */
const materialText = computed(() => {
  if (!props.settings.material) return `Default (${materialLabel(props.inherited.material)})`;
  return current.value?.name ?? `${props.settings.material} (not in the presets)`;
});
const picking = ref(false);
function pickMaterial(key: string | null) {
  picking.value = false;
  set("Material", "material", key ?? undefined);
}

const sizeKey = (s: Size) => `${s.width}x${s.height}`;
const value = (e: Event) => (e.target as HTMLSelectElement).value;

function set<K extends keyof CutSettingsOverride>(label: string, key: K, v: CutSettingsOverride[K] | undefined) {
  emit("edit", label, (cs) => {
    if (v === undefined) delete cs[key];
    else cs[key] = v;
  });
}

function setMatSize(e: Event) {
  const size = MAT_SIZES.find((s) => sizeKey(s) === value(e));
  set("Mat size", "mat_size", size && { ...size });
}

function setMargin(label: string, key: "margin" | "print_margin", e: Event) {
  const raw = value(e).trim();
  const v = Number(raw);
  if (raw === "") set(label, key, undefined);
  else if (Number.isFinite(v) && v >= 0) set(label, key, v);
}

function setPaperPreset(e: Event) {
  const key = value(e);
  if (key === "custom") return;
  const preset = PAPER_SIZES.find((p) => sizeKey(p.size) === key);
  set("Paper size", "paper_size", preset && { ...preset.size });
}

function setPaper(axis: "width" | "height", e: Event) {
  const v = Number(value(e));
  if (!Number.isFinite(v) || v <= 0) return;
  const base = props.settings.paper_size ?? props.inherited.paper_size;
  set("Paper size", "paper_size", { ...base, [axis]: v });
}

const paperKey = computed(() => {
  const s = props.settings.paper_size;
  if (!s) return "";
  return PAPER_SIZES.some((p) => sizeKey(p.size) === sizeKey(s)) ? sizeKey(s) : "custom";
});
const paper = computed(() => props.settings.paper_size ?? props.inherited.paper_size);

const tool = (e: Event) => (value(e) || undefined) as ToolKind | undefined;

function setAlignment(e: Event) {
  const v = value(e);
  set("Scan alignment", "scan_alignment", v === "" ? undefined : v === "true");
}

/** A positive number, or blank for the default. */
function setPositive(label: string, key: "alignment_width" | "alignment_thickness", e: Event) {
  const raw = value(e).trim();
  const v = Number(raw);
  if (raw === "") set(label, key, undefined);
  else if (Number.isFinite(v) && v > 0) set(label, key, v);
}

/** Why the marks can't be printed with these settings, when they are on. */
const alignmentWarning = computed(() => {
  const on = props.settings.scan_alignment ?? props.inherited.scan_alignment;
  if (!on) return null;
  return alignmentProblem(
    paper.value,
    props.settings.alignment_width ?? props.inherited.alignment_width,
    props.settings.alignment_thickness ?? props.inherited.alignment_thickness,
  );
});
</script>

<template>
  <div class="block">
    <span class="field-label">Material</span>
    <button
      type="button"
      class="field flex items-baseline justify-between gap-2 text-left"
      aria-haspopup="dialog"
      @click="picking = true"
    >
      <span class="min-w-0 truncate">{{ materialText }}</span>
      <span v-if="current" class="shrink-0 text-xs text-zinc-500 tabular-nums">{{ current.force }} gf</span>
    </button>
    <MaterialDialog
      v-if="picking"
      :selected="current?.key ?? null"
      :inherited="materialLabel(inherited.material)"
      @pick="(key) => pickMaterial(key)"
      @close="picking = false"
    />
  </div>

  <label class="block">
    <span class="field-label">Mat size</span>
    <select class="field" :value="settings.mat_size ? sizeKey(settings.mat_size) : ''" @change="setMatSize">
      <option value="">Default ({{ inherited.mat_size.width }} × {{ inherited.mat_size.height }}")</option>
      <option v-for="s in MAT_SIZES" :key="sizeKey(s)" :value="sizeKey(s)">{{ s.width }} × {{ s.height }}"</option>
    </select>
  </label>

  <div>
    <span class="field-label">Paper size (in)</span>
    <select class="field mb-1" :value="paperKey" @change="setPaperPreset">
      <option value="">Default ({{ inherited.paper_size.width }} × {{ inherited.paper_size.height }}")</option>
      <option v-for="p in PAPER_SIZES" :key="p.label" :value="sizeKey(p.size)">{{ p.label }}</option>
      <option value="custom" disabled>Custom</option>
    </select>
    <div class="grid grid-cols-2 gap-2">
      <input
        class="field font-mono"
        type="number"
        min="0.5"
        step="0.25"
        aria-label="Paper width"
        :value="paper.width"
        @change="setPaper('width', $event)"
      >
      <input
        class="field font-mono"
        type="number"
        min="0.5"
        step="0.25"
        aria-label="Paper height"
        :value="paper.height"
        @change="setPaper('height', $event)"
      >
    </div>
  </div>

  <div class="grid grid-cols-2 gap-2">
    <label class="block" title="Pieces are kept this far inside the paper's edge, and nothing past it is cut">
      <span class="field-label">Cut margin (in)</span>
      <input
        class="field font-mono"
        type="number"
        min="0"
        step="0.125"
        :placeholder="`Default (${inherited.margin})`"
        :value="settings.margin ?? ''"
        @change="setMargin('Cut margin', 'margin', $event)"
      >
    </label>
    <label
      class="block"
      title="Nothing is printed this close to the paper's edge. Doesn't limit where pieces go; set it to at least your printer's own margin"
    >
      <span class="field-label">Print margin (in)</span>
      <input
        class="field font-mono"
        type="number"
        min="0"
        step="any"
        :placeholder="`Default (${inherited.print_margin})`"
        :value="settings.print_margin ?? ''"
        @change="setMargin('Print margin', 'print_margin', $event)"
      >
    </label>
  </div>

  <div class="grid grid-cols-2 gap-2">
    <label class="block">
      <span class="field-label">Cut tool</span>
      <select class="field" :value="settings.cut_tool ?? ''" @change="set('Cut tool', 'cut_tool', tool($event))">
        <option value="">Default ({{ toolName(inherited.cut_tool) }})</option>
        <option v-for="t in TOOLS" :key="t.kind" :value="t.kind">{{ t.label }}</option>
      </select>
    </label>
    <label class="block">
      <span class="field-label">Score tool</span>
      <select class="field" :value="settings.score_tool ?? ''" @change="set('Score tool', 'score_tool', tool($event))">
        <option value="">Default ({{ toolName(inherited.score_tool) }})</option>
        <option v-for="t in TOOLS" :key="t.kind" :value="t.kind">{{ t.label }}</option>
      </select>
    </label>
  </div>

  <fieldset class="space-y-2 rounded-lg border border-zinc-200 p-2 dark:border-zinc-800">
    <legend class="px-1 text-[11px] font-medium text-zinc-500 dark:text-zinc-400">Scan alignment</legend>
    <label class="block">
      <span class="sr-only">Scan alignment</span>
      <select
        class="field"
        :value="settings.scan_alignment === undefined ? '' : String(settings.scan_alignment)"
        @change="setAlignment"
      >
        <option value="">Default ({{ inherited.scan_alignment ? "On" : "Off" }})</option>
        <option value="true">On: print corner marks and scan them before cutting</option>
        <option value="false">Off</option>
      </select>
    </label>
    <div class="grid grid-cols-2 gap-2">
      <label class="block">
        <span class="field-label">Width (in)</span>
        <input
          class="field font-mono"
          type="number"
          min="0.25"
          step="0.125"
          :placeholder="`Default (${inherited.alignment_width})`"
          :value="settings.alignment_width ?? ''"
          @change="setPositive('Alignment width', 'alignment_width', $event)"
        >
      </label>
      <label class="block">
        <span class="field-label">Line thickness (in)</span>
        <input
          class="field font-mono"
          type="number"
          min="0.01"
          step="0.0625"
          :placeholder="`Default (${inherited.alignment_thickness})`"
          :value="settings.alignment_thickness ?? ''"
          @change="setPositive('Alignment line thickness', 'alignment_thickness', $event)"
        >
      </label>
    </div>
    <p v-if="alignmentWarning" role="alert" class="text-[11px] text-amber-500">{{ alignmentWarning }}</p>
  </fieldset>
</template>
