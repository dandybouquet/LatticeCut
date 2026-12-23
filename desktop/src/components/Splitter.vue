<script setup lang="ts">
/**
 * A vertical drag handle that resizes the side panel next to it. `side` says
 * which side of the handle the panel is on: dragging away from the main area
 * makes the panel narrower.
 */
const props = withDefaults(defineProps<{ side: "left" | "right"; min?: number; max?: number; label?: string }>(), {
  min: 180,
  max: 560,
  label: "Resize panel",
});
const width = defineModel<number>({ required: true });

const clamp = (w: number) => Math.min(props.max, Math.max(props.min, w));

function onPointerDown(e: PointerEvent) {
  if (e.button !== 0) return;
  const el = e.currentTarget as HTMLElement;
  el.setPointerCapture(e.pointerId);
  const startX = e.clientX;
  const startWidth = width.value;
  const sign = props.side === "left" ? 1 : -1;
  const move = (ev: PointerEvent) => {
    width.value = clamp(startWidth + sign * (ev.clientX - startX));
  };
  const up = () => {
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
    el.removeEventListener("pointercancel", up);
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
}

function onKey(e: KeyboardEvent) {
  const step = e.shiftKey ? 64 : 16;
  const grow = props.side === "left" ? "ArrowRight" : "ArrowLeft";
  const shrink = props.side === "left" ? "ArrowLeft" : "ArrowRight";
  if (e.key === grow) width.value = clamp(width.value + step);
  else if (e.key === shrink) width.value = clamp(width.value - step);
  else return;
  e.preventDefault();
}
</script>

<template>
  <!-- biome-ignore lint/a11y/useSemanticElements: a focusable separator; <hr> cannot take focus -->
  <div
    role="separator"
    aria-orientation="vertical"
    :aria-label="label"
    :aria-valuenow="Math.round(width)"
    :aria-valuemin="min"
    :aria-valuemax="max"
    tabindex="0"
    class="group relative z-10 -mx-1 w-2 shrink-0 cursor-col-resize touch-none focus-visible:outline-none"
    @pointerdown="onPointerDown"
    @keydown="onKey"
    @dblclick="width = clamp(side === 'left' ? 272 : 288)"
  >
    <div
      class="absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-zinc-800 transition-colors group-hover:w-0.5 group-hover:bg-accent-500 group-focus-visible:w-0.5 group-focus-visible:bg-accent-500"
    />
  </div>
</template>
