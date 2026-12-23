import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useEditor } from "../stores/editor";

/**
 * Alt + hover over a list row sets `editor.peekId` to the row's id (from the
 * nearest `[data-id]`), so the stage can fade everything else, like
 * Inkscape. It clears when Alt is released, the pointer leaves the list, or
 * the window loses focus. Bind the returned handlers on the list.
 */
export function usePeek() {
  const editor = useEditor();
  const hoverId = ref<string | null>(null);
  const altDown = ref(false);
  const peek = computed(() => (altDown.value ? hoverId.value : null));

  function onPointerMove(e: PointerEvent) {
    hoverId.value = (e.target as Element).closest<HTMLElement>("[data-id]")?.dataset.id ?? null;
    altDown.value = e.altKey;
  }

  function onPointerLeave() {
    hoverId.value = null;
  }

  function onAltKey(e: KeyboardEvent) {
    if (e.key !== "Alt") return;
    altDown.value = e.type === "keydown";
    // Keep a lone Alt tap from moving focus to the window menu while previewing.
    if (hoverId.value) e.preventDefault();
  }

  function onBlur() {
    altDown.value = false;
  }

  // Only on change, so another list's peek isn't cleared by this one staying idle.
  watch(peek, (id) => {
    editor.peekId = id;
  });

  onMounted(() => {
    window.addEventListener("keydown", onAltKey);
    window.addEventListener("keyup", onAltKey);
    window.addEventListener("blur", onBlur);
  });
  onBeforeUnmount(() => {
    window.removeEventListener("keydown", onAltKey);
    window.removeEventListener("keyup", onAltKey);
    window.removeEventListener("blur", onBlur);
    if (peek.value) editor.peekId = null;
  });

  return { onPointerMove, onPointerLeave };
}
