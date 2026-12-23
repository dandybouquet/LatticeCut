import { onBeforeUnmount, onMounted } from "vue";
import { inTauri } from "../bridge";
import { useDocument } from "../stores/document";
import { useEditor } from "../stores/editor";
import { useActions } from "./actions";
import { useCommands } from "./commands";
import { useFiles } from "./files";

/** Arrow-key nudge distance in inches (with Shift: 1/4"). */
const NUDGE = 1 / 16;
const NUDGE_BIG = 1 / 4;

function isTyping(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    (target instanceof HTMLElement && target.isContentEditable)
  );
}

/**
 * Whether `e` is a browser shortcut that does nothing useful in the app:
 * print (Ctrl+P), find (Ctrl+F, F3), view source (Ctrl+U), downloads and
 * history (Ctrl+J, Ctrl+H), caret browsing (F7), page zoom reset (Ctrl+0)
 * and history navigation (Alt+Left/Right, the browser back/forward keys).
 * Developer tools stay available in dev builds.
 */
export function isBrowserKey(e: KeyboardEvent): boolean {
  const mod = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  if (mod && !e.altKey && ["p", "f", "u", "j", "h", "0"].includes(key)) return true;
  if (key === "f3" || key === "f7" || key === "browserback" || key === "browserforward") return true;
  if (e.altKey && !mod && (key === "arrowleft" || key === "arrowright")) return true;
  const devtools = key === "f12" || (mod && e.shiftKey && (key === "i" || key === "j" || key === "c"));
  return devtools && !import.meta.env.DEV;
}

/** The webview's own context menu (Back, Reload, Print...) only where text can be edited. */
function blockContextMenu(e: MouseEvent) {
  if (!isTyping(e.target)) e.preventDefault();
}

/** Mouse back/forward buttons would navigate away from the app. */
function blockNavButtons(e: MouseEvent) {
  if (e.button === 3 || e.button === 4) e.preventDefault();
}

/** File menu ids and when the keyboard last ran each one. */
const keyedAt = new Map<string, number>();

/**
 * Whether the keyboard just ran the menu action `id`. WebView2 swallows some
 * native menu accelerators (Ctrl+S among them), so file shortcuts are handled
 * here too; the menu handler uses this to skip the duplicate when the
 * accelerator does fire.
 */
export function keyedRecently(id: string): boolean {
  return performance.now() - (keyedAt.get(id) ?? -Infinity) < 500;
}

/** Global keyboard shortcuts. */
export function useShortcuts() {
  const doc = useDocument();
  const editor = useEditor();
  const actions = useActions();
  const files = useFiles();
  const commands = useCommands();

  function onKeyDown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();

    // F5, Ctrl+F5, Ctrl+R and Ctrl+Shift+R would reload the page and lose
    // the project; F5 and Ctrl+R are the app's own instead.
    if (
      key === "f5" ||
      (mod && !e.altKey && key === "r") ||
      key === "f1" ||
      (key === "f4" && !e.altKey) ||
      isBrowserKey(e)
    ) {
      e.preventDefault();
      if (e.repeat) return;
      if (key === "f5" && !mod && !e.shiftKey && !e.altKey) commands.run("welcome");
      if (key === "f1" && !mod) commands.run("docs");
      if (key === "f4" && !mod && !e.altKey) commands.run("properties");
      if (key === "r" && !e.shiftKey && !isTyping(e.target)) commands.run("toggle_rulers");
      return;
    }

    if (mod && !e.altKey && (key === "s" || key === "o" || key === "i" || (inTauri && key === "n"))) {
      e.preventDefault();
      if (e.repeat) return;
      const id =
        key === "s" ? (e.shiftKey ? "save_as" : "save") : key === "o" ? "open" : key === "i" ? "import_svg" : "new";
      keyedAt.set(id, performance.now());
      if (id === "save") void files.saveFile();
      if (id === "save_as") void files.saveFileAs();
      if (id === "open") void files.openFile();
      if (id === "import_svg") void files.importSvgFile();
      if (id === "new") void files.newFile();
      return;
    }

    if (mod && !e.altKey && e.key === ",") {
      e.preventDefault();
      if (e.repeat) return;
      keyedAt.set("preferences", performance.now());
      editor.dialog = "preferences";
      return;
    }

    // View switching works everywhere, including while typing.
    if (mod && e.key === "Tab") {
      e.preventDefault();
      editor.cycleView(e.shiftKey ? -1 : 1);
      return;
    }

    if (isTyping(e.target)) return;

    // Zoom: Ctrl+= / Ctrl++ and Ctrl+-.
    if (mod && (e.key === "=" || e.key === "+")) {
      e.preventDefault();
      editor.stage?.zoomBy(1.25);
      return;
    }
    if (mod && (e.key === "-" || e.key === "_")) {
      e.preventDefault();
      editor.stage?.zoomBy(1 / 1.25);
      return;
    }
    if (mod && (e.key === "[" || e.key === "]")) {
      e.preventDefault();
      actions.rotate(e.key === "[" ? -90 : 90);
      return;
    }
    if (mod && key === "g") {
      e.preventDefault();
      if (e.shiftKey) actions.ungroup();
      else actions.group();
      return;
    }
    if (e.altKey && !mod && key === "a") {
      e.preventDefault();
      if (e.shiftKey) actions.detach();
      else actions.group(true);
      return;
    }
    if (e.altKey && !mod && !e.shiftKey && key === "r") {
      e.preventDefault();
      if (!e.repeat) commands.run("reload_images");
      return;
    }
    if (!mod && !e.altKey && key === "f2") {
      // Renames in place, when the pieces tree or the mat list has focus.
      if (e.target instanceof Element && e.target.closest("[role=tree], [data-mat-list]")) {
        e.preventDefault();
        commands.run("rename");
      }
      return;
    }
    if (!mod && !e.altKey && !e.shiftKey && key === "r") {
      e.preventDefault();
      if (!e.repeat) commands.run("reveal");
      return;
    }
    const toggles: Record<string, string> = {
      g: "toggle_grid",
      w: "toggle_wireframe",
      f: "toggle_fill",
      b: "toggle_back",
      l: "lock_ratio",
    };
    if (!mod && !e.altKey && !e.shiftKey && toggles[key]) {
      commands.run(toggles[key]);
      return;
    }
    if (!mod && !e.altKey && !e.shiftKey && (key === "h" || key === "v")) {
      e.preventDefault();
      actions.flip(key === "h" ? "horizontal" : "vertical");
      return;
    }
    if (!mod && !e.altKey && key === "home") {
      e.preventDefault();
      editor.stage?.fit();
      return;
    }

    if (mod && key === "z") {
      e.preventDefault();
      if (e.shiftKey) doc.redo();
      else doc.undo();
    } else if (mod && key === "y") {
      e.preventDefault();
      doc.redo();
    } else if (mod && key === "d") {
      e.preventDefault();
      actions.duplicateSelection();
    } else if (mod && !e.shiftKey && key === "x") {
      e.preventDefault();
      actions.cut();
    } else if (mod && !e.shiftKey && key === "c") {
      e.preventDefault();
      actions.copy();
    } else if (mod && !e.shiftKey && key === "v") {
      e.preventDefault();
      actions.paste();
    } else if (mod && key === "a") {
      e.preventDefault();
      actions.selectAll();
    } else if (key === "delete" || key === "backspace") {
      e.preventDefault();
      actions.deleteSelection();
    } else if (key === "escape") {
      if (doc.inGesture()) doc.cancelGesture();
      else actions.clearSelection();
    } else if (key.startsWith("arrow") && editor.scene?.selected.length) {
      e.preventDefault();
      const step = e.shiftKey ? NUDGE_BIG : NUDGE;
      const dx = key === "arrowleft" ? -step : key === "arrowright" ? step : 0;
      const dy = key === "arrowup" ? -step : key === "arrowdown" ? step : 0;
      actions.nudge(dx, dy);
    }
  }

  onMounted(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("contextmenu", blockContextMenu);
    window.addEventListener("mouseup", blockNavButtons);
  });
  onBeforeUnmount(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("contextmenu", blockContextMenu);
    window.removeEventListener("mouseup", blockNavButtons);
  });
}
