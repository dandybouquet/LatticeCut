<script setup lang="ts">
import { computed } from "vue";
import { useActions } from "../app/actions";
import { withKey } from "../app/commands";
import { useEditor } from "../stores/editor";
import Icon, { type IconName } from "./Icon.vue";

defineProps<{
  /** Show the keep-proportions toggle (views that resize). */
  lockToggle?: boolean;
  /** Only the display and zoom controls, for views that don't edit (print, cut). */
  viewOnly?: boolean;
}>();
const emit = defineEmits<{ fit: []; zoom: [factor: number] }>();

const editor = useEditor();
const actions = useActions();
const count = computed(() => editor.scene?.selected.length ?? 0);
const canFlip = computed(() => editor.scene?.canFlip ?? false);

const GRID_SIZES = [
  { label: '1/8"', value: 0.125 },
  { label: '1/4"', value: 0.25 },
  { label: '1/2"', value: 0.5 },
  { label: '1"', value: 1 },
];

type Button = { icon: IconName; title: string; key?: string; run: () => void; min: number; flips?: boolean };
const groups: Button[][] = [
  [
    { icon: "alignLeft", title: "Align left", run: () => actions.align("left"), min: 2 },
    { icon: "alignHCenter", title: "Align centers horizontally", run: () => actions.align("hcenter"), min: 2 },
    { icon: "alignRight", title: "Align right", run: () => actions.align("right"), min: 2 },
    { icon: "alignTop", title: "Align top", run: () => actions.align("top"), min: 2 },
    { icon: "alignVCenter", title: "Align centers vertically", run: () => actions.align("vcenter"), min: 2 },
    { icon: "alignBottom", title: "Align bottom", run: () => actions.align("bottom"), min: 2 },
  ],
  [
    { icon: "distributeH", title: "Distribute horizontally", run: () => actions.distribute("x"), min: 3 },
    { icon: "distributeV", title: "Distribute vertically", run: () => actions.distribute("y"), min: 3 },
  ],
  [
    { icon: "flipH", title: "Flip horizontally", key: "H", run: () => actions.flip("horizontal"), min: 1, flips: true },
    { icon: "flipV", title: "Flip vertically", key: "V", run: () => actions.flip("vertical"), min: 1, flips: true },
    { icon: "rotateCcw", title: "Rotate 90° counter-clockwise", key: "Ctrl+[", run: () => actions.rotate(-90), min: 1 },
    { icon: "rotateCw", title: "Rotate 90° clockwise", key: "Ctrl+]", run: () => actions.rotate(90), min: 1 },
  ],
];
</script>

<template>
  <div
    class="flex flex-wrap items-center gap-1 border-b border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900"
  >
    <template v-for="(group, gi) in viewOnly ? [] : groups" :key="gi">
      <div class="flex">
        <button
          type="button"
          v-for="b in group"
          :key="b.icon"
          class="tool"
          :title="withKey(b.title, b.key)"
          :aria-label="b.title"
          :disabled="count < b.min || (b.flips && !canFlip)"
          @click="b.run"
        >
          <Icon :name="b.icon" />
        </button>
      </div>
      <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
    </template>

    <button
      type="button"
      class="tool"
      :class="{ 'tool-on': editor.showGrid }"
      title="Show grid (G)"
      aria-label="Show grid"
      :aria-pressed="editor.showGrid"
      @click="editor.showGrid = !editor.showGrid"
    >
      <Icon name="grid" />
    </button>
    <label class="flex items-center gap-1 text-xs text-zinc-500" title="Grid size">
      <select
        v-model.number="editor.gridSize"
        class="rounded border border-zinc-300 bg-transparent px-1 py-0.5 text-xs dark:border-zinc-700"
      >
        <option v-for="g in GRID_SIZES" :key="g.value" :value="g.value">{{ g.label }}</option>
      </select>
    </label>
    <button
      v-if="!viewOnly"
      type="button"
      class="tool"
      :class="{ 'tool-on': editor.snapGrid }"
      title="Snap to grid"
      aria-label="Snap to grid"
      :aria-pressed="editor.snapGrid"
      @click="editor.snapGrid = !editor.snapGrid"
    >
      <Icon name="magnet" />
      <span class="text-[10px]">grid</span>
    </button>
    <button
      v-if="!viewOnly"
      type="button"
      class="tool"
      :class="{ 'tool-on': editor.snapObjects }"
      title="Snap to objects"
      aria-label="Snap to objects"
      :aria-pressed="editor.snapObjects"
      @click="editor.snapObjects = !editor.snapObjects"
    >
      <Icon name="magnet" />
      <span class="text-[10px]">objects</span>
    </button>

    <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
    <button
      type="button"
      class="tool"
      :class="{ 'tool-on': editor.showRulers }"
      title="Show rulers (Ctrl+R)"
      aria-label="Show rulers"
      :aria-pressed="editor.showRulers"
      @click="editor.showRulers = !editor.showRulers"
    >
      <Icon name="ruler" />
    </button>
    <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
    <button
      type="button"
      class="tool"
      :class="{ 'tool-on': editor.wireframe }"
      title="Wireframe: draw outlines only (W)"
      aria-label="Wireframe"
      :aria-pressed="editor.wireframe"
      @click="editor.wireframe = !editor.wireframe"
    >
      <Icon name="wireframe" />
    </button>
    <button
      type="button"
      class="tool"
      :class="{ 'tool-on': editor.showFill }"
      :disabled="editor.wireframe"
      title="Show fill (F)"
      aria-label="Show fill"
      :aria-pressed="editor.showFill"
      @click="editor.showFill = !editor.showFill"
    >
      <Icon name="fill" />
    </button>

    <template v-if="lockToggle && !viewOnly">
      <div class="mx-1 h-5 w-px bg-zinc-200 dark:bg-zinc-700" />
      <button
        type="button"
        class="tool"
        :class="{ 'tool-on': editor.lockRatio }"
        title="Keep proportions when resizing (L)"
        aria-label="Keep proportions"
        :aria-pressed="editor.lockRatio"
        @click="editor.lockRatio = !editor.lockRatio"
      >
        <Icon :name="editor.lockRatio ? 'lock' : 'unlock'" />
      </button>
    </template>

    <!-- View-specific controls (e.g. the layout view's placement fields). -->
    <slot />

    <div class="ml-auto flex">
      <button
        type="button"
        class="tool"
        title="Zoom out (Ctrl+-)"
        aria-label="Zoom out"
        @click="emit('zoom', 1 / 1.25)"
      >
        <Icon name="zoomOut" />
      </button>
      <button type="button" class="tool" title="Zoom in (Ctrl+=)" aria-label="Zoom in" @click="emit('zoom', 1.25)">
        <Icon name="zoomIn" />
      </button>
      <button type="button" class="tool" title="Fit to view (Home)" aria-label="Fit to view" @click="emit('fit')">
        <Icon name="fit" />
      </button>
    </div>
  </div>
</template>
