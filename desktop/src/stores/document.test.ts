import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it } from "vitest";
import type { Project } from "../generated/Project";
import { demoProject } from "../model/project";
import { useDocument } from "./document";

describe("document store", () => {
  beforeEach(() => setActivePinia(createPinia()));

  function loaded() {
    const doc = useDocument();
    doc.load(demoProject(), "C:/box.lcut");
    return doc;
  }

  const firstName = (p: Project) => p.nodes[0].name;

  it("records edits for undo and redo", () => {
    const doc = loaded();
    expect(doc.dirty).toBe(false);
    expect(doc.mutate("Rename", (d) => void (d.nodes[0].name = "Crate"))).toBe(true);
    expect(firstName(doc.project)).toBe("Crate");
    expect(doc.dirty).toBe(true);

    doc.undo();
    expect(firstName(doc.project)).toBe("Box");
    expect(doc.dirty).toBe(false);
    doc.redo();
    expect(firstName(doc.project)).toBe("Crate");
  });

  it("ignores edits that change nothing", () => {
    const doc = loaded();
    expect(doc.mutate("Noop", () => {})).toBe(false);
    expect(doc.canUndo).toBe(false);
  });

  it("collapses a gesture into one history entry", () => {
    const doc = loaded();
    const move = (dx: number) => (d: Project) => void (d.nodes[1].canvas_transform.x = 6.5 + dx);
    doc.beginGesture();
    for (const dx of [0.1, 0.2, 0.3]) doc.updateGesture(move(dx));
    expect(doc.project.nodes[1].canvas_transform.x).toBeCloseTo(6.8);
    expect(doc.canUndo).toBe(false);
    doc.endGesture("Move", move(0.5));
    expect(doc.undoStack.length).toBe(1);
    doc.undo();
    expect(doc.project.nodes[1].canvas_transform.x).toBe(6.5);
  });

  it("cancelling a gesture restores the start", () => {
    const doc = loaded();
    doc.beginGesture();
    doc.updateGesture((d) => void (d.nodes[1].canvas_transform.x = 99));
    doc.cancelGesture();
    expect(doc.project.nodes[1].canvas_transform.x).toBe(6.5);
    expect(doc.canUndo).toBe(false);
  });

  it("tracks saved state across undo and new edits", () => {
    const doc = loaded();
    doc.mutate("A", (d) => void (d.nodes[0].name = "A"));
    doc.markSaved("C:/box.lcut");
    expect(doc.dirty).toBe(false);
    doc.undo();
    expect(doc.dirty).toBe(true);
    doc.redo();
    expect(doc.dirty).toBe(false);
    doc.undo();
    doc.mutate("B", (d) => void (d.nodes[0].name = "B"));
    expect(doc.dirty).toBe(true);
    expect(doc.canRedo).toBe(false);
  });

  it("drops selected nodes that an undo removes", () => {
    const doc = loaded();
    const replaced = structuredClone(doc.project);
    replaced.nodes.push({ ...structuredClone(replaced.nodes[1]), id: "new-node" });
    doc.replace("Import", replaced);
    doc.select(["new-node", doc.project.nodes[0].id]);
    doc.undo();
    expect(doc.selection).toEqual([doc.project.nodes[0].id]);
  });

  it("reports the file name", () => {
    const doc = loaded();
    expect(doc.fileName).toBe("box.lcut");
    doc.load(demoProject(), null);
    expect(doc.fileName).toBe("Untitled");
  });
});
