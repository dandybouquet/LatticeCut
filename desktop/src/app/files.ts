import { open, save } from "@tauri-apps/plugin-dialog";
import { exportPdf, importSvg, importSvgText, inTauri, newProject, openProject, saveProject } from "../bridge";
import type { ImportResponse } from "../generated/ImportResponse";
import type { PdfPage } from "../generated/PdfPage";
import type { Project } from "../generated/Project";
import type { Vec } from "../geometry/matrix";
import { imageDensity, imagePrintPiece, imageSize, sniffImageType } from "../model/image";
import { demoProject, emptyProject } from "../model/project";
import { useDocument } from "../stores/document";
import { useNotices } from "../stores/notices";
import { confirmDialog } from "./dialogs";

const PROJECT_FILTER = [{ name: "LatticeCut project", extensions: ["lcut"] }];
const PDF_FILTER = [{ name: "PDF document", extensions: ["pdf"] }];
const SVG_FILTER = [{ name: "SVG image", extensions: ["svg"] }];

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;
const isSvg = (f: File) => f.type === "image/svg+xml" || f.name.toLowerCase().endsWith(".svg");
/** Offset between pictures dropped together, inches. */
const IMAGE_GAP = 0.25;

/** A dropped picture as a data URI, with its pixel size and recorded density. */
async function readImage(file: File) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const type = sniffImageType(bytes);
  if (!type) throw new Error("not a PNG, JPEG, GIF, WebP or BMP image");
  const href = await new Promise<string>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(r.result as string);
    r.onerror = () => reject(r.error ?? new Error("couldn't read the file"));
    r.readAsDataURL(new Blob([bytes], { type }));
  });
  const img = new Image();
  img.src = href;
  await img.decode();
  return { href, pixels: { width: img.naturalWidth, height: img.naturalHeight }, dpi: imageDensity(bytes) };
}

/** File menu actions: new, open, save, import. */
export function useFiles() {
  const doc = useDocument();
  const notices = useNotices();

  function needsDesktop(what: string): boolean {
    if (inTauri) return false;
    notices.error(`${what} needs the desktop app.`);
    return true;
  }

  /** Asks before throwing away unsaved changes. */
  async function confirmDiscard(): Promise<boolean> {
    if (!doc.dirty) return true;
    return confirmDialog(`Discard unsaved changes to ${doc.fileName}?`, "Discard");
  }

  async function newFile() {
    if (!(await confirmDiscard())) return;
    doc.load(inTauri ? await newProject() : emptyProject(), null);
  }

  async function openFile(path?: string) {
    if (needsDesktop("Opening files") || !(await confirmDiscard())) return;
    const file = path ?? (await open({ filters: PROJECT_FILTER, multiple: false, directory: false }));
    if (!file) return;
    try {
      doc.load(await openProject(file), file);
    } catch (e) {
      notices.error(`Couldn't open ${baseName(file)}: ${message(e)}`);
    }
  }

  async function write(path: string): Promise<boolean> {
    try {
      await saveProject(path, doc.project);
      doc.markSaved(path);
      notices.info(`Saved ${baseName(path)}`);
      return true;
    } catch (e) {
      notices.error(`Couldn't save: ${message(e)}`);
      return false;
    }
  }

  async function saveFileAs(): Promise<boolean> {
    if (needsDesktop("Saving")) return false;
    const chosen = await save({ filters: PROJECT_FILTER, defaultPath: doc.path ?? "Untitled.lcut" });
    if (!chosen) return false;
    return write(chosen.toLowerCase().endsWith(".lcut") ? chosen : `${chosen}.lcut`);
  }

  async function saveFile(): Promise<boolean> {
    return doc.path ? write(doc.path) : saveFileAs();
  }

  /** Asks where to save `pages` (see `pdfPages`) as a PDF called `title`, next to the project by default. */
  async function exportPdfAs(title: string, pages: PdfPage[]) {
    if (needsDesktop("Exporting")) return;
    const folder = doc.path?.match(/^.*[\\/]/)?.[0] ?? "";
    const name = title.replace(/[\\/:*?"<>|]/g, "_").trim() || "Print";
    const chosen = await save({ filters: PDF_FILTER, defaultPath: `${folder}${name}.pdf` });
    if (!chosen) return;
    const path = chosen.toLowerCase().endsWith(".pdf") ? chosen : `${chosen}.pdf`;
    try {
      await exportPdf(path, title, pages);
      notices.info(
        `Exported ${baseName(path)}, ${pages.length} page(s). Print it at 100%, without fitting to the page.`,
      );
    } catch (e) {
      notices.error(`Couldn't export ${baseName(path)}: ${message(e)}`);
    }
  }

  /**
   * Imports SVG files as new groups, as one undo step. Pieces are left
   * unplaced; Auto Place in the layout view puts them on mats.
   */
  async function importSources(sources: { name: string; run: (project: Project) => Promise<ImportResponse> }[]) {
    if (needsDesktop("SVG import") || !sources.length) return;
    let project = doc.project;
    const groups: string[] = [];
    let pieces = 0;
    for (const source of sources) {
      try {
        const res = await source.run(project);
        project = res.project;
        groups.push(res.report.group_id);
        pieces += res.report.pieces;
        for (const w of res.report.warnings) notices.info(`${source.name}: ${w}`);
      } catch (e) {
        notices.error(`Couldn't import ${source.name}: ${message(e)}`);
      }
    }
    if (!groups.length) return;
    const label = sources.length === 1 ? `Import ${sources[0].name}` : `Import ${groups.length} files`;
    doc.replace(label, project);
    doc.select(groups);
    notices.info(`Imported ${pieces} piece(s). Use Auto Place in the Layout view to put them on mats.`);
  }

  function importSvgPaths(paths: string[]) {
    return importSources(paths.map((path) => ({ name: baseName(path), run: (p: Project) => importSvg(path, p) })));
  }

  /** Imports dropped files; non-SVG files are reported and skipped. */
  function importSvgFiles(files: File[]) {
    const svgs = files.filter(isSvg);
    for (const f of files) if (!svgs.includes(f)) notices.error(`${f.name} is not an SVG file.`);
    return importSources(
      svgs.map((file) => ({
        name: file.name,
        run: async (p: Project) => importSvgText(file.name.replace(/\.svg$/i, ""), await file.text(), p, doc.path),
      })),
    );
  }

  /**
   * Imports files dropped on the canvas at `at` (canvas inches). Pictures
   * become print pieces with a rectangular outline, sized from each file's
   * resolution metadata (96 per inch if it has none) and centered on `at`,
   * each next one offset a little, as one undo step. SVGs are imported as
   * usual. Like imports, nothing is placed on mats.
   */
  async function importDroppedFiles(files: File[], at: Vec) {
    const svgs = files.filter(isSvg);
    const images: { name: string; href: string; size: { width: number; height: number } }[] = [];
    for (const f of files) {
      if (svgs.includes(f)) continue;
      try {
        const im = await readImage(f);
        images.push({ name: f.name.replace(/\.[^.]+$/, ""), href: im.href, size: imageSize(im.pixels, im.dpi) });
        if (!im.dpi) notices.info(`${f.name} has no resolution; sized at 96 pixels per inch.`);
      } catch (e) {
        notices.error(`Couldn't add ${f.name}: ${message(e)}`);
      }
    }
    if (images.length) {
      const pieces = images.map((im, i) =>
        imagePrintPiece(im.name, im.href, im.size, {
          x: at.x - im.size.width / 2 + i * IMAGE_GAP,
          y: at.y - im.size.height / 2 + i * IMAGE_GAP,
        }),
      );
      const label = images.length === 1 ? `Add ${images[0].name}` : `Add ${images.length} pictures`;
      // First in the hierarchy, so the new pictures draw on top.
      doc.mutate(label, (d) => void d.nodes.unshift(...pieces));
      doc.select(pieces.map((p) => p.id));
      if (!svgs.length)
        notices.info(`Added ${pieces.length} print piece(s). Use Auto Place in the Layout view to put them on mats.`);
    }
    if (svgs.length) await importSvgFiles(svgs);
  }

  async function importSvgFile() {
    if (needsDesktop("SVG import")) return;
    const files = await open({ filters: SVG_FILTER, multiple: true, directory: false });
    if (files) await importSvgPaths(Array.isArray(files) ? files : [files]);
  }

  async function loadDemo() {
    if (!(await confirmDiscard())) return;
    doc.load(demoProject(), null);
  }

  return {
    confirmDiscard,
    newFile,
    openFile,
    saveFile,
    saveFileAs,
    exportPdfAs,
    importSvgFile,
    importSvgPaths,
    importSvgFiles,
    importDroppedFiles,
    loadDemo,
  };
}
