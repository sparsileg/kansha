import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { svelteTesting } from "@testing-library/svelte/vite";

// Tauri expects a fixed dev-server port (see src-tauri/tauri.conf.json).
const host = process.env.TAURI_DEV_HOST;

export default defineConfig(async () => ({
  plugins: [svelte(), svelteTesting()],
  // Prevent Vite from clearing the terminal so Rust build errors stay visible.
  clearScreen: false,
  // A second UI script run beside the first needs its own (tests/ui).
  cacheDir: process.env.KANSHA_VITE_CACHE,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    watch: {
      // Ignore the Rust side: Tauri's own watcher rebuilds it. target/ alone
      // has enough files to use up the system's inotify watches.
      ignored: ["**/src-tauri/**", "**/target/**"],
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    // Keep stylesheet contents, so tests can read the theme files (?raw).
    css: true,
    setupFiles: ["src/test-setup.ts"],
  },
}));
