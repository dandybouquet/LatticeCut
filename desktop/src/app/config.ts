import { getMaterials, getSettings, inTauri } from "../bridge";
import type { MaterialLibrary } from "../generated/MaterialLibrary";
import { type MaterialEntry, useEditor } from "../stores/editor";
import { useNotices } from "../stores/notices";

/**
 * Presets for the browser preview, which has no backend. The desktop app
 * reads `materials.toml` (seeded from `crates/latticecut-core/defaults`).
 */
const PREVIEW_MATERIALS: MaterialEntry[] = [
  { key: "copy_paper", name: "Copy Paper", type: "Paper", force: 126 },
  { key: "light_cardstock", name: "Light Cardstock - 65 lb (176 gsm)", type: "Cardstock", force: 214 },
  { key: "medium_cardstock", name: "Medium Cardstock - 80 lb (216 gsm)", type: "Cardstock", force: 320 },
  { key: "heavy_cardstock", name: "Heavy Cardstock - 100 lb (270 gsm)", type: "Cardstock", force: 310 },
  { key: "vinyl", name: "Vinyl", type: "Vinyl", force: 126 },
  { key: "iron_on", name: "Iron-On", type: "Iron-On", force: 113 },
  { key: "kraft_board", name: "Kraft Board", type: "Board", force: 325 },
  { key: "felt", name: "Felt", type: "Felt", force: 160 },
];

/** The library's presets as a list, by type then name. */
export function materialList(library: MaterialLibrary): MaterialEntry[] {
  return Object.entries(library.materials)
    .flatMap(([key, m]) => (m ? [{ key, ...m }] : []))
    .sort((a, b) => a.type.localeCompare(b.type) || a.name.localeCompare(b.name));
}

/** Loads app settings and material presets into the editor store. */
export async function loadConfig(): Promise<void> {
  const editor = useEditor();
  if (!inTauri) {
    editor.materials = PREVIEW_MATERIALS;
    return;
  }
  try {
    const [settings, library] = await Promise.all([getSettings(), getMaterials()]);
    editor.appCutSettings = settings.cut_settings;
    editor.printOffsets = settings.print_offsets;
    editor.materials = materialList(library);
  } catch (e) {
    useNotices().error(`Couldn't load settings: ${e instanceof Error ? e.message : String(e)}`);
  }
}
