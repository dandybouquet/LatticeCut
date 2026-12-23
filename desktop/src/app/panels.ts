import { type Ref, ref, watch } from "vue";

const PREFIX = "latticecut.panel.";

/** A side-panel width in pixels, remembered per panel in local storage. */
export function usePanelWidth(key: string, initial: number): Ref<number> {
  let start = initial;
  try {
    const saved = Number(localStorage.getItem(PREFIX + key));
    if (saved > 0) start = saved;
  } catch {
    // Storage unavailable: use the default.
  }
  const width = ref(start);
  watch(width, (w) => {
    try {
      localStorage.setItem(PREFIX + key, String(Math.round(w)));
    } catch {
      // Not persisted; fine.
    }
  });
  return width;
}
