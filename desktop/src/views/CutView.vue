<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch, watchEffect } from "vue";
import { useCommands } from "../app/commands";
import { usePanelWidth } from "../app/panels";
import CanvasStage from "../canvas/CanvasStage.vue";
import { matPreviewScene } from "../canvas/scene";
import CanvasToolbar from "../components/CanvasToolbar.vue";
import CutPreview from "../components/CutPreview.vue";
import Icon from "../components/Icon.vue";
import JobPanel from "../components/JobPanel.vue";
import MatBackdrop from "../components/MatBackdrop.vue";
import MatPicker from "../components/MatPicker.vue";
import Splitter from "../components/Splitter.vue";
import type { ToolKind } from "../generated/ToolKind";
import { passLength, travelLength, useJob } from "../model/job";
import { matCutSettings, matSize, outsideMargin, usableArea } from "../model/layout";
import { useDevice } from "../stores/device";
import { useDocument } from "../stores/document";
import { findMaterial, useEditor } from "../stores/editor";

const doc = useDocument();
const editor = useEditor();
const device = useDevice();
onMounted(() => void device.init());

const layout = computed(() => doc.activeLayout);
const mat = computed(() => layout.value?.mats.find((m) => m.id === doc.activeMatId) ?? null);

/** The mat as the layout view shows it, under the job: same border, rulers and grid. */
const size = computed(() =>
  layout.value && mat.value ? matSize(doc.project, layout.value, mat.value, editor.appCutSettings.mat_size) : null,
);
const cutSettings = computed(() =>
  layout.value && mat.value ? matCutSettings(doc.project, layout.value, mat.value, editor.appCutSettings) : null,
);
const paper = computed(() => cutSettings.value?.paper_size ?? editor.appCutSettings.paper_size);
const usable = computed(() => (cutSettings.value ? usableArea(cutSettings.value) : null));
/** Visual border drawn around the mat, inches; matches the layout view. */
const MAT_BORDER = 0.5;
const matArea = computed(() =>
  size.value ? { minX: 0, minY: 0, maxX: size.value.width, maxY: size.value.height } : null,
);
const frame = computed(() => {
  const a = matArea.value;
  return (
    a && { minX: a.minX - MAT_BORDER, minY: a.minY - MAT_BORDER, maxX: a.maxX + MAT_BORDER, maxY: a.maxY + MAT_BORDER }
  );
});
/** The pieces under the cut paths, dimmed; only what prints on the front shows its picture. */
const scene = computed(() => {
  if (!layout.value || !mat.value) return null;
  const s = matPreviewScene(doc.project, layout.value, mat.value, editor.appCutSettings);
  // Back-only print art isn't on the side facing the blade: outline only.
  return {
    ...s,
    shapes: s.shapes.map((sh) => (sh.action === "print_back" ? { ...sh, filled: false, image: null } : sh)),
  };
});

const stage = ref<InstanceType<typeof CanvasStage>>();
watchEffect(() => {
  const s = stage.value;
  editor.stage = s ? { fit: () => s.fit(), zoomBy: (f: number) => s.zoomBy(f) } : null;
});
onBeforeUnmount(() => {
  editor.stage = null;
});
// Show the whole mat when switching mats.
watch(
  () => [doc.activeMatId, doc.activeLayoutId],
  () => requestAnimationFrame(() => requestAnimationFrame(() => stage.value?.fit())),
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

const { job, error, loading, approximate } = useJob(
  () => ({ project: doc.project, layout: layout.value, mat: mat.value }),
  () => editor.appCutSettings,
);

const leftWidth = usePanelWidth("cut.left", 256);
const rightWidth = usePanelWidth("cut.right", 288);
const showTravel = ref(true);
const totalPaths = computed(() => job.value?.passes.reduce((s, p) => s + p.paths.length, 0) ?? 0);
/** Scrubber position: paths shown as done; equals totalPaths when showing all. */
const step = ref(0);
watch(totalPaths, (n) => (step.value = n), { immediate: true });

/** Whether the device's current (or last) job is for the mat shown. */
const deviceOnThisMat = computed(
  () =>
    !!mat.value &&
    device.active?.matId === mat.value.id &&
    device.active?.layoutId === doc.activeLayoutId &&
    device.stage !== null,
);
/** While this mat is being cut, show the job that was sent, not a rebuilt one. */
const shownJob = computed(() => (deviceOnThisMat.value && device.running ? device.active!.job : job.value));
/** Which paths to draw as done: live from the device when it reports it, else the scrubber. */
const previewStep = computed<number | null>(() => {
  const s = deviceOnThisMat.value ? device.stage : null;
  if (s && device.running) {
    if (s.stage === "running" && s.path !== null) return s.path + 1;
    return s.stage === "running" || s.stage === "unloading" || s.stage === "waiting" ? null : 0;
  }
  return step.value >= totalPaths.value ? null : step.value;
});
const head = computed(() => {
  const s = device.session;
  return s?.capabilities.reports_position && s.status.position ? s.status.position : null;
});

const TOOL_NAME: Record<ToolKind, string> = { blade: "Blade", scorer: "Scoring tool", pen: "Pen" };
const fmt = (v: number) => v.toFixed(1);
const preset = computed(() => (job.value ? findMaterial(editor.materials, job.value.material.key) : undefined));

/** Items reaching outside the margin; the job leaves those parts out. */
const overflow = computed(() =>
  layout.value && mat.value ? outsideMargin(doc.project, layout.value, mat.value, editor.appCutSettings).length : 0,
);

/** The last pass the device reported running, to tell which pass a tool change is for. */
const lastPass = ref<number | null>(null);
watch(
  () => (deviceOnThisMat.value ? device.stage : null),
  (s) => {
    if (!s || s.stage === "preparing") lastPass.value = null;
    else if (s.stage === "running") lastPass.value = s.pass;
  },
);

type PassState = "pending" | "active" | "waiting" | "done";
/** Each pass's state in the running (or last) job on this mat. */
const passStates = computed<PassState[]>(() => {
  const passes = shownJob.value?.passes ?? [];
  const s = deviceOnThisMat.value ? device.stage : null;
  const all = (state: PassState) => passes.map(() => state);
  if (!s) return all("pending");
  const upTo = (i: number, state: PassState) =>
    passes.map((_, j): PassState => (j < i ? "done" : j === i ? state : "pending"));
  switch (s.stage) {
    case "running":
      return upTo(s.pass, "active");
    case "waiting": {
      if (s.prompt.kind === "unload_material") return all("done");
      if (s.prompt.kind !== "change_tool") return all("pending");
      const after = lastPass.value ?? -1;
      const tool = s.prompt.tool;
      const next = passes.findIndex((p, i) => i > after && p.tool === tool);
      return upTo(next >= 0 ? next : after + 1, "waiting");
    }
    case "unloading":
    case "done":
      return all("done");
    default:
      return all("pending");
  }
});

/** The print alignment stage's state: before the passes, after Start. */
const alignState = computed<PassState>(() => {
  const s = deviceOnThisMat.value ? device.stage : null;
  if (!s) return "pending";
  switch (s.stage) {
    case "aligning":
      return "active";
    case "running":
    case "unloading":
    case "done":
      return "done";
    case "waiting":
      return s.prompt.kind === "change_tool" || s.prompt.kind === "unload_material" ? "done" : "pending";
    default:
      return "pending";
  }
});
/** The alignment mark being scanned, while aligning. */
const alignMark = computed(() => {
  const s = deviceOnThisMat.value ? device.stage : null;
  return s?.stage === "aligning" ? `${s.mark + 1}/${s.marks}` : null;
});
const alignScans = computed(
  () =>
    (shownJob.value ?? job.value)?.alignment?.marks.reduce((n, m) => n + m.x_scans.length + m.y_scans.length, 0) ?? 0,
);

/** Explains the colors CutPreview draws with; keep in step with its styles. */
const LEGEND: { label: string; title: string; line?: string; dash?: string; dot?: string }[] = [
  { label: "Cut", line: "stroke-accent-500", title: "Blade" },
  { label: "Score", line: "stroke-amber-400", dash: "4 3", title: "Scoring tool" },
  { label: "Draw", line: "stroke-sky-400", title: "Pen" },
  { label: "Travel", line: "stroke-zinc-500", dash: "2 2", title: "Tool-up moves between paths" },
  {
    label: "Alignment scan",
    line: "stroke-red-500",
    dash: "2 2",
    title: "Print alignment marks scanned before cutting",
  },
  { label: "Path start", dot: "fill-white", title: "Where each path begins" },
  { label: "Origin", dot: "fill-fuchsia-500", title: "Machine origin (0, 0)" },
  { label: "Tool head", dot: "fill-amber-300", title: "Live tool position" },
];
</script>

<template>
  <div class="flex h-full flex-col">
    <CanvasToolbar view-only @fit="stage?.fit()" @zoom="(f) => stage?.zoomBy(f)" />
    <div class="flex min-h-0 flex-1">
      <aside class="pane min-h-0 shrink-0" :style="{ width: `${leftWidth}px` }">
        <MatPicker title="Mats to cut" :locked="device.running">
          <template #badge="{ mat: m }">
            <span
              v-if="m.completed"
              class="grid size-5 shrink-0 place-items-center rounded-full bg-emerald-500 text-zinc-950"
              role="img"
              title="Cut"
              aria-label="Cut"
            >
              <Icon name="check" :size="13" />
            </span>
          </template>
        </MatPicker>
      </aside>

      <Splitter v-model="leftWidth" side="left" label="Resize mats panel" />
      <section class="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <p
          v-if="mat && overflow"
          role="status"
          class="mx-4 mt-3 flex items-center gap-1.5 rounded-md border border-amber-700 bg-amber-950/60 px-2 py-1 text-xs text-amber-200"
        >
          <Icon name="warning" :size="14" class="shrink-0" />
          {{ overflow }} item(s) reach outside the margin. Only the parts inside it will be cut.
        </p>
        <div v-if="mat && scene && size && frame" class="relative min-h-0 flex-1">
          <CanvasStage
            ref="stage"
            :scene="scene"
            :frame="frame"
            :grid-area="matArea"
            side="front"
            :paper-width="paper.width"
            readonly
            :filled="editor.showFill && !editor.wireframe"
            :hide-images="editor.wireframe"
            :fill-opacity="0.5"
            :print-opacity="0.5"
            @menu="(e) => editor.openMenu(e, commands.entries(STAGE_MENU))"
          >
            <template #under>
              <MatBackdrop
                :frame="frame"
                :size="size"
                :paper="paper"
                :mat="mat"
                :usable="usable"
                :margin="cutSettings?.margin ?? 0"
                :rulers="editor.showRulers"
              />
            </template>
            <template #over="{ zoom }">
              <CutPreview
                :job="shownJob"
                :show-travel="showTravel"
                :step="previewStep"
                :approximate="approximate"
                :head="head"
                :zoom="zoom"
              />
            </template>
          </CanvasStage>
        </div>
        <ul
          v-if="mat"
          class="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 pb-2 text-xs text-zinc-400"
          aria-label="Legend"
        >
          <li v-for="l in LEGEND" :key="l.label" class="flex items-center gap-1.5" :title="l.title">
            <svg width="22" height="8" aria-hidden="true">
              <line
                v-if="l.line"
                x1="1"
                y1="4"
                x2="21"
                y2="4"
                :class="l.line"
                stroke-width="2"
                :stroke-dasharray="l.dash"
              />
              <circle v-else cx="11" cy="4" r="3.5" :class="l.dot" />
            </svg>
            {{ l.label }}
          </li>
        </ul>
        <div v-else class="grid flex-1 place-items-center text-sm text-zinc-500">Select a mat.</div>
        <div
          v-if="job && totalPaths > 1 && !approximate && !(device.running && deviceOnThisMat)"
          class="flex items-center gap-3 border-t border-zinc-800 px-4 py-2 text-xs text-zinc-400"
        >
          <label class="flex flex-1 items-center gap-2">
            Run order
            <input
              v-model.number="step"
              type="range"
              min="0"
              :max="totalPaths"
              class="flex-1 accent-accent-500"
              aria-label="Show paths up to"
            >
            <span class="w-14 text-right font-mono tabular-nums">{{ step }}/{{ totalPaths }}</span>
          </label>
          <label class="flex items-center gap-1.5">
            <input v-model="showTravel" type="checkbox" class="accent-accent-500">
            Travel moves
          </label>
        </div>
      </section>

      <Splitter v-model="rightWidth" side="right" label="Resize job panel" />
      <aside class="pane min-h-0 shrink-0 overflow-y-auto" :style="{ width: `${rightWidth}px` }">
        <div class="pane-title">Cut</div>
        <JobPanel :job="job" :mat="mat" :job-error="error" />
        <div class="pane-title border-t border-zinc-800">Job</div>
        <div class="space-y-3 p-3 text-sm">
          <p
            v-if="approximate"
            class="rounded border border-amber-900 bg-amber-950/50 px-2 py-1.5 text-xs text-amber-300"
          >
            Browser preview: approximate paths, without run order. The desktop app builds the real job.
          </p>
          <p v-if="loading && !job" class="text-xs text-zinc-500">Building…</p>
          <p
            v-if="error"
            role="alert"
            class="rounded border border-red-900 bg-red-950/50 px-2 py-1.5 text-xs text-red-300"
          >
            {{ error }}
          </p>
          <template v-if="job">
            <dl class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
              <dt class="text-zinc-500">Material</dt>
              <dd class="text-right">
                {{ job.material.name
                }}<span v-if="!approximate" class="text-zinc-500"> · {{ job.material.force }} gf</span>
              </dd>
              <dt class="text-zinc-500">Mat</dt>
              <dd class="text-right font-mono">{{ job.mat_size.width }} × {{ job.mat_size.height }}"</dd>
              <dt class="text-zinc-500">Paper</dt>
              <dd class="text-right font-mono">{{ job.paper_area.width }} × {{ job.paper_area.height }}"</dd>
              <template v-if="!approximate">
                <dt class="text-zinc-500">Travel</dt>
                <dd class="text-right font-mono">{{ fmt(travelLength(job)) }}"</dd>
              </template>
            </dl>
            <p v-if="!approximate && !preset" class="text-[11px] text-amber-400">
              Material isn't in this machine's presets list.
            </p>

            <ol class="space-y-2">
              <li
                v-if="(shownJob ?? job).alignment"
                class="rounded-lg border p-2 transition-colors"
                :class="{
                  'border-zinc-800': alignState === 'pending',
                  'border-accent-500 bg-accent-500/10': alignState === 'active',
                  'border-emerald-700 bg-emerald-500/10': alignState === 'done',
                }"
                :aria-current="alignState === 'active' ? 'step' : undefined"
              >
                <div class="flex items-center gap-2 text-xs font-medium">
                  <span
                    class="grid size-5 place-items-center rounded-full text-[10px]"
                    :class="
                      alignState === 'done'
                        ? 'bg-emerald-500 text-zinc-950'
                        : alignState === 'pending'
                          ? 'bg-zinc-800'
                          : 'bg-accent-500 text-zinc-950'
                    "
                  >
                    <Icon v-if="alignState === 'done'" name="check" :size="11" />
                    <Icon v-else name="fit" :size="11" />
                  </span>
                  Print alignment
                  <span v-if="alignState === 'active'" class="ml-auto text-[11px] font-normal text-accent-300"
                    >Mark {{ alignMark }}</span
                  >
                  <span v-else-if="alignState === 'done'" class="ml-auto text-[11px] font-normal text-emerald-400"
                    >Done</span
                  >
                </div>
                <div class="mt-1 grid grid-cols-2 text-[11px] text-zinc-400">
                  <span>{{ (shownJob ?? job)!.alignment!.marks.length }} mark(s)</span>
                  <span class="text-right">{{ alignScans }} scans</span>
                </div>
              </li>
              <li
                v-for="(pass, i) in (shownJob ?? job).passes"
                :key="i"
                class="rounded-lg border p-2 transition-colors"
                :class="{
                  'border-zinc-800': passStates[i] === 'pending',
                  'border-accent-500 bg-accent-500/10': passStates[i] === 'active',
                  'blink border-accent-500 bg-accent-500/10': passStates[i] === 'waiting',
                  'border-emerald-700 bg-emerald-500/10': passStates[i] === 'done',
                }"
                :aria-current="passStates[i] === 'active' || passStates[i] === 'waiting' ? 'step' : undefined"
              >
                <div class="flex items-center gap-2 text-xs font-medium">
                  <span
                    class="grid size-5 place-items-center rounded-full text-[10px]"
                    :class="
                      passStates[i] === 'done'
                        ? 'bg-emerald-500 text-zinc-950'
                        : passStates[i] === 'pending'
                          ? 'bg-zinc-800'
                          : 'bg-accent-500 text-zinc-950'
                    "
                  >
                    <Icon v-if="passStates[i] === 'done'" name="check" :size="11" />
                    <template v-else>{{ i + 1 }}</template>
                  </span>
                  {{ TOOL_NAME[pass.tool] }}
                  <span v-if="passStates[i] === 'waiting'" class="ml-auto text-[11px] font-normal text-accent-300"
                    >Insert tool</span
                  >
                  <span v-else-if="passStates[i] === 'active'" class="ml-auto text-[11px] font-normal text-accent-300"
                    >Running</span
                  >
                  <span v-else-if="passStates[i] === 'done'" class="ml-auto text-[11px] font-normal text-emerald-400"
                    >Done</span
                  >
                </div>
                <div class="mt-1 grid grid-cols-2 text-[11px] text-zinc-400">
                  <span>{{ pass.paths.length }} path(s)</span>
                  <span class="text-right font-mono">{{ fmt(passLength(pass)) }}"</span>
                </div>
              </li>
            </ol>
          </template>
          <p v-if="!job && !error && !loading && mat" class="text-xs text-zinc-500">Nothing to cut.</p>
        </div>
      </aside>
    </div>
  </div>
</template>

<style scoped>
/* A pass waiting for the user to put its tool in. */
.blink {
  animation: blink 1s ease-in-out infinite;
}
@keyframes blink {
  50% {
    border-color: transparent;
    background-color: transparent;
  }
}
@media (prefers-reduced-motion: reduce) {
  .blink {
    animation: none;
  }
}
</style>
