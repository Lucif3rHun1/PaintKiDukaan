import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import App from "./App";
import { ThemeProvider } from "./lib/theme";
import { initSessionLog } from "./lib/security/sessionLog";
import { AppErrorBoundary } from "./components/ui/AppErrorBoundary";
import { applyInitialTheme } from "./lib/theme";
import { queryClient } from "./lib/query/queryClient";
import "./index.css";

// DEV guard keeps the fixture chunks out of production bundles entirely.
const PrimitiveShowcase = React.lazy(() =>
  import.meta.env.DEV
    ? import("./dev/PrimitiveShowcase").then((module) => ({
        default: module.PrimitiveShowcase,
      }))
    : new Promise<never>(() => {}),
);

const SecurityPhaseShowcase = React.lazy(() =>
  import.meta.env.DEV
    ? import("./dev/SecurityPhaseShowcase").then((module) => ({
        default: module.SecurityPhaseShowcase,
      }))
    : new Promise<never>(() => {}),
);

const isPrimitiveShowcase =
  import.meta.env.DEV && window.location.hash === "#/__showcase";

const isSecurityPhaseShowcase =
  import.meta.env.DEV && window.location.hash.startsWith("#/__security/");

// Must run BEFORE React mounts so console overrides are in place before any
// component renders.
applyInitialTheme();

// Dev in a plain browser tab (no Tauri webview): route IPC to the backend's
// debug bridge. `import.meta.env.DEV` is false in prod, so this is tree-shaken.
const ipcReady =
  import.meta.env.DEV &&
  !isPrimitiveShowcase &&
  !isSecurityPhaseShowcase &&
  !("__TAURI_INTERNALS__" in window)
    ? import("./dev/browserBridge").then((m) => m.installBrowserBridge())
    : Promise.resolve();

if (import.meta.env.PROD) {
  document.addEventListener("contextmenu", (e) => e.preventDefault());
}

void ipcReady.then(() => {
  if (!isPrimitiveShowcase && !isSecurityPhaseShowcase) initSessionLog();
  // HMR re-evaluates this module; reuse the stored root so a second eval
  // renders into the same tree instead of mounting a second live tree.
  const w = window as Window & {
    __pkdRoot?: ReturnType<typeof ReactDOM.createRoot>;
  };
  w.__pkdRoot ??= ReactDOM.createRoot(document.getElementById("root")!);
  w.__pkdRoot.render(
    <React.StrictMode>
      <AppErrorBoundary>
        <QueryClientProvider client={queryClient}>
          <ThemeProvider>
            {isPrimitiveShowcase ? (
              <React.Suspense fallback={null}>
                <PrimitiveShowcase />
              </React.Suspense>
            ) : isSecurityPhaseShowcase ? (
              <React.Suspense fallback={null}>
                <SecurityPhaseShowcase />
              </React.Suspense>
            ) : (
              <App />
            )}
          </ThemeProvider>
        </QueryClientProvider>
      </AppErrorBoundary>
    </React.StrictMode>,
  );
});
