<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from "vue";
import {
  clearRecentFiles,
  defaultSettings,
  getSettings,
  inTauri,
  logLocation,
  openLogFolder,
  setAlignmentOffset,
  setCutSettings,
  setImportSettings,
  setPrintOffsets,
} from "../bridge";
import type { CutSettings } from "../generated/CutSettings";
import type { CutSettingsOverride } from "../generated/CutSettingsOverride";
import type { ImportRegexes } from "../generated/ImportRegexes";
import type { ImportSettings } from "../generated/ImportSettings";
import type { LogLocation } from "../generated/LogLocation";
import type { Point } from "../generated/Point";
import { resolveCutSettings } from "../model/layout";
import { useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";
import CutSettingsFields from "./CutSettingsFields.vue";
import Modal from "./Modal.vue";

/** Edit > Preferences: the app settings in `settings.toml`. */
const emit = defineEmits<{ close: [] }>();

const editor = useEditor();
const notices = useNotices();

/** Bundled defaults; picking "Default" for a field resets it to these. */
const bundled = shallowRef<CutSettings>({ ...editor.appCutSettings });
/** Edited copy of the current defaults, every field set. */
const draft = ref<CutSettingsOverride>({ ...editor.appCutSettings });
const recentCount = ref(0);
const logs = ref<LogLocation | null>(null);
/** Print alignment offset, as loaded and as edited (strings, so a field can be cleared while typing). */
const savedOffset = shallowRef<Point | null>(null);
const offset = ref<{ x: string; y: string } | null>(null);
const offsetValue = (v: string | number) => (String(v).trim() === "" ? 0 : Number(v));
const offsetInvalid = (v: string | number) => !Number.isFinite(offsetValue(v)) || Math.abs(offsetValue(v)) > 0.5;

/** Printed-page offsets as edited, inches, as seen from the front. */
const printOffsets = ref<{ fx: string | number; fy: string | number; bx: string | number; by: string | number } | null>(
  null,
);
const pageOffsetInvalid = (v: string | number) => !Number.isFinite(offsetValue(v)) || Math.abs(offsetValue(v)) > 1;

type TabId = "cutting" | "printing" | "import" | "general";
const TABS: { id: TabId; label: string }[] = [
  { id: "cutting", label: "Cutting" },
  { id: "printing", label: "Printing" },
  { id: "import", label: "Import" },
  { id: "general", label: "General" },
];
const tab = ref<TabId>("cutting");

/** Import settings as loaded, and the label patterns and masked bleed (inches) as edited. */
const savedImport = shallowRef<ImportSettings | null>(null);
const bundledImport = shallowRef<ImportSettings | null>(null);
const regexes = ref<ImportRegexes | null>(null);
const bleed = ref<string | number>("");
const bleedInvalid = computed(
  () => !!regexes.value && !(offsetValue(bleed.value) >= 0 && offsetValue(bleed.value) <= 1),
);

function editImport(settings: ImportSettings) {
  regexes.value = { ...settings.regexes };
  bleed.value = settings.masked_bleed;
}

const REGEX_FIELDS: { key: keyof ImportRegexes; label: string }[] = [
  { key: "cut", label: "Cut" },
  { key: "score", label: "Score" },
  { key: "draw", label: "Draw" },
  { key: "guide", label: "Guide" },
  { key: "print", label: "Print" },
  { key: "print_front", label: "Print front" },
  { key: "print_back", label: "Print back" },
  { key: "attach", label: "Attach" },
  { key: "ignore", label: "Ignore" },
  { key: "mask", label: "Masked print" },
];

/** Whether a pattern compiles (the backend uses Rust's regex syntax; this catches most mistakes). */
function invalid(pattern: string): boolean {
  if (!pattern.trim()) return false;
  try {
    new RegExp(pattern, "i");
    return false;
  } catch {
    return true;
  }
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

onMounted(async () => {
  if (!inTauri) return;
  try {
    const [settings, defaults] = await Promise.all([getSettings(), defaultSettings()]);
    bundled.value = defaults.cut_settings;
    recentCount.value = settings.recent_files.length;
    savedImport.value = settings.import;
    savedOffset.value = settings.alignment_offset;
    offset.value = { x: String(settings.alignment_offset.x), y: String(settings.alignment_offset.y) };
    const po = settings.print_offsets;
    printOffsets.value = { fx: po.front.x, fy: po.front.y, bx: po.back.x, by: po.back.y };
    bundledImport.value = defaults.import;
    editImport(settings.import);
  } catch (e) {
    notices.error(`Couldn't load settings: ${message(e)}`);
  }
  logs.value = await logLocation().catch(() => null);
});

async function save() {
  const cutSettings = resolveCutSettings(bundled.value, draft.value);
  try {
    editor.appCutSettings = inTauri ? (await setCutSettings(cutSettings)).cut_settings : cutSettings;
    if (inTauri && regexes.value) {
      const next: ImportSettings = { masked_bleed: offsetValue(bleed.value), regexes: regexes.value };
      if (JSON.stringify(next) !== JSON.stringify(savedImport.value)) await setImportSettings(next);
    }
    const p = printOffsets.value;
    if (p) {
      const next = {
        front: { x: offsetValue(p.fx), y: offsetValue(p.fy) },
        back: { x: offsetValue(p.bx), y: offsetValue(p.by) },
      };
      if (JSON.stringify(next) !== JSON.stringify(editor.printOffsets)) {
        editor.printOffsets = inTauri ? (await setPrintOffsets(next)).print_offsets : next;
      }
    }
    const o = offset.value;
    if (inTauri && o && savedOffset.value) {
      const next = { x: offsetValue(o.x), y: offsetValue(o.y) };
      if (next.x !== savedOffset.value.x || next.y !== savedOffset.value.y) await setAlignmentOffset(next);
    }
    emit("close");
  } catch (e) {
    notices.error(`Couldn't save preferences: ${message(e)}`);
  }
}

async function openLogs() {
  try {
    await openLogFolder();
  } catch (e) {
    notices.error(`Couldn't open the log folder: ${message(e)}`);
  }
}

async function clearRecent() {
  try {
    recentCount.value = (await clearRecentFiles()).recent_files.length;
  } catch (e) {
    notices.error(`Couldn't clear recent files: ${message(e)}`);
  }
}
</script>

<template>
  <Modal title="Preferences" sidebar @close="emit('close')">
    <!-- Fixed height, so the dialog keeps its size on every tab; a long tab scrolls. -->
    <div class="-m-4 flex h-[min(36rem,70vh)]">
      <nav
        class="w-36 shrink-0 border-r border-zinc-200 py-2 dark:border-zinc-800"
        role="tablist"
        aria-orientation="vertical"
        aria-label="Preference sections"
      >
        <button
          type="button"
          v-for="t in TABS"
          :id="`prefs-tab-${t.id}`"
          :key="t.id"
          role="tab"
          class="block w-full px-4 py-1.5 text-left text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800"
          :class="{ 'bg-accent-500/15 font-medium': tab === t.id }"
          :aria-selected="tab === t.id"
          aria-controls="prefs-panel"
          @click="tab = t.id"
        >
          {{ t.label }}
        </button>
      </nav>

      <!-- Keyed by tab so each one opens scrolled to the top. -->
      <div
        id="prefs-panel"
        :key="tab"
        class="min-w-0 flex-1 space-y-2.5 overflow-y-auto p-4"
        role="tabpanel"
        :aria-labelledby="`prefs-tab-${tab}`"
      >
        <template v-if="tab === 'cutting'">
          <p class="text-xs text-zinc-500">Default cut settings. Files, layouts and mats can override each one.</p>
          <CutSettingsFields :settings="draft" :inherited="bundled" @edit="(_label, fn) => fn(draft)" />
        </template>

        <p v-if="(tab === 'printing' || tab === 'import') && !inTauri" class="text-xs text-zinc-400">
          These settings need the desktop app.
        </p>

        <section v-if="tab === 'printing' && printOffsets" class="flex flex-col gap-1.5" aria-labelledby="prefs-print">
          <h3 id="prefs-print" class="text-xs font-medium">Print offsets</h3>
          <p class="text-xs text-zinc-500">
            Shifts each printed side, both as seen from the front of the sheet, to cancel where the printer puts it. If
            the back prints 4 mm right of the front, set back X to −0.157. Inches, up to ±1. The preview isn't shifted.
          </p>
          <div class="grid grid-cols-[auto_1fr_1fr] items-center gap-2">
            <span />
            <span class="field-label mb-0">X (in)</span>
            <span class="field-label mb-0">Y (in)</span>
            <span class="text-xs text-zinc-500">Front</span>
            <input
              v-model="printOffsets.fx"
              class="field font-mono"
              type="number"
              step="0.005"
              aria-label="Front X offset"
              :class="{ 'border-red-500': pageOffsetInvalid(printOffsets.fx) }"
            >
            <input
              v-model="printOffsets.fy"
              class="field font-mono"
              type="number"
              step="0.005"
              aria-label="Front Y offset"
              :class="{ 'border-red-500': pageOffsetInvalid(printOffsets.fy) }"
            >
            <span class="text-xs text-zinc-500">Back</span>
            <input
              v-model="printOffsets.bx"
              class="field font-mono"
              type="number"
              step="0.005"
              aria-label="Back X offset"
              :class="{ 'border-red-500': pageOffsetInvalid(printOffsets.bx) }"
            >
            <input
              v-model="printOffsets.by"
              class="field font-mono"
              type="number"
              step="0.005"
              aria-label="Back Y offset"
              :class="{ 'border-red-500': pageOffsetInvalid(printOffsets.by) }"
            >
          </div>
        </section>

        <section
          v-if="tab === 'printing' && offset"
          class="flex flex-col gap-1.5 border-t border-zinc-200 pt-3 dark:border-zinc-800"
          aria-labelledby="prefs-alignment"
        >
          <h3 id="prefs-alignment" class="text-xs font-medium">Print alignment offset</h3>
          <p class="text-xs text-zinc-500">
            Added to the correction found from the printed marks, to calibrate where this machine cuts relative to where
            its sensor sees. If cuts land left of the print, increase X; above it, increase Y. Inches, up to ±0.5.
          </p>
          <div class="grid grid-cols-2 gap-2">
            <label class="block">
              <span class="field-label">X (in)</span>
              <input
                v-model="offset.x"
                class="field font-mono"
                type="number"
                step="0.002"
                :class="{ 'border-red-500': offsetInvalid(offset.x) }"
              >
            </label>
            <label class="block">
              <span class="field-label">Y (in)</span>
              <input
                v-model="offset.y"
                class="field font-mono"
                type="number"
                step="0.002"
                :class="{ 'border-red-500': offsetInvalid(offset.y) }"
              >
            </label>
          </div>
        </section>

        <section v-if="tab === 'import' && regexes" class="flex flex-col gap-1.5" aria-labelledby="prefs-import">
          <div class="flex items-center justify-between">
            <h3 id="prefs-import" class="text-xs font-medium">Import labels</h3>
            <button
              type="button"
              class="btn px-2 py-1 text-xs"
              :disabled="!bundledImport"
              @click="editImport(bundledImport!)"
            >
              Reset
            </button>
          </div>
          <p class="text-xs text-zinc-500">
            Regular expressions matched, ignoring case, against each SVG element's label (or id). Leave one empty to
            turn it off.
          </p>
          <div class="grid grid-cols-[auto_1fr] items-center gap-x-2 gap-y-1">
            <template v-for="f in REGEX_FIELDS" :key="f.key">
              <label :for="`regex-${f.key}`" class="text-xs text-zinc-500">{{ f.label }}</label>
              <input
                :id="`regex-${f.key}`"
                v-model="regexes[f.key]"
                class="field py-0.5 font-mono text-xs"
                :class="{ 'border-red-500': invalid(regexes[f.key]) }"
                spellcheck="false"
                placeholder="(off)"
                :aria-invalid="invalid(regexes[f.key])"
              >
            </template>
            <label for="masked-bleed" class="text-xs text-zinc-500">Masked bleed (in)</label>
            <input
              id="masked-bleed"
              v-model="bleed"
              class="field py-0.5 font-mono text-xs"
              :class="{ 'border-red-500': bleedInvalid }"
              type="number"
              min="0"
              max="1"
              step="0.005"
              :aria-invalid="bleedInvalid"
            >
          </div>
          <p class="text-xs text-zinc-500">
            A masked print is one image with the art for many pieces. Each cut shape it covers gets its own part of the
            picture, attached to it and reaching past the cut line by the masked bleed (0 to 1 in).
          </p>
        </section>

        <p v-if="tab === 'general' && !inTauri" class="text-xs text-zinc-400">
          Recent files and logs need the desktop app.
        </p>
        <div v-if="tab === 'general' && inTauri" class="flex items-center justify-between">
          <span class="text-xs text-zinc-500">Recent files: {{ recentCount }}</span>
          <button type="button" class="btn px-2 py-1 text-xs" :disabled="!recentCount" @click="clearRecent">
            Clear recent files
          </button>
        </div>

        <section
          v-if="tab === 'general' && logs"
          class="flex flex-col gap-1.5 border-t border-zinc-200 pt-3 dark:border-zinc-800"
          aria-labelledby="prefs-logs"
        >
          <div class="flex items-center justify-between">
            <h3 id="prefs-logs" class="text-xs font-medium">Logs</h3>
            <button type="button" class="btn px-2 py-1 text-xs" @click="openLogs">Open log folder</button>
          </div>
          <p class="text-xs text-zinc-500">
            App actions and device commands and replies are written here, one file per run.
          </p>
          <code
            class="truncate rounded bg-zinc-100 px-1.5 py-0.5 text-[11px] text-zinc-600 select-all dark:bg-zinc-800 dark:text-zinc-300"
            :title="logs.dir"
            >{{
              logs.dir
            }}</code
          >
          <span v-if="logs.file" class="truncate text-[11px] text-zinc-500" :title="logs.file"
            >This run: {{ logs.file.split(/[\\/]/).pop() }}</span
          >
        </section>
      </div>
    </div>

    <template #actions>
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
      <button
        type="button"
        class="btn btn-primary"
        :disabled="bleedInvalid"
        :title="bleedInvalid ? 'Masked bleed must be from 0 to 1 in' : undefined"
        @click="save"
      >
        Save
      </button>
    </template>
  </Modal>
</template>
