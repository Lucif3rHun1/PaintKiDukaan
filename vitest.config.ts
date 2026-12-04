import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import { fileURLToPath, URL } from "node:url";

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
    include: ["tests/**/*.test.{ts,tsx}", "src/**/*.test.{ts,tsx}"],
    css: false,
    // Bounded async budget: a hung IPC mock fails the suite instead of the
    // whole run. No global retry — flaky tests get fixed, not re-run.
    // maxWorkers 4 keeps the 84-file suite inside the CI 15 min budget on
    // shared runners without oversubscribing them.
    testTimeout: 10_000,
    hookTimeout: 10_000,
    maxWorkers: 4,
  },
});
