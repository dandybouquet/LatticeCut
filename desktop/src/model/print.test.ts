import { describe, expect, it, vi } from "vitest";
import { apply, type Matrix } from "../geometry/matrix";
import { layoutGeometry } from "./layout";
import {
  allMatPages,
  itemSvg,
  outlineClipId,
  type PrintItem,
  pageShift,
  pageSvg,
  paintImages,
  pdfPages,
  printDocument,
  printItems,
  printsOn,
} from "./print";
import { demoProject } from "./project";

describe("print then cut", () => {
  it("prints each action on its sides", () => {
    expect([printsOn("print", "front"), printsOn("print", "back")]).toEqual([true, true]);
    expect([printsOn("print_front", "front"), printsOn("print_front", "back")]).toEqual([true, false]);
    expect([printsOn("print_back", "front"), printsOn("print_back", "back")]).toEqual([false, true]);
    expect(printsOn("cut", "front")).toBe(false);
  });

  // The demo's red mat has a 1.5" "Label" (print) at x 6..7.5 and a 0.8"
  // "Back mark" (print_back) at x 6..6.8, on 12" paper.
  const project = demoProject();
  const layout = project.layouts[0];
  const placed = [...layoutGeometry(project, layout).values()];
  const red = layout.mats[0].id;
  const paper = { width: 12, height: 12 };

  it("puts front items where they are on the mat", () => {
    const front = printItems(placed, red, "front", paper);
    expect(front.map((i) => i.key.split("/").length)).toEqual([2]);
    expect(apply(front[0].matrix, { x: 0, y: 0 })).toEqual({ x: 6, y: 1 });
  });

  it("mirrors the back: print art flips, print_back art reads correctly", () => {
    const back = printItems(placed, red, "back", paper);
    expect(back).toHaveLength(2);
    const [label, mark] = [back.find((i) => i.image)!, back.find((i) => !i.image)!];
    // Label: its left edge (x 6) lands at 12 - 6, drawn mirrored.
    expect(label.matrix[0]).toBe(-1);
    expect(apply(label.matrix, { x: 0, y: 0 }).x).toBeCloseTo(6);
    // Mark: mirrored in place (x 6..6.8 → 5.2..6) but not flipped.
    expect(mark.matrix[0]).toBe(1);
    expect(apply(mark.matrix, { x: 0, y: 0 }).x).toBeCloseTo(5.2);
  });

  it("builds one page per side at real size", () => {
    const html = printDocument("Mat 1", paper, [
      { side: "front", items: printItems(placed, red, "front", paper), margin: 0.125 },
      { side: "back", items: printItems(placed, red, "back", paper), margin: 0.125 },
    ]);
    expect(html).toContain("@page { size: 12in 12in; margin: 0; }");
    expect(html.match(/class="page"/g)).toHaveLength(2);
    expect(html).not.toContain("translate(");
  });

  it("shifts each side against the printer's offset, as seen from the front", () => {
    // A back printing 0.15" right of the front (seen from the front) is
    // corrected with back x = -0.15: drawn 0.15" further right on the
    // back page, which is left as seen from the front.
    const offsets = { front: { x: 0.02, y: -0.01 }, back: { x: -0.15, y: 0.05 } };
    expect(pageShift("front", offsets)).toEqual({ x: 0.02, y: -0.01 });
    expect(pageShift("back", offsets)).toEqual({ x: 0.15, y: 0.05 });
    const html = printDocument(
      "Mat 1",
      paper,
      [{ side: "back", items: printItems(placed, red, "back", paper), margin: 0.125 }],
      offsets,
    );
    expect(html).toContain('<g transform="translate(0.15 0.05)">');
  });

  it("prints all mats, pairing each front with a back when any mat has one", () => {
    const item = {
      key: "k",
      path: "M0 0",
      filled: false,
      color: "#000",
      image: null,
      matrix: [1, 0, 0, 1, 0, 0],
    } as PrintItem;
    const a4 = { width: 8.27, height: 11.69 };
    const mats = [
      { name: "A", print: { paper, margin: 0.125, front: [item], back: [] } },
      { name: "Empty", print: { paper, margin: 0.125, front: [], back: [] } },
      { name: "B", print: { paper: a4, margin: 0.125, front: [item], back: [item] } },
    ];
    const pages = allMatPages(mats);
    expect(pages.map((p) => p.side)).toEqual(["front", "back", "front", "back"]);
    expect(pages[1].items).toEqual([]);
    expect(allMatPages([mats[0]]).map((p) => p.side)).toEqual(["front"]);
    // Two paper sizes: each page names its own @page.
    const html = printDocument("Layout", paper, pages);
    expect(html).toContain("@page size0 { size: 12in 12in; margin: 0; }");
    expect(html).toContain("@page size1 { size: 8.27in 11.69in; margin: 0; }");
    expect(html.match(/class="page size1"/g)).toHaveLength(2);
  });

  it("draws a filled item in its color and an outline-only item as a line in it", () => {
    const item = {
      key: "k",
      path: "M0 0 L1 0 L1 1 Z",
      color: "#3060d0",
      image: null,
      matrix: [1, 0, 0, 1, 0, 0] as Matrix,
    };
    expect(itemSvg({ ...item, filled: true } as PrintItem)).toContain('fill="#3060d0"');
    const outline = itemSvg({ ...item, filled: false } as PrintItem);
    expect(outline).toContain('fill="none"');
    expect(outline).toContain('stroke="#3060d0"');
  });

  it("crops pages to the paper and clips images to their outline", () => {
    const circle = "M1 0.5 A0.5 0.5 0 1 1 0 0.5 A0.5 0.5 0 1 1 1 0.5 Z";
    const item = {
      key: "face",
      path: circle,
      filled: false,
      color: "#000",
      image: { href: "data:image/png;base64,AA", width: 10, height: 10, matrix: [0.2, 0, 0, 0.2, -0.5, -0.5] },
      matrix: [1, 0, 0, 1, 11.5, 2],
    } as PrintItem;
    const page = pageSvg(paper, 0, [item]);
    // Everything sits in a paper-sized viewport that hides what reaches past the edge.
    expect(page).toContain('<svg x="0" y="0" width="12" height="12" viewBox="0 0 12 12" overflow="hidden">');
    // The image is clipped to the circle, in the piece's own coordinates.
    const svg = itemSvg(item);
    const id = outlineClipId(circle);
    expect(svg).toContain(`<clipPath id="${id}"><path d="${circle}"/></clipPath>`);
    expect(svg).toContain(`<g transform="matrix(1 0 0 1 11.5 2)" clip-path="url(#${id})"><image`);
    expect(outlineClipId(circle)).toBe(id);
    expect(outlineClipId("M0 0 L1 0 Z")).not.toBe(id);
  });

  it("leaves the print margin unprinted without moving anything", () => {
    const front = printItems(placed, red, "front", paper);
    const page = pageSvg(paper, 0.25, front, { x: 0.1, y: 0 });
    expect(page).toContain('<svg x="0.25" y="0.25" width="11.5" height="11.5" viewBox="0.25 0.25 11.5 11.5"');
    expect(page).toContain('width="12in" height="12in" viewBox="0 0 12 12"');
    // Cropped after the offset, so the unprinted edge stays put.
    expect(page.indexOf("overflow")).toBeLessThan(page.indexOf("translate(0.1 0)"));
    expect(pageSvg(paper, 6, front)).not.toContain("<path");
    expect(pdfPages(paper, [{ side: "front", items: front, margin: 0.25 }])[0].margin).toBe(0.25);
  });

  it("exports the printed pages with offsets", () => {
    const front = printItems(placed, red, "front", paper);
    const small = { width: 8.5, height: 11 };
    const offsets = { front: { x: 0.1, y: 0 }, back: { x: 0.2, y: 0 } };
    const pages = pdfPages(
      paper,
      [
        { side: "front", items: front, margin: 0.125 },
        { side: "back", items: front, margin: 0.125, paper: small },
      ],
      offsets,
    );
    expect(pages.map((p) => p.size)).toEqual([paper, small]);
    // The label is at (6, 1); the back page is seen from the back.
    expect(apply(pages[0].items[0].matrix, { x: 0, y: 0 })).toEqual({ x: 6.1, y: 1 });
    expect(apply(pages[1].items[0].matrix, { x: 0, y: 0 })).toEqual({ x: 5.8, y: 1 });
  });

  it("waits for every picture to load or fail, and be painted, before printing", async () => {
    // The <image> elements never fire: cached ones may have loaded already.
    const images = ["a.png", "b.png", "a.png", ""].map((href) => ({ getAttribute: () => href }));
    const doc = { querySelectorAll: (q: string) => (q === "image" ? images : []) } as unknown as Document;
    const loads: (EventTarget & { src?: string })[] = [];
    const box = { style: {}, setAttribute: vi.fn(), append: vi.fn(), remove: vi.fn() };
    const host = {
      createElement: (tag: string) => {
        if (tag !== "img") return box;
        const img = Object.assign(new EventTarget(), { style: {} });
        loads.push(img);
        return img;
      },
      body: { append: vi.fn() },
    } as unknown as Document;
    const frames: (() => void)[] = [];
    vi.stubGlobal("requestAnimationFrame", (f: () => void) => frames.push(f));
    const tick = () => new Promise((r) => setTimeout(r));
    try {
      let done = false;
      const ready = paintImages(doc, host).then((remove) => {
        done = true;
        return remove;
      });
      expect(loads.map((l) => l.src)).toEqual(["a.png", "b.png"]);
      loads[0].dispatchEvent(new Event("load"));
      await tick();
      expect(frames).toHaveLength(0);
      loads[1].dispatchEvent(new Event("error"));
      await tick();
      frames.shift()?.();
      await tick();
      expect(done).toBe(false);
      frames.shift()?.();
      const remove = await ready;
      expect(box.remove).not.toHaveBeenCalled();
      remove();
      expect(box.remove).toHaveBeenCalledOnce();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
