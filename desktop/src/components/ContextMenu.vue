<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { type MenuEntry, useEditor } from "../stores/editor";
import Icon from "./Icon.vue";

/** The open right-click menu (`editor.contextMenu`), kept on screen. */
const editor = useEditor();
const el = ref<HTMLDivElement>();
const pos = ref({ x: 0, y: 0 });
/** Index of the entry whose submenu is open, if any. */
const openSub = ref<number | null>(null);
/** Submenus open to the left when there is no room on the right. */
const subLeft = ref(false);

watch(
  () => editor.contextMenu,
  async (menu) => {
    if (!menu) return;
    openSub.value = null;
    pos.value = { x: menu.x, y: menu.y };
    await nextTick();
    const r = el.value?.getBoundingClientRect();
    if (!r) return;
    pos.value = {
      x: Math.max(4, Math.min(menu.x, window.innerWidth - r.width - 4)),
      y: Math.max(4, Math.min(menu.y, window.innerHeight - r.height - 4)),
    };
    subLeft.value = pos.value.x + 2 * r.width > window.innerWidth;
    el.value?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  },
);

function close() {
  editor.contextMenu = null;
}

function pick(entry: Exclude<MenuEntry, null>, i?: number) {
  if (entry.submenu) {
    if (i !== undefined) void openSubmenu(i, true);
    return;
  }
  close();
  entry.run();
}

/** Opens entry `i`'s submenu, moving the focus into it when asked (keyboard). */
async function openSubmenu(i: number, focus: boolean) {
  openSub.value = i;
  if (!focus) return;
  await nextTick();
  el.value?.querySelector<HTMLButtonElement>(`[data-submenu="${i}"] button:not(:disabled)`)?.focus();
}

function onPointerDown(e: PointerEvent) {
  if (editor.contextMenu && !el.value?.contains(e.target as globalThis.Node)) close();
}

function onKeyDown(e: KeyboardEvent) {
  if (!editor.contextMenu) return;
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    close();
    return;
  }
  const active = document.activeElement as HTMLElement | null;
  const inSub = active?.closest<HTMLElement>("[data-submenu]");
  if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
    e.preventDefault();
    e.stopPropagation();
    const parent = active?.closest<HTMLElement>("[data-parent]");
    if (e.key === "ArrowRight" && parent && !inSub) void openSubmenu(Number(parent.dataset.parent), true);
    if (e.key === "ArrowLeft" && inSub) {
      const i = Number(inSub.dataset.submenu);
      openSub.value = null;
      el.value?.querySelector<HTMLButtonElement>(`[data-parent="${i}"] > button`)?.focus();
    }
    return;
  }
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  e.preventDefault();
  e.stopPropagation();
  // Within the open submenu, or the top level.
  const scope = inSub ?? el.value;
  const buttons = [
    ...(scope?.querySelectorAll<HTMLButtonElement>(
      ":scope > * > button:not(:disabled), :scope > button:not(:disabled)",
    ) ?? []),
  ];
  const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const next = e.key === "ArrowDown" ? (i + 1) % buttons.length : (i - 1 + buttons.length) % buttons.length;
  buttons[next]?.focus();
}

onMounted(() => {
  window.addEventListener("pointerdown", onPointerDown, true);
  window.addEventListener("keydown", onKeyDown, true);
  window.addEventListener("blur", close);
  window.addEventListener("resize", close);
});
onBeforeUnmount(() => {
  window.removeEventListener("pointerdown", onPointerDown, true);
  window.removeEventListener("keydown", onKeyDown, true);
  window.removeEventListener("blur", close);
  window.removeEventListener("resize", close);
});
</script>

<template>
  <div
    v-if="editor.contextMenu"
    ref="el"
    role="menu"
    class="fixed z-50 min-w-48 rounded-lg border border-zinc-200 bg-white py-1 text-sm shadow-lg dark:border-zinc-700 dark:bg-zinc-900"
    :style="{ left: `${pos.x}px`, top: `${pos.y}px` }"
    @contextmenu.prevent
  >
    <template v-for="(entry, i) in editor.contextMenu.entries" :key="i">
      <hr v-if="!entry" class="my-1 h-px border-0 bg-zinc-200 dark:bg-zinc-700">
      <!-- biome-ignore lint/a11y/noStaticElementInteractions: hover opens the submenu; ArrowRight does from the keyboard -->
      <div
        v-else
        class="relative"
        :data-parent="entry.submenu ? i : undefined"
        @mouseenter="openSub = entry.submenu ? i : null"
      >
        <button
          type="button"
          role="menuitem"
          class="flex w-full items-center gap-2 px-2 py-1 text-left outline-none hover:bg-accent-500/15 focus:bg-accent-500/15 disabled:opacity-40 disabled:hover:bg-transparent"
          :class="{ 'bg-accent-500/15': openSub === i }"
          :disabled="entry.disabled"
          :aria-haspopup="entry.submenu ? 'menu' : undefined"
          :aria-expanded="entry.submenu ? openSub === i : undefined"
          @click="pick(entry, i)"
        >
          <span class="grid size-4 shrink-0 place-items-center"
            ><Icon v-if="entry.checked" name="check" :size="13" /></span
          >
          <span class="flex-1">{{ entry.label }}</span>
          <span v-if="entry.shortcut" class="pl-4 text-xs text-zinc-400">{{ entry.shortcut }}</span>
          <Icon v-if="entry.submenu" name="chevron" :size="13" class="text-zinc-400" />
        </button>
        <div
          v-if="entry.submenu && openSub === i && !entry.disabled"
          role="menu"
          :data-submenu="i"
          class="absolute top-0 z-50 max-h-80 min-w-40 overflow-y-auto rounded-lg border border-zinc-200 bg-white py-1 shadow-lg dark:border-zinc-700 dark:bg-zinc-900"
          :class="subLeft ? 'right-full mr-0.5' : 'left-full ml-0.5'"
        >
          <template v-for="(sub, j) in entry.submenu" :key="j">
            <hr v-if="!sub" class="my-1 h-px border-0 bg-zinc-200 dark:bg-zinc-700">
            <button
              type="button"
              v-else
              role="menuitem"
              class="flex w-full items-center gap-2 px-3 py-1 text-left outline-none hover:bg-accent-500/15 focus:bg-accent-500/15 disabled:opacity-40 disabled:hover:bg-transparent"
              :disabled="sub.disabled"
              @click="pick(sub)"
            >
              <span class="flex-1 truncate">{{ sub.label }}</span>
            </button>
          </template>
        </div>
      </div>
    </template>
  </div>
</template>
