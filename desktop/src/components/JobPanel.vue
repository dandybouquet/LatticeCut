<script setup lang="ts">
import { computed } from "vue";
import type { CutJob } from "../generated/CutJob";
import type { Mat } from "../generated/Mat";
import type { Prompt } from "../generated/Prompt";
import { useDevice } from "../stores/device";
import { useDocument } from "../stores/document";
import Icon from "./Icon.vue";

/** Start/abort controls, step-by-step progress and prompts for the selected mat. */
const props = defineProps<{ job: CutJob | null; mat: Mat | null; jobError: string | null }>();

const doc = useDocument();
const device = useDevice();

/** Whether the running (or last) job is for the mat shown. */
const forThisMat = computed(
  () => device.active?.matId === props.mat?.id && device.active?.layoutId === doc.activeLayoutId,
);
const stage = computed(() => (forThisMat.value ? device.stage : null));
const caps = computed(() => device.session?.capabilities ?? null);

type StepId = "load" | "measure" | "start" | "align" | "cut" | "unload" | "done";
const ALL_STEPS: { id: StepId; label: string }[] = [
  { id: "load", label: "Load mat" },
  { id: "measure", label: "Measure" },
  { id: "start", label: "Start" },
  { id: "align", label: "Print alignment" },
  { id: "cut", label: "Cut" },
  { id: "unload", label: "Unload" },
  { id: "done", label: "Done" },
];
/** The running job (or the one that would run) has print alignment. */
const aligns = computed(
  () => !!(device.running && forThisMat.value ? device.active?.job.alignment : props.job?.alignment),
);
const STEPS = computed(() => ALL_STEPS.filter((s) => s.id !== "align" || aligns.value));

const current = computed<StepId | null>(() => {
  const s = stage.value;
  if (!s) return null;
  switch (s.stage) {
    case "preparing":
      return "load";
    case "measuring":
      return "measure";
    case "aligning":
      return "align";
    case "running":
      return "cut";
    case "unloading":
      return "unload";
    case "done":
      return "done";
    case "waiting":
      return { load_material: "load", press_start: "start", change_tool: "cut", unload_material: "unload" }[
        s.prompt.kind
      ] as StepId;
    default:
      return null;
  }
});
const currentIndex = computed(() => STEPS.value.findIndex((s) => s.id === current.value));
/** The alignment mark being scanned. */
const aligning = computed(() => {
  const s = stage.value;
  if (s?.stage !== "aligning") return null;
  const name = device.active?.job.alignment?.marks[s.mark]?.name;
  return `Scanning mark ${s.mark + 1} of ${s.marks}${name ? ` (${name.toLowerCase()})` : ""}…`;
});
/** Where the last job on this mat found the print, in thousandths. */
const alignment = computed(() => (forThisMat.value ? device.lastAlignment : null));
const signed = (v: number) => `${v >= 0 ? "+" : "−"}${Math.abs(v).toFixed(3)}`;
/** The correction applied to the cut, in words: its shift at the paper's origin, and any turn or scale. */
const applied = computed(() => {
  const m = alignment.value?.applied;
  if (!m) return null;
  const [a, , c, d, , f] = m;
  const parts = [`shifted X ${signed(c)}, Y ${signed(f)} in`];
  const turn = (Math.atan2(d, a) * 180) / Math.PI;
  if (Math.abs(turn) >= 0.01) parts.push(`turned ${turn.toFixed(2)}°`);
  const scale = Math.hypot(a, d);
  if (Math.abs(scale - 1) >= 0.0005) parts.push(`scaled ${(scale * 100).toFixed(2)}%`);
  return parts.join(", ");
});

const TOOL: Record<string, string> = { blade: "blade", scorer: "scoring tool", pen: "pen" };
function promptText(p: Prompt): string {
  switch (p.kind) {
    case "load_material":
      return "Put the mat in the machine and load it, then continue.";
    case "press_start":
      return caps.value?.has_start_button
        ? "Press Start on the machine, or Continue here."
        : "Ready to cut. Continue to start.";
    case "change_tool":
      return `Put the ${TOOL[p.tool]} in ${p.slot}, then continue.`;
    case "unload_material":
      return "Cutting finished. Unload the mat, then continue.";
  }
}

const prompt = computed(() => (stage.value?.stage === "waiting" ? stage.value.prompt : null));
const progress = computed(() => (stage.value?.stage === "running" ? stage.value.progress : null));
const cutting = computed(() => stage.value?.stage === "running");

const canStart = computed(() => device.connected && !device.running && !!props.job && !!props.mat);
const startHint = computed(() => {
  if (!device.connected) return "Connect a device to cut.";
  if (device.running && !forThisMat.value) return `Busy cutting ${device.active?.matName}.`;
  if (props.jobError) return props.jobError;
  if (!props.job) return "Nothing to cut on this mat.";
  return null;
});

function start() {
  if (props.job && props.mat) void device.cut(props.job, doc.activeLayoutId, props.mat.id, props.mat.name);
}
</script>

<template>
  <div class="space-y-3 p-3 text-sm">
    <div v-if="!device.running || !forThisMat" class="space-y-1.5">
      <button type="button" class="btn btn-primary w-full" :disabled="!canStart" @click="start">
        Cut {{ mat?.name ?? "mat" }}<span v-if="mat?.completed" class="text-xs opacity-80"> again</span>
      </button>
      <p v-if="startHint" class="text-[11px] text-zinc-500">{{ startHint }}</p>
    </div>

    <template v-if="stage">
      <ol class="space-y-1" aria-label="Job steps">
        <li
          v-for="(s, i) in STEPS"
          :key="s.id"
          class="flex items-center gap-2 text-xs"
          :aria-current="s.id === current ? 'step' : undefined"
        >
          <span
            class="grid size-5 shrink-0 place-items-center rounded-full text-[10px]"
            :class="
              i < currentIndex || (s.id === 'done' && current === 'done')
                ? 'bg-emerald-500 text-zinc-950'
                : s.id === current
                  ? ['bg-accent-500 text-zinc-950', prompt ? 'blink' : 'ring-2 ring-accent-500/40']
                  : 'bg-zinc-800 text-zinc-500'
            "
          >
            <Icon v-if="i < currentIndex || (s.id === 'done' && current === 'done')" name="check" :size="11" />
            <template v-else>{{ i + 1 }}</template>
          </span>
          <span :class="s.id === current ? 'font-medium text-zinc-100' : 'text-zinc-400'">{{ s.label }}</span>
        </li>
      </ol>

      <p v-if="aligning" role="status" class="text-xs text-zinc-300">{{ aligning }}</p>

      <div v-if="prompt" role="status" class="rounded-lg border border-accent-600 bg-accent-500/10 p-2.5">
        <p class="text-xs text-zinc-200">{{ promptText(prompt) }}</p>
        <button
          type="button"
          class="btn btn-primary mt-2 w-full py-1"
          :disabled="device.busy"
          @click="device.confirm()"
        >
          Continue
        </button>
      </div>

      <div v-if="cutting" class="space-y-1">
        <div
          class="h-2 overflow-hidden rounded bg-zinc-800"
          role="progressbar"
          :aria-valuenow="progress === null ? undefined : Math.round(progress * 100)"
          aria-valuemin="0"
          aria-valuemax="100"
          aria-label="Cut progress"
        >
          <div
            v-if="progress !== null"
            class="h-full bg-accent-500 transition-[width]"
            :style="{ width: `${progress * 100}%` }"
          />
          <div v-else class="indeterminate h-full w-1/3 bg-accent-500" />
        </div>
        <p class="text-[11px] text-zinc-400">
          <template v-if="progress !== null">{{ Math.round(progress * 100) }}%</template>
          <template v-else>Cutting… (this machine doesn't report progress)</template>
        </p>
      </div>

      <details v-if="alignment && !device.running" class="rounded-lg border border-zinc-800 p-2 text-xs" open>
        <summary class="cursor-pointer font-medium">
          Print alignment: off by X {{ signed(alignment.error.x) }}, Y {{ signed(alignment.error.y) }} in
        </summary>
        <table class="mt-1.5 w-full font-mono text-[11px] text-zinc-400">
          <tbody>
            <tr v-for="m in alignment.marks" :key="m.name">
              <td class="font-sans">{{ m.name }}</td>
              <td class="text-right">{{ signed(m.found.x - m.expected.x) }}</td>
              <td class="text-right">{{ signed(m.found.y - m.expected.y) }}</td>
            </tr>
          </tbody>
        </table>
        <p v-if="applied" class="mt-1 text-[11px] text-zinc-500">
          The cut was moved onto the print: {{ applied }}. Nothing was written to the machine.
        </p>
        <p v-else class="mt-1 text-[11px] text-zinc-500">The cut was not corrected.</p>
      </details>

      <p v-if="stage.stage === 'aborted'" class="text-xs text-amber-400">Aborted.</p>
      <p v-if="stage.stage === 'failed'" role="alert" class="text-xs text-red-400">Failed: {{ stage.message }}</p>

      <button
        type="button"
        v-if="device.running && forThisMat"
        class="btn w-full py-1 text-red-300"
        :disabled="device.busy"
        @click="device.abort()"
      >
        Abort
      </button>
    </template>
  </div>
</template>

<style scoped>
.indeterminate {
  animation: slide 1.2s ease-in-out infinite;
}
@keyframes slide {
  from {
    transform: translateX(-100%);
  }
  to {
    transform: translateX(300%);
  }
}
/* The step waiting for the user. */
.blink {
  animation: blink 1s ease-in-out infinite;
}
@keyframes blink {
  50% {
    opacity: 0.25;
  }
}
@media (prefers-reduced-motion: reduce) {
  .blink {
    animation: none;
  }
  .indeterminate {
    animation: none;
    width: 100%;
    opacity: 0.4;
  }
}
</style>
