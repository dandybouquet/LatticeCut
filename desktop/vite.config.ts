import { readFileSync } from "node:fs";
import tailwindcss from "@tailwindcss/vite";
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";

// The app version is the Cargo workspace version, the same one the backend
// reports, so the title bar, splash and window title match Help > About.
const cargoToml = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");
const appVersion = /\[workspace\.package\][^[]*?^version\s*=\s*"([^"]+)"/m.exec(cargoToml)?.[1];
if (!appVersion) throw new Error("No [workspace.package] version in ../Cargo.toml");

// Tauri loads the dev server from a fixed port (see src-tauri/tauri.conf.json).
export default defineConfig({
  plugins: [vue(), tailwindcss()],
  clearScreen: false,
  define: { __APP_VERSION__: JSON.stringify(appVersion) },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
    // Help > Documentation bundles the repo's docs/ folder.
    fs: { allow: [".", "../docs"] },
  },
  test: {
    environment: "node",
  },
});
