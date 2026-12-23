import { expect, it, vi } from "vitest";
import { computed } from "vue";

vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: vi.fn(),
  convertFileSrc: (path: string) => `http://asset.localhost/${encodeURIComponent(path)}`,
}));

import { imageSrc, reloadLinkedImages } from "./bridge";

it("gives linked images a new URL on each reload and leaves embedded ones alone", () => {
  const linked = computed(() => imageSrc("C:/art/a.png"));
  const embedded = computed(() => imageSrc("data:image/png;base64,AA"));
  const urls = [linked.value];
  for (let i = 0; i < 2; i++) {
    reloadLinkedImages();
    urls.push(linked.value);
  }
  expect(new Set(urls).size).toBe(3);
  expect(new Set(urls.map((u) => new URL(u).pathname)).size).toBe(1);
  expect(embedded.value).toBe("data:image/png;base64,AA");
});
