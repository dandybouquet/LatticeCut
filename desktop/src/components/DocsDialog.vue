<script setup lang="ts">
import { marked } from "marked";
import { computed, ref } from "vue";
import Modal from "./Modal.vue";

/** Help > Documentation: the repo's `docs/` folder, bundled at build time. */
const emit = defineEmits<{ close: [] }>();

const sources = import.meta.glob("../../../docs/**/*.md", { query: "?raw", import: "default", eager: true }) as Record<
  string,
  string
>;

/** Pages by path inside `docs/`, index first. */
const pages = Object.entries(sources)
  .map(([key, text]) => {
    const path = key.replace(/^.*?\/docs\//, "");
    const title = /^#\s+(.+)$/m.exec(text)?.[1]?.trim() ?? path;
    return { path, title, text };
  })
  .sort((a, b) => (a.path === "index.md" ? -1 : b.path === "index.md" ? 1 : a.path.localeCompare(b.path)));

const current = ref(pages[0]?.path ?? "");
const page = computed(() => pages.find((p) => p.path === current.value));
const html = computed(() => (page.value ? (marked.parse(page.value.text, { async: false }) as string) : ""));
const body = ref<HTMLElement>();

/** Links to other docs pages open here; others are ignored (no navigation away from the app). */
function onClick(e: MouseEvent) {
  const a = (e.target as Element).closest("a");
  if (!a) return;
  e.preventDefault();
  const href = a.getAttribute("href") ?? "";
  if (href.startsWith("#")) {
    body.value?.querySelector(`[id="${CSS.escape(href.slice(1))}"]`)?.scrollIntoView();
    return;
  }
  const dir = current.value.includes("/") ? current.value.slice(0, current.value.lastIndexOf("/") + 1) : "";
  const target = (dir + href.split("#")[0]).replace(/[^/]+\/\.\.\//g, "");
  if (pages.some((p) => p.path === target)) {
    current.value = target;
    body.value?.scrollTo(0, 0);
  }
}

marked.use({
  renderer: {
    heading({ tokens, depth, text }) {
      const id = text
        .toLowerCase()
        .replace(/[^\w]+/g, "-")
        .replace(/^-|-$/g, "");
      return `<h${depth} id="${id}">${this.parser.parseInline(tokens)}</h${depth}>`;
    },
  },
});
</script>

<template>
  <Modal title="Documentation" wide @close="emit('close')">
    <div class="-m-4 flex h-[72vh]">
      <nav
        class="w-52 shrink-0 overflow-y-auto border-r border-zinc-200 py-2 dark:border-zinc-800"
        aria-label="Documentation pages"
      >
        <button
          type="button"
          v-for="p in pages"
          :key="p.path"
          class="block w-full truncate px-3 py-1 text-left text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800"
          :class="{ 'bg-accent-500/15 font-medium': p.path === current }"
          :aria-current="p.path === current ? 'page' : undefined"
          :title="p.path"
          @click="current = p.path"
        >
          {{ p.title }}
          <span class="block truncate text-[11px] font-normal text-zinc-400">{{ p.path }}</span>
        </button>
        <p v-if="!pages.length" class="px-3 text-xs text-zinc-400">No documentation bundled.</p>
      </nav>
      <!-- eslint-disable-next-line vue/no-v-html -- the app's own bundled docs -->
      <!-- biome-ignore lint/a11y/useKeyWithClickEvents: only intercepts clicks on links, which Enter already activates -->
      <article ref="body" class="docs min-w-0 flex-1 overflow-y-auto px-6 py-4" @click="onClick" v-html="html" />
    </div>
    <template #actions>
      <button type="button" class="btn" @click="emit('close')">Close</button>
    </template>
  </Modal>
</template>

<style scoped>
.docs :deep(h1) {
  font-size: 1.5rem;
  font-weight: 600;
  margin: 0 0 0.75rem;
}
.docs :deep(h2) {
  font-size: 1.2rem;
  font-weight: 600;
  margin: 1.5rem 0 0.5rem;
}
.docs :deep(h3) {
  font-size: 1rem;
  font-weight: 600;
  margin: 1.25rem 0 0.4rem;
}
.docs :deep(h4) {
  font-weight: 600;
  margin: 1rem 0 0.3rem;
}
.docs :deep(p),
.docs :deep(ul),
.docs :deep(ol),
.docs :deep(pre),
.docs :deep(table),
.docs :deep(blockquote) {
  margin: 0 0 0.75rem;
  line-height: 1.55;
}
.docs :deep(ul) {
  list-style: disc;
  padding-left: 1.4rem;
}
.docs :deep(ol) {
  list-style: decimal;
  padding-left: 1.4rem;
}
.docs :deep(a) {
  color: var(--color-accent-600);
  text-decoration: underline;
  cursor: pointer;
}
.docs :deep(code) {
  font-size: 0.85em;
  background: rgb(127 127 127 / 0.15);
  padding: 0.05rem 0.3rem;
  border-radius: 0.25rem;
}
.docs :deep(pre) {
  background: rgb(127 127 127 / 0.12);
  padding: 0.6rem 0.8rem;
  border-radius: 0.4rem;
  overflow-x: auto;
}
.docs :deep(pre code) {
  background: none;
  padding: 0;
}
.docs :deep(table) {
  border-collapse: collapse;
  font-size: 0.85rem;
}
.docs :deep(th),
.docs :deep(td) {
  border: 1px solid rgb(127 127 127 / 0.3);
  padding: 0.25rem 0.5rem;
  text-align: left;
  vertical-align: top;
}
.docs :deep(blockquote) {
  border-left: 3px solid rgb(127 127 127 / 0.4);
  padding-left: 0.75rem;
  color: rgb(127 127 127);
}
</style>
