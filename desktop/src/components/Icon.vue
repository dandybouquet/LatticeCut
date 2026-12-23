<script setup lang="ts">
/** Small stroke icons (24×24 grid). */
const PATHS = {
  alignLeft: "M4 3v18M8 7h10M8 15h6",
  alignHCenter: "M12 3v18M6 7h12M8 15h8",
  alignRight: "M20 3v18M6 7h10M10 15h6",
  alignTop: "M3 4h18M7 8v10M15 8v6",
  alignVCenter: "M3 12h18M7 6v12M15 8v8",
  alignBottom: "M3 20h18M7 6v10M15 10v6",
  distributeH: "M4 4v16M20 4v16M10 8v8M14 8v8",
  distributeV: "M4 4h16M4 20h16M8 10h8M8 14h8",
  flipH: "M12 3v18M8 7l-5 5 5 5zM16 7l5 5-5 5z",
  flipV: "M3 12h18M7 8l5-5 5 5zM7 16l5 5 5-5z",
  rotateCw: "M20 11a8 8 0 1 1-2.3-5.7M20 4v5h-5",
  rotateCcw: "M4 11a8 8 0 1 0 2.3-5.7M4 4v5h5",
  grid: "M4 4h16v16H4zM4 12h16M12 4v16",
  ruler: "M3 3h18v5H8v13H3zM8 3v3M12 3v3M16 3v3M3 12h3M3 16h3",
  wireframe: "M12 3l8 5v8l-8 5-8-5V8zM12 3v18M4 8l16 8M20 8L4 16",
  fill: "M11 3l8 8-8 8-8-8zM3 11h16M21 15v5",
  magnet: "M6 4v8a6 6 0 0 0 12 0V4M6 8h4M14 8h4",
  fit: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
  zoomIn: "M11 4a7 7 0 1 1 0 14 7 7 0 0 1 0-14zM20 20l-4-4M11 8v6M8 11h6",
  zoomOut: "M11 4a7 7 0 1 1 0 14 7 7 0 0 1 0-14zM20 20l-4-4M8 11h6",
  trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
  folder: "M3 6h6l2 2h10v11H3z",
  chevron: "M9 6l6 6-6 6",
  shape: "M5 5h14v14H5z",
  paperclip: "M16.5 6.5l-7.8 7.8a1.8 1.8 0 0 0 2.5 2.5l8-8a3.5 3.5 0 0 0-5-5l-8 8a5.2 5.2 0 0 0 7.4 7.4l7-7",
  plus: "M12 5v14M5 12h14",
  check: "M5 12.5l4.5 4.5L19 7.5",
  wand: "M4 20L15 9M14 4v3M18 6l-2 2M20 10h-3M9 4l1 1",
  copy: "M8 8h11v11H8zM5 16V5h11",
  layers: "M12 3l9 5-9 5-9-5zM3 13l9 5 9-5",
  lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
  unlock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2",
  warning: "M12 4l9 16H3zM12 10v4M12 17v.5",
} as const;

export type IconName = keyof typeof PATHS;

defineProps<{ name: IconName; size?: number }>();
</script>

<template>
  <svg
    :width="size ?? 16"
    :height="size ?? 16"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path :d="PATHS[name]" />
  </svg>
</template>
