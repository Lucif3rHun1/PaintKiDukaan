import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath, URL } from "node:url";

const srcPath = fileURLToPath(new URL("./src/", import.meta.url));

// Tauri expects a fixed port, fail if that port is not available
export default defineConfig({
  plugins: react(),
  resolve: {
    alias: [{ find: /^@\//, replacement: srcPath }],
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    hmr: { protocol: "ws", host: "localhost", port: 1421 },
    watch: {
      ignored: [
        "**/src-tauri/**",
        "**/node_modules/**",
        "**/dist/**",
        "**/target/**",
        "**/.git/**",
        "**/.tsbuild-node/**",
        "**/.playwright-mcp/**",
        "**/tests/**",
        "**/.omo/**",
        "**/.opencode/**",
        "**/.codegraph/**",
        "**/.impeccable/**",
        "**/.githooks/**",
        "**/Cargo.lock",
      ],
    },
  },
  // The browser bridge (src/dev/browserBridge.ts) is imported lazily; without
  // this Vite discovers it on first load and re-optimizes mid-page, leaving
  // two React copies and an "Invalid hook call".
  optimizeDeps: { include: ["@tauri-apps/api/mocks"] },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "esnext",
    minify: "esbuild",
    sourcemap: false,
    rollupOptions: {
      output: {
        // Without this Rollup folds the big vendors into whichever chunk
        // reaches them first — recharts ended up in a 311 kB chunk named after
        // a 2 kB component, and react sat in the 666 kB entry chunk that has to
        // parse before the PIN screen can render.
        manualChunks(id) {
          if (!id.includes("/node_modules/")) return;
          if (/\/node_modules\/(react|react-dom|scheduler)\//.test(id)) return "react";
          if (/\/node_modules\/(recharts|victory-vendor|d3-[^/]+)\//.test(id)) return "charts";
          if (id.includes("/node_modules/@tanstack/")) return "tanstack";
        },
      },
    },
  },
});
