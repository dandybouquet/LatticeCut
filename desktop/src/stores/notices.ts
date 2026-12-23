import { defineStore } from "pinia";
import { ref } from "vue";
import { appLog } from "../bridge";

export interface Notice {
  id: number;
  kind: "info" | "error";
  text: string;
}

/** Short messages shown at the bottom of the window. */
export const useNotices = defineStore("notices", () => {
  const items = ref<Notice[]>([]);
  let next = 1;

  function dismiss(id: number) {
    items.value = items.value.filter((n) => n.id !== id);
  }

  function push(kind: Notice["kind"], text: string, ms = kind === "error" ? 10000 : 5000) {
    appLog(`notice: ${text}`, kind === "error" ? "error" : "info");
    const id = next++;
    items.value = [...items.value, { id, kind, text }];
    setTimeout(() => dismiss(id), ms);
  }

  return {
    items,
    dismiss,
    info: (text: string) => push("info", text),
    error: (text: string) => push("error", text),
  };
});
