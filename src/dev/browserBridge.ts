import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

/**
 * Dev only, plain browser tab: route invoke() to the running backend's debug
 * bridge (src-tauri/src/dev_bridge.rs, started by `pnpm tauri:dev:browser`).
 * Backend-emitted events do not reach the tab; frontend listen/emit stay local.
 */
export function installBrowserBridge() {
  mockWindows("main");
  mockIPC(
    async (cmd, args) => {
      const res = await fetch("http://127.0.0.1:1422", {
        method: "POST",
        body: JSON.stringify({ cmd, args }),
      });
      const type = res.headers.get("content-type") ?? "";
      if (type === "application/octet-stream") return res.arrayBuffer();
      const body: unknown = type === "application/json" ? await res.json() : await res.text();
      if (!res.ok) throw body || `dev bridge: HTTP ${res.status}`;
      return body;
    },
    { shouldMockEvents: true },
  );
}
