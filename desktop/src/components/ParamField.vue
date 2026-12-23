<script setup lang="ts">
import type { ParamSpec } from "../generated/ParamSpec";

/** One driver-described input: a connect-form field or a control's input. */
defineProps<{ spec: ParamSpec; inputClass?: string }>();
const value = defineModel<string>({ default: "" });
</script>

<template>
  <label class="flex items-center gap-1.5 text-xs whitespace-nowrap text-zinc-500" :title="spec.help ?? undefined">
    {{ spec.label }}
    <select v-if="spec.kind.type === 'choice'" v-model="value" class="field w-auto py-0.5 text-xs">
      <option v-for="o in spec.kind.options" :key="o" :value="o">{{ o }}</option>
    </select>
    <input
      v-else
      v-model="value"
      class="field py-0.5 text-xs"
      :class="inputClass ?? 'w-48'"
      :type="spec.kind.type === 'secret' ? 'password' : 'text'"
      :placeholder="spec.kind.type === 'file' ? 'Path to file' : (spec.help ?? '')"
      :required="spec.required"
    >
  </label>
</template>
