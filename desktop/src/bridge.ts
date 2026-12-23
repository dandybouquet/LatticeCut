import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import { ref } from "vue";
import type { AppSettings } from "./generated/AppSettings";
import type { CutJob } from "./generated/CutJob";
import type { CutSettings } from "./generated/CutSettings";
import type { ImportResponse } from "./generated/ImportResponse";
import type { ImportSettings } from "./generated/ImportSettings";
import type { LogLevel } from "./generated/LogLevel";
import type { LogLocation } from "./generated/LogLocation";
import type { MaterialLibrary } from "./generated/MaterialLibrary";
import type { PdfPage } from "./generated/PdfPage";
import type { Point } from "./generated/Point";
import type { PrintOffsets } from "./generated/PrintOffsets";
import type { Project } from "./generated/Project";
import type { Size } from "./generated/Size";

/** True when running inside the Tauri shell rather than a plain browser. */
export const inTauri = isTauri();

/** Whether a piece image is linked to a file rather than embedded. */
export function isLinkedImage(href: string): boolean {
  return !href.startsWith("data:");
}

/** How often linked images were reloaded; part of their URLs, to get past the webview's cache. */
const imageVersion = ref(0);

/** Makes every view read linked images from their files again. */
export function reloadLinkedImages(): void {
  imageVersion.value++;
}

/**
 * A URL the webview can load for a piece image: data URIs as they are, linked
 * files through Tauri's asset protocol (which ignores the query). The browser
 * preview can't read files. Reactive: changes on `reloadLinkedImages`.
 */
export function imageSrc(href: string): string {
  if (!isLinkedImage(href) || !inTauri) return href;
  const url = convertFileSrc(href);
  return imageVersion.value ? `${url}?v=${imageVersion.value}` : url;
}

/** Version reported by the Rust backend, or null outside Tauri. */
export async function backendVersion(): Promise<string | null> {
  if (!inTauri) return null;
  return invoke<string>("app_version");
}

export function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

/** The bundled default settings (`settings.toml` as shipped). */
export function defaultSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("default_settings");
}

/** Replaces and saves the default cut settings. */
export function setCutSettings(cutSettings: CutSettings): Promise<AppSettings> {
  return invoke<AppSettings>("set_cut_settings", { cutSettings });
}

/** Replaces and saves the printed-page offsets, inches, as seen from the front. */
export function setPrintOffsets(offsets: PrintOffsets): Promise<AppSettings> {
  return invoke<AppSettings>("set_print_offsets", { offsets });
}

/** Sets the paper size of the next print, for webviews that ignore the document's `@page`. */
export async function setPrintPaper(paper: Size): Promise<void> {
  if (inTauri) await invoke("set_print_paper", { width: paper.width, height: paper.height });
}

/** Writes pages (see `pdfPages`) to a PDF. */
export function exportPdf(path: string, title: string, pages: PdfPage[]): Promise<void> {
  return invoke("export_pdf", { path, title, pages });
}

/** Replaces and saves the print alignment offset, inches. */
export function setAlignmentOffset(offset: Point): Promise<AppSettings> {
  return invoke<AppSettings>("set_alignment_offset", { offset });
}

/** Replaces and saves the SVG import options. */
export function setImportSettings(importSettings: ImportSettings): Promise<AppSettings> {
  return invoke<AppSettings>("set_import_settings", { import: importSettings });
}

/** Empties the recent-files list. */
export function clearRecentFiles(): Promise<AppSettings> {
  return invoke<AppSettings>("clear_recent_files");
}

export function getMaterials(): Promise<MaterialLibrary> {
  return invoke<MaterialLibrary>("get_materials");
}

/** A project file passed on the command line (e.g. a double-clicked .lcut), once. */
export function takeStartupFile(): Promise<string | null> {
  return invoke<string | null>("take_startup_file");
}

/** Creates an empty project with one layout. */
export function newProject(): Promise<Project> {
  return invoke<Project>("new_project");
}

/** Reads a `.lcut` file. Rejects with a readable message on failure. */
export function openProject(path: string): Promise<Project> {
  return invoke<Project>("open_project", { path });
}

/** Writes a `.lcut` file. */
export function saveProject(path: string, project: Project): Promise<void> {
  return invoke<void>("save_project", { path, project });
}

/** Imports an SVG into `project` as a new group; its pieces are left unplaced. */
export function importSvg(path: string, project: Project): Promise<ImportResponse> {
  return invoke<ImportResponse>("import_svg", { path, project });
}

/** Builds the cut job for one mat (Rust `latticecut_core::build_job`). */
export function buildJob(project: Project, layoutId: string, matId: string): Promise<CutJob> {
  return invoke<CutJob>("build_job", { project, layoutId, matId });
}
/**
 * Imports SVG text (e.g. a dropped file) into `project` as a new group named
 * `name`. Relative image links resolve against `projectPath`'s folder.
 */
export function importSvgText(
  name: string,
  text: string,
  project: Project,
  projectPath: string | null,
): Promise<ImportResponse> {
  return invoke<ImportResponse>("import_svg_text", { name, text, project, projectPath });
}

/** Writes a line to the app log; does nothing outside Tauri and never throws. */
export function appLog(message: string, level: LogLevel = "info"): void {
  if (inTauri) invoke("log_message", { level, message }).catch(() => {});
}

/** The log folder and this run's log file. */
export function logLocation(): Promise<LogLocation> {
  return invoke<LogLocation>("log_location");
}

/** Opens the log folder in the system file manager. */
export function openLogFolder(): Promise<void> {
  return invoke("open_log_folder");
}
