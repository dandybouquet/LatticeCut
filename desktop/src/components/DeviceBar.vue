<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { getSettings, inTauri } from "../bridge";
import type { DeviceInfo } from "../generated/DeviceInfo";
import type { ParamSpec } from "../generated/ParamSpec";
import type { SavedDevice } from "../generated/SavedDevice";
import { useDevice } from "../stores/device";
import ParamField from "./ParamField.vue";

/** Device picker and connect form, or the connected device's live status; sits in the window header. */
const device = useDevice();

const selectedKey = ref("");
const params = reactive<Record<string, string>>({});
const keyOf = (d: DeviceInfo) => `${d.driver}/${d.id}`;
const selected = computed(() => device.devices.find((d) => keyOf(d) === selectedKey.value) ?? null);
const driver = computed(() => device.drivers.find((d) => d.id === selected.value?.driver) ?? null);
/** Whether a field applies, e.g. a key only when encryption is on. */
const shown = (p: ParamSpec) => !p.shown_when || params[p.shown_when.key] === p.shown_when.value;
const fields = computed(() => (driver.value?.params ?? []).filter(shown));
/** A shown required field is empty. */
const missing = computed(() => fields.value.some((p) => p.required && !params[p.key]?.trim()));

/** The device connected to last time, with its connect form (key included). */
const saved = ref<SavedDevice | null>(null);
onMounted(async () => {
  if (inTauri) saved.value = (await getSettings().catch(() => null))?.last_device ?? null;
});

// Pick the device used last time if it is listed, else the first one.
watch(
  [() => device.devices, saved],
  ([list, last]) => {
    const remembered = last && list.find((d) => d.driver === last.driver && d.id === last.id);
    if (remembered && !device.connected && selectedKey.value !== keyOf(remembered)) {
      selectedKey.value = keyOf(remembered);
    } else if (!selected.value && list.length) {
      selectedKey.value = keyOf(list[0]);
    }
  },
  { immediate: true },
);
// Fill the form from last time once, when that device is selected.
watch([driver, saved], ([d, last]) => {
  if (!d || !last || last.driver !== d.id || selected.value?.id !== last.id) return;
  for (const p of d.params) {
    const v = last.params[p.key];
    if (v !== undefined) params[p.key] = v;
  }
  saved.value = null;
});
watch(driver, (d) => {
  for (const p of d?.params ?? []) {
    if (!(p.key in params)) params[p.key] = p.kind.type === "choice" ? (p.kind.options[0] ?? "") : "";
  }
});

const status = computed(() => device.session?.status ?? null);
const caps = computed(() => device.session?.capabilities ?? null);
const MATERIAL: Record<string, string> = {
  empty: "No mat",
  loading: "Loading mat",
  loaded: "Mat loaded",
  measuring: "Measuring",
  unloading: "Unloading",
};
const TOOL: Record<string, string> = { blade: "Blade", scorer: "Scoring tool", pen: "Pen" };
const CHIP = "rounded bg-zinc-200 px-1.5 py-0.5 text-[11px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300";

function connect() {
  // Only the fields that apply; a hidden key isn't sent.
  if (selected.value)
    void device.connect(selected.value, Object.fromEntries(fields.value.map((p) => [p.key, params[p.key] ?? ""])));
}
</script>

<template>
  <div class="flex min-w-0 flex-wrap items-center justify-end gap-x-2 gap-y-1 text-sm">
    <template v-if="!device.session">
      <span
        class="size-2 shrink-0 rounded-full bg-zinc-400 dark:bg-zinc-600"
        role="img"
        title="Not connected"
        aria-label="Not connected"
      />
      <select
        v-model="selectedKey"
        class="field w-auto max-w-64 truncate py-0.5 text-xs"
        aria-label="Device"
        :title="device.preview ? 'Browser preview: in-page simulator' : undefined"
      >
        <option v-if="!device.devices.length" value="" disabled>No devices found</option>
        <option v-for="d in device.devices" :key="keyOf(d)" :value="keyOf(d)">
          {{ d.label }} — {{ device.drivers.find((x) => x.id === d.driver)?.name ?? d.driver }}
        </option>
      </select>
      <button type="button" class="tool text-xs" title="Search for devices" @click="device.refresh()">Refresh</button>
      <ParamField v-for="p in fields" :key="p.key" v-model="params[p.key]" :spec="p" />
      <button
        type="button"
        class="btn btn-primary px-3 py-0.5 text-xs"
        :disabled="!selected || device.busy || missing"
        @click="connect"
      >
        Connect
      </button>
    </template>

    <template v-else>
      <span
        class="size-2 rounded-full"
        :class="status?.connection === 'connected' ? 'bg-emerald-500' : 'bg-red-500'"
        aria-hidden="true"
      />
      <span class="font-medium">{{ device.session.info.label }}</span>
      <span :class="CHIP">{{ MATERIAL[status?.material ?? "empty"] }}</span>
      <span :class="[CHIP, status?.motion === 'busy' ? '!bg-accent-500/20 !text-accent-500' : '']">
        {{ status?.motion === "busy" ? "Working" : "Idle" }}
      </span>
      <span v-if="status?.tool" :class="CHIP">{{ TOOL[status.tool] }}</span>
      <span
        v-if="caps?.reports_position && status?.position"
        class="font-mono text-xs text-zinc-500 tabular-nums"
        title="Tool position on the mat"
      >
        X {{ status.position.x.toFixed(2) }} · Y {{ status.position.y.toFixed(2) }} in
      </span>
      <span v-else-if="caps && !caps.reports_position" class="text-[11px] text-zinc-500">No position feedback</span>
      <span v-if="status?.error" class="text-xs text-red-500">{{ status.error }}</span>
      <button
        type="button"
        class="btn px-3 py-0.5 text-xs"
        :disabled="device.running || device.busy"
        title="Disconnect"
        @click="device.disconnect()"
      >
        Disconnect
      </button>
    </template>
  </div>
</template>
