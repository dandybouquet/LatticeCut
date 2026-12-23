import { ask } from "@tauri-apps/plugin-dialog";
import { inTauri } from "../bridge";

/**
 * Asks the user to confirm something. Uses the native dialog in the desktop
 * app, where the webview's `window.confirm` is not available.
 */
export async function confirmDialog(message: string, okLabel = "OK"): Promise<boolean> {
  if (!inTauri) return window.confirm(message);
  return ask(message, { title: "LatticeCut", kind: "warning", okLabel, cancelLabel: "Cancel" });
}
