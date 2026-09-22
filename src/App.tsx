import { ipc as shellIpc } from "./shell/lib/ipc";
import { lock, logoutForSwitch as securityLogoutForSwitch, touchActivity } from "./lib/security/ipc";
import { toast } from "./lib/feedback/toast";
import { Button, EmptyState, PageHeader, SkeletonRow, Toaster } from "./components/ui";
import { Alert } from "./components/ui/Alert";
import logo from "./assets/logo-64.png";
import { AlertTriangle } from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { z } from "zod";

/* ── Security UI ─────────────────────────────────────────── */
import { FirstLaunch } from "./lib/security/firstLaunch";
import { LockScreen } from "./lib/security/lockScreen";
import { RestoreFromRecovery } from "./lib/security/restoreFromRecovery";
import { type Bootstrap, type User, useSecurity } from "./lib/security/state";
import { RoleGuard } from "./lib/security/roleGuard";
import { queryClient } from "./lib/query/queryClient";

/* ── Domain UI (Slice B) ─────────────────────────────────── */
import { CustomerForm } from "./domain/customers/CustomerForm";
import { CustomerDetail } from "./domain/customers/CustomerDetail";
import { CustomerPaymentForm } from "./domain/customers/CustomerPaymentForm";
import { VendorForm } from "./domain/vendors/VendorForm";
import { VendorPaymentForm } from "./domain/vendors/VendorPaymentForm";
import { VendorDetail } from "./domain/vendors/VendorDetail";
import { listCustomerTypes } from "./domain/customerTypes/api";
/* ── POS UI (Slice C) ────────────────────────────────────── */
import { AppShell, type AppShellTab } from "./shell/AppShell";
import { roleCanAccessShellTarget } from "./shell/access";
import { InlineDialog } from "./components/ui/InlineDialog";
import { ErrorBoundary } from "./components/ui/ErrorBoundary";
import { UnsavedChangesModal } from "./components/ui/UnsavedChangesModal";
import { isAnyFormDirty } from "./pos/hooks";
import { setHash } from "./lib/navigate";
import type { Customer, CustomerType, Vendor } from "./domain/types";
import { useUpdater } from "./shell/hooks/useUpdater";

export function requestGracefulQuit(requestConfirmation: () => void): void {
  if (isAnyFormDirty()) {
    requestConfirmation();
    return;
  }
  void getCurrentWindow().close();
}

/* Route pages are split into per-route Vite chunks via React.lazy so the
 * initial bundle ships only the shell + Dashboard. The `.then(m => ({ default: m.X }))`
 * wrapper is required because most pages use named exports. */
const ItemList = lazy(() =>
  import("./domain/items/ItemList").then((m) => ({ default: m.ItemList })),
);
const FormulasPage = lazy(() =>
  import("./domain/formulas/FormulasPage").then((m) => ({ default: m.FormulasPage })),
);
const FormulaDetailsPage = lazy(() =>
  import("./domain/formulas/FormulaDetailsPage").then((m) => ({ default: m.FormulaDetailsPage })),
);
const BulkLabelsPage = lazy(() =>
  import("./barcodes/BulkLabelsPage").then((m) => ({ default: m.BulkLabelsPage })),
);
const CustomerList = lazy(() =>
  import("./domain/customers/CustomerList").then((m) => ({ default: m.CustomerList })),
);
const VendorList = lazy(() =>
  import("./domain/vendors/VendorList").then((m) => ({ default: m.VendorList })),
);
const SalesPage = lazy(() => import("./pos/sales/SalesPage"));
const SalesListPage = lazy(() =>
  import("./pos/sales/SalesListPage").then((m) => ({ default: m.SalesListPage })),
);
const SaleDetailPage = lazy(() =>
  import("./pos/sales/SaleDetailPage").then((m) => ({ default: m.SaleDetailPage })),
);
const ReturnPage = lazy(() => import("./pos/sales/ReturnPage"));
const ReturnListPage = lazy(() =>
  import("./pos/sales/ReturnListPage").then((m) => ({ default: m.ReturnListPage })),
);
const ReturnDetailPage = lazy(() =>
  import("./pos/sales/ReturnDetailPage").then((m) => ({ default: m.ReturnDetailPage })),
);
const InwardPage = lazy(() => import("./pos/purchases/InwardPage"));
const InwardListPage = lazy(() =>
  import("./pos/purchases/InwardListPage").then((m) => ({ default: m.InwardListPage })),
);
const InwardDetailPage = lazy(() =>
  import("./pos/purchases/InwardDetailPage").then((m) => ({ default: m.InwardDetailPage })),
);
const ReportsPage = lazy(() =>
  import("./pos/salesReport/ReportsPage").then((m) => ({ default: m.default })),
);
const DayClosePage = lazy(() =>
  import("./pos/dayClose/DayClosePage").then((m) => ({ default: m.default })),
);
const Dashboard = lazy(() =>
  import("./shell/routes/Dashboard").then((m) => ({ default: m.Dashboard })),
);
const SettingsPage = lazy(() =>
  import("./shell/routes/Settings").then((m) => ({ default: m.Settings })),
);
const AdminLogs = lazy(() =>
  import("./shell/routes/AdminLogs").then((m) => ({ default: m.AdminLogs })),
);
const MasterHealthPage = lazy(() =>
  import("./shell/health/MasterHealthPage").then((m) => ({ default: m.MasterHealthPage })),
);

const THIRTY_SECONDS = 30_000;
const FIFTEEN_MINUTES = 15 * 60 * 1_000;
const BOOTSTRAP_TIMEOUT_MS = 30_000;
const LOCKED_SESSION = { user: null, locked: true, pinRole: "real" as const };

const BootstrapUnlockedSchema = z.object({
  kind: z.literal("unlocked"),
  user_id: z.number(),
  user: z.string().min(1).max(64),
  role: z.enum(["owner", "cashier", "stocker"]),
  pin_role: z.enum(["real", "decoy", "duress"]).optional(),
});

function RouteFallback() {
  return (
    <div
      role="status"
      aria-live="polite"
      aria-label="Loading page"
      className="space-y-3 py-4"
    >
      <SkeletonRow count={4} />
    </div>
  );
}

/* ── Hash routing ───────────────────────────────────────── */
const HASH_REDIRECTS: Record<string, string> = {
  "#/pos": "#/sales",
  "#/pos/inward": "#/inward",

  "#/pos/dayclose": "#/day-close",
  "#/pos/day-close": "#/day-close",
  "#/pos/reports": "#/reports/sales",
  "#/sales-report": "#/reports/sales",
  "#/items/barcodes": "#/barcodes",
};

function readTab(): AppShellTab {
  const h = typeof window !== "undefined" ? window.location.hash : "";
  if (h.startsWith("#/reports") || h.startsWith("#/sales-report")) return "sales-report";
  if (h.startsWith("#/day-close")) return "day-close";
  if (h.startsWith("#/inward")) return "inward";
  if (h.startsWith("#/sales")) return "sales";
  if (h.startsWith("#/formulas")) return "formulas";
  if (h.startsWith("#/barcodes")) return "barcodes";
  if (h.startsWith("#/items")) return "items";
  if (h.startsWith("#/customers")) return "customers";
  if (h.startsWith("#/vendors")) return "vendors";
  if (h.startsWith("#/settings")) return "settings";
  if (h.startsWith("#/health")) return "health";
  if (h.startsWith("#/logs")) return "logs";
  return "dashboard";
}

type SalesSubRoute =
  | "list" | "new" | "return" | "return-list" | "return-detail" | "sale-detail" | "edit" | "not-found";

function readSalesSubRoute(): SalesSubRoute {
  const h = window.location.hash.split("?")[0];
  if (h === "#/sales/new") return "new";
  if (h === "#/sales/return/new") return "return";
  if (h === "#/sales/return") return "return-list";
  // Ids are numeric everywhere; anything else under #/sales is a broken deep
  // link and must not silently fall through to the list with the bad URL left
  // in the address bar.
  if (/^#\/sales\/return\/\d+$/.test(h)) return "return-detail";
  if (/^#\/sales\/edit\/\d+$/.test(h)) return "edit";
  if (/^#\/sales\/\d+$/.test(h)) return "sale-detail";
  return h === "#/sales" || h === "#/sales/" ? "list" : "not-found";
}

function readFormulasSubRoute(): "list" | "detail" {
  const h = window.location.hash;
  if (h && /^#\/formulas\/\d+/.test(h)) return "detail";
  return "list";
}

function readInwardSubRoute(): "list" | "new" | "detail" {
  const h = window.location.hash.split("?")[0];
  if (h === "#/inward/new") return "new";
  const detailMatch = h.match(/^#\/inward\/(\d+)$/);
  if (detailMatch) return "detail";
  return "list";
}

function applyHashRedirect(): boolean {
  if (typeof window === "undefined") return false;
  const target = HASH_REDIRECTS[window.location.hash];
  if (target) {
    window.location.replace(target);
    return true;
  }
  return false;
}

export default function App() {
  const phase = useSecurity((s) => s.phase);
  const session = useSecurity((s) => s.session);
  const setPhase = useSecurity((s) => s.setPhase);
  const setSession = useSecurity((s) => s.setSession);
  const setLoginUsers = useSecurity((s) => s.setLoginUsers);
  const updater = useUpdater(phase === "unlocked");
  const lastTouchAt = useRef(0);
  const [bootstrapError, setBootstrapError] = useState<string | null>(null);
  const [keystoreErrorReason, setKeystoreErrorReason] = useState<string | null>(null);
  const [tab, setTab] = useState<AppShellTab>(readTab);
  const [salesRoute, setSalesRoute] = useState<SalesSubRoute>(readSalesSubRoute);
  const [inwardRoute, setInwardRoute] = useState<"list" | "new" | "detail">(readInwardSubRoute);
  const [formulasRoute, setFormulasRoute] = useState<"list" | "detail">(readFormulasSubRoute);
  /* ── Vendor modal state ───────────────────────────────── */
  const [vendorCreateOpen, setVendorCreateOpen] = useState(false);
  const [vendorEditTarget, setVendorEditTarget] = useState<Vendor | null>(null);
  const [vendorDetailTarget, setVendorDetailTarget] = useState<Vendor | null>(null);
  const [vendorPaymentTarget, setVendorPaymentTarget] = useState<Vendor | null>(null);

  /* ── Customer modal state ─────────────────────────────── */
  const [customerCreateOpen, setCustomerCreateOpen] = useState(false);
  const [customerEditTarget, setCustomerEditTarget] = useState<Customer | null>(null);
  const [customerDetailTarget, setCustomerDetailTarget] = useState<Customer | null>(null);
  const [customerPaymentTarget, setCustomerPaymentTarget] = useState<Customer | null>(null);
  const [customerTypes, setCustomerTypes] = useState<CustomerType[]>([]);
  const [refreshKey, setRefreshKey] = useState(0);
  const [showNavGuard, setShowNavGuard] = useState(false);
  const [pendingNav, setPendingNav] = useState<{ tab: AppShellTab; hash?: string } | null>(null);
  const [pendingQuit, setPendingQuit] = useState(false);
  const [wipeConfirm, setWipeConfirm] = useState(false);
  const [wipeLoading, setWipeLoading] = useState(false);

  // Fetch customer types once the app is unlocked
  useEffect(() => {
    if (phase === "unlocked") {
      listCustomerTypes().then((d) => setCustomerTypes(d ?? [])).catch((e: unknown) => {
        // eslint-disable-next-line no-console
        console.error("[App] failed to load customer types", e);
      });
    }
  }, [phase]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      unlisten = await listen("app://graceful-quit-requested", () => {
        requestGracefulQuit(() => {
          setPendingQuit(true);
          setShowNavGuard(true);
        });
      });
    })();
    return () => {
      unlisten?.();
    };
  }, []);

  /* ── Bootstrap ─────────────────────────────────────────── */
  useEffect(() => {
    let cancelled = false;
    // Rewrites the fragment in place (no document reload), so bootstrap must
    // still run — returning here left `phase` stuck on "loading" forever.
    applyHashRedirect();
    console.log("[BOOT] Calling app_bootstrap...");

    // Race the bootstrap against a timeout so the UI never hangs forever if
    // the backend is stuck on argon2 key derivation or DB contention.
    const timeout = new Promise<never>((_, reject) => {
      setTimeout(() => reject(new Error(
        `Startup timed out after ${BOOTSTRAP_TIMEOUT_MS / 1000}s. ` +
        "The shop data may be locked or the startup is taking too long."
      )), BOOTSTRAP_TIMEOUT_MS);
    });

    Promise.race([shellIpc.appBootstrap(), timeout])
      .then((b) => {
        if (cancelled) return;
        console.log("[BOOT] Bootstrap result:", JSON.stringify(b));
        if (b.kind === "first_launch") {
          setSession(LOCKED_SESSION);
          setPhase("first-launch");
        } else if (b.kind === "keystore_error") {
          setSession(LOCKED_SESSION);
          setKeystoreErrorReason(b.reason);
          setPhase("keystore-error");
        } else if (b.kind === "locked") {
          setSession(LOCKED_SESSION);
          setPhase("locked");
        } else {
          const parsed = BootstrapUnlockedSchema.safeParse(b);
          if (!parsed.success) {
            console.error("[BOOT] Bootstrap validation failed:", parsed.error.format());
            setSession(LOCKED_SESSION);
            setPhase("locked");
            return;
          }
          const v = parsed.data;
          setSession({ user: { id: v.user_id, name: v.user, role: v.role }, locked: false, pinRole: v.pin_role ?? "real" });
          setPhase("unlocked");
        }
      })
      .catch((err) => {
        if (cancelled) return;
        console.error("[BOOT] Bootstrap error:", err);
        setBootstrapError(err instanceof Error ? err.message : String(err));
        setSession(LOCKED_SESSION);
        setPhase("locked");
      });
    return () => { cancelled = true; };
  }, [setPhase, setSession]);

  /* ── Hash routing ──────────────────────────────────────── */
  const prevHash = useRef(window.location.hash);
  /* Every piece of route state is derived from the hash, so both writers —
   * the hashchange handler and executeNav — must recompute all of it here.
   * executeNav used to set only `tab`, which left the sub-route stale and
   * trapped the user in the dirty-form guard. */
  const syncRoutesFromHash = useCallback(() => {
    setTab(readTab());
    setSalesRoute(readSalesSubRoute());
    setInwardRoute(readInwardSubRoute());
    setFormulasRoute(readFormulasSubRoute());
  }, []);

  useEffect(() => {
    let suppressing = false;
    const onHash = () => {
      if (suppressing) { suppressing = false; return; }
      if (isAnyFormDirty()) {
        // Capture full target hash BEFORE restoring the old one
        const targetHash = window.location.hash;
        const targetTab = readTab();
        suppressing = true;
        // replace(), not setHash(): this undoes a navigation, so it must not
        // push an entry and eat the user's Back history.
        window.location.replace(prevHash.current);
        setPendingNav({ tab: targetTab, hash: targetHash });
        setShowNavGuard(true);
        return;
      }
      prevHash.current = window.location.hash;
      syncRoutesFromHash();
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, [syncRoutesFromHash]);

  /* ── Role downgrade: bounce off a tab this role cannot open ─ */
  // The locked phase is an early return inside App, so `tab` survives a
  // lock/unlock. A lower-privileged user unlocking on, say, #/reports/sales
  // would otherwise get an empty content area (RoleGuard has no fallback) with
  // no nav item to click away from. Same access table the sidebar filters by.
  const activeRole = session.user?.role;
  useEffect(() => {
    if (phase !== "unlocked" || !activeRole) return;
    if (roleCanAccessShellTarget(activeRole, tab)) return;
    setHash("#/");
    setTab("dashboard");
  }, [phase, activeRole, tab]);

  /* ── Activity tracking + idle auto-lock ───────────────── */
  // Single combined effect: the previous split added 6 window listeners
  // (3 for activity, 3 for idle-lock) on every phase change. Each mousemove
  // fired 6 callbacks. Consolidated to 3 callbacks per event.
  useEffect(() => {
    if (phase !== "unlocked") return;
    let idleTimer: ReturnType<typeof setTimeout>;
    const resetIdle = () => {
      clearTimeout(idleTimer);
      idleTimer = setTimeout(async () => {
        try { await lock(); } finally {
          setSession(LOCKED_SESSION);
          setPhase("locked");
        }
      }, FIFTEEN_MINUTES);
    };
    const onActivity = () => {
      const now = Date.now();
      if (now - lastTouchAt.current >= THIRTY_SECONDS) {
        lastTouchAt.current = now;
        void touchActivity().catch(() => undefined);
      }
      resetIdle();
    };
    window.addEventListener("mousemove", onActivity, { passive: true });
    window.addEventListener("keydown", onActivity);
    window.addEventListener("click", onActivity);
    window.addEventListener("touchstart", onActivity, { passive: true });
    window.addEventListener("touchend", onActivity, { passive: true });
    window.addEventListener("scroll", onActivity, { passive: true });
    window.addEventListener("wheel", onActivity, { passive: true });
    resetIdle();
    return () => {
      clearTimeout(idleTimer);
      window.removeEventListener("mousemove", onActivity);
      window.removeEventListener("keydown", onActivity);
      window.removeEventListener("click", onActivity);
      window.removeEventListener("touchstart", onActivity);
      window.removeEventListener("touchend", onActivity);
      window.removeEventListener("scroll", onActivity);
      window.removeEventListener("wheel", onActivity);
    };
  }, [phase, setPhase, setSession]);

  /* ── Lock action ───────────────────────────────────────── */
  async function lockNow() {
    try { await lock(); } finally {
      queryClient.clear();
      setSession(LOCKED_SESSION);
      setPhase("locked");
    }
  }

  async function logoutForSwitch() {
    try {
      setLoginUsers(await securityLogoutForSwitch());
    } finally {
      queryClient.clear();
      setSession(LOCKED_SESSION);
      setPhase("locked");
    }
  }

  function navigate(t: AppShellTab, hash?: string) {
    if (isAnyFormDirty()) {
      setPendingNav({ tab: t, hash });
      setShowNavGuard(true);
      return;
    }
    executeNav(t, hash);
  }

  function executeNav(t: AppShellTab, hash?: string) {
    setHash(hash ?? (t === "dashboard" ? "#/" : `#/${t}`));
    // The hash is live immediately (only the event is async), and the queued
    // hashchange is still blocked by the dirty flag when this runs from the
    // nav guard — so derive every route state here rather than waiting for it.
    syncRoutesFromHash();
  }

  const doWipe = useCallback(async () => {
    setWipeLoading(true);
    try {
      await shellIpc.wipeAndReset();
      setKeystoreErrorReason(null);
      setWipeConfirm(false);
      setSession(LOCKED_SESSION);
      setPhase("first-launch");
    } catch (e) {
      toast.error("Wipe failed: " + String(e));
    } finally {
      setWipeLoading(false);
    }
  }, [setSession, setPhase, setKeystoreErrorReason]);

  /* ── Security phases (before unlock) ────────────────────── */
  if (phase !== "loading" && phase !== "unlocked") {
    return (
      <>
        <Toaster />
        {phase === "first-launch" && <FirstLaunch />}
        {phase === "locked" && <LockScreen />}
        {phase === "restore-recovery" && <RestoreFromRecovery />}
        {phase === "keystore-error" && (
          <div className="flex min-h-screen items-center justify-center bg-background px-6 text-foreground">
            <div className="w-full max-w-md space-y-5 rounded-xl border border-border bg-card p-8 shadow-overlay">
              <div className="flex items-center gap-3">
                <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-destructive/10 text-destructive ring-1 ring-destructive/20">
                  <AlertTriangle className="h-5 w-5" aria-hidden="true" />
                </span>
                <div>
                  <p className="text-xs font-semibold uppercase tracking-wider text-destructive">Keystore error</p>
                  <h2 className="mt-0.5 text-xl font-semibold tracking-tight text-foreground">Security Store Unavailable</h2>
                </div>
              </div>
              <Alert variant="destructive" title="Action required">
                {keystoreErrorReason}
              </Alert>
              <div className="space-y-2 pt-1">
                <Button
                  className="w-full"
                  variant="secondary"
                  onClick={() => {
                    setKeystoreErrorReason(null);
                    setPhase("locked");
                  }}
                >
                  Try PIN Unlock
                </Button>
                {!wipeConfirm ? (
                  <Button
                    className="w-full"
                    variant="danger"
                    onClick={() => setWipeConfirm(true)}
                  >
                    Erase &amp; Start Fresh
                  </Button>
                ) : (
                  <div className="space-y-2 rounded-xl border border-destructive/30 bg-destructive/5 p-3">
                    <p className="text-xs leading-5 text-destructive">
                      This will permanently erase all data. Click again to confirm.
                    </p>
                    <div className="flex gap-2">
                      <Button
                        className="flex-1"
                        variant="secondary"
                        onClick={() => setWipeConfirm(false)}
                        disabled={wipeLoading}
                      >
                        Cancel
                      </Button>
                      <Button
                        className="flex-1"
                        variant="danger"
                        loading={wipeLoading}
                        onClick={doWipe}
                      >
                        Confirm Erase
                      </Button>
                    </div>
                  </div>
                )}
              </div>
            </div>
          </div>
        )}
      </>
    );
  }

  /* ── Unlocked: full app shell ──────────────────────────── */
  const user = session.user;
  const role = user?.role ?? "stocker";

  return (
    <AppShell
      activeTab={tab}
      user={user}
      bootstrapError={bootstrapError}
      onNavigate={navigate}
      onLock={lockNow}
      onLogout={logoutForSwitch}
      updater={updater}
    >
      {tab === "dashboard" && (
        <ErrorBoundary context="Dashboard">
          <Suspense fallback={<RouteFallback />}>
            <div>
              <Dashboard />
            </div>
          </Suspense>
        </ErrorBoundary>
      )}
      {tab === "sales" && (
        <RoleGuard minRole="cashier">
      {tab === "sales" && salesRoute === "new" ? (
        <ErrorBoundary context="Sales — new">
          <Suspense fallback={<RouteFallback />}>
            <div>
              <SalesPage
                user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                onExit={() => (setHash("#/sales"))}
              />
            </div>
          </Suspense>
        </ErrorBoundary>
      ) : null}
      {tab === "sales" && salesRoute === "return" ? (
        <ErrorBoundary context="Sales — return">
          <Suspense fallback={<RouteFallback />}>
            <div>
              <ReturnPage
                user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                onBack={() => (setHash("#/sales/return"))}
              />
            </div>
          </Suspense>
        </ErrorBoundary>
      ) : null}
      {tab === "sales" && salesRoute === "return-list" ? (
        <ErrorBoundary context="Sales — return list">
          <Suspense fallback={<RouteFallback />}>
            <div className="flex h-full flex-col">
              <ReturnListPage
                onCreate={() => (setHash("#/sales/return/new"))}
                onSelect={(id) => (setHash(`#/sales/return/${id}`))}
              />
            </div>
          </Suspense>
        </ErrorBoundary>
      ) : null}
      {tab === "sales" && salesRoute === "return-detail" ? (() => {
        const match = window.location.hash.match(/^#\/sales\/return\/(\d+)$/);
        const id = match ? Number(match[1]) : 0;
        return (
          <ErrorBoundary context="Sales — return detail">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <ReturnDetailPage
                  id={id}
                  onBack={() => (setHash("#/sales/return"))}
                />
              </div>
            </Suspense>
          </ErrorBoundary>
        );
      })() : null}
      {tab === "sales" && salesRoute === "list" ? (
        <ErrorBoundary context="Sales — list">
          <Suspense fallback={<RouteFallback />}>
            <div className="flex h-full flex-col">
              <SalesListPage onCreate={() => (setHash("#/sales/new"))} />
            </div>
          </Suspense>
        </ErrorBoundary>
      ) : null}
      {tab === "sales" && salesRoute === "sale-detail" ? (() => {
        const match = window.location.hash.match(/^#\/sales\/(\d+)$/);
        const id = match ? Number(match[1]) : 0;
        return (
          <ErrorBoundary context="Sales — detail">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <SaleDetailPage
                  id={id}
                  onBack={() => (setHash("#/sales"))}
                  onEdit={(sale) => (setHash(`#/sales/edit/${sale.id}`))}
                  onConvert={async (sale) => {
                    try {
                      const { convertToFbill } = await import("./pos/api");
                      const newId = await convertToFbill(sale.id);
                      toast.success("Converted to FBill");
                      setHash(`#/sales/edit/${newId}`);
                    } catch (e) {
                      console.error(e);
                      toast.error("Failed to convert");
                    }
                  }}
                />
              </div>
            </Suspense>
          </ErrorBoundary>
        );
      })() : null}
      {tab === "sales" && salesRoute === "edit" ? (() => {
        const match = window.location.hash.match(/^#\/sales\/edit\/(\d+)$/);
        const id = match ? Number(match[1]) : 0;
        return (
          <ErrorBoundary context="Sales — edit">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <SalesPage
                  user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                  onExit={() => (setHash("#/sales"))}
                  editSaleId={id}
                />
              </div>
            </Suspense>
          </ErrorBoundary>
        );
      })() : null}
      {tab === "sales" && salesRoute === "not-found" ? (
        <EmptyState
          title="Page not found"
          description={`No sales page matches ${window.location.hash}.`}
          primary={
            <Button type="button" onClick={() => setHash("#/sales")}>
              Back to sales
            </Button>
          }
        />
      ) : null}
        </RoleGuard>
      )}
      {tab === "inward" && (
        <RoleGuard minRole="cashier">
      {tab === "inward" && inwardRoute === "new" ? (
        <ErrorBoundary context="Inward — new">
          <Suspense fallback={<RouteFallback />}>
            <div>
              <InwardPage
                user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                onExit={() => (setHash("#/inward"))}
              />
            </div>
          </Suspense>
        </ErrorBoundary>
      ) : null}
      {tab === "inward" && inwardRoute === "list" ? (
        <ErrorBoundary context="Inward — list">
          <Suspense fallback={<RouteFallback />}>
            <div className="flex h-full flex-col">
              <InwardListPage
                onCreate={() => (setHash("#/inward/new"))}
                onSelect={(id) => (setHash(`#/inward/${id}`))}
              />
            </div>
          </Suspense>
        </ErrorBoundary>
      ) : null}
      {tab === "inward" && inwardRoute === "detail" ? (() => {
        const match = window.location.hash.match(/^#\/inward\/(\d+)$/);
        const id = match ? Number(match[1]) : 0;
        return (
          <ErrorBoundary context="Inward — detail">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <InwardDetailPage
                  id={id}
                  onBack={() => (setHash("#/inward"))}
                />
              </div>
            </Suspense>
          </ErrorBoundary>
        );
      })() : null}
        </RoleGuard>
      )}
      {tab === "sales-report" && (
        <RoleGuard minRole="owner">
          <ErrorBoundary context="Reports">
            <Suspense fallback={<RouteFallback />}>
              <div>
                {(() => {
                  const h = window.location.hash;
                  let section: "sales" | "inventory" | "customers" = "sales";
                  if (h.startsWith("#/reports/inventory")) section = "inventory";
                  else if (h.startsWith("#/reports/customers")) section = "customers";
                  return (
                    <ReportsPage
                      user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                      section={section}
                    />
                  );
                })()}
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {tab === "day-close" && (
        <RoleGuard minRole="owner">
          <ErrorBoundary context="Close Day">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <DayClosePage user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }} />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {tab === "items" && (
        <div className="flex h-full flex-col gap-3">
          <PageHeader title="Items" description="Manage products, stock levels, pricing, and locations." accent="slate" />
          <ErrorBoundary context="Items">
            <Suspense fallback={<RouteFallback />}>
              <ItemList role={role} />
            </Suspense>
          </ErrorBoundary>
        </div>
      )}
      {tab === "formulas" && formulasRoute === "list" ? (
        <div className="space-y-3">
          <PageHeader title="Shade formulas" description="Find and maintain repeatable paint mixing formulas." accent="slate" />
          <ErrorBoundary context="Formulas">
            <Suspense fallback={<RouteFallback />}>
              <FormulasPage role={role} />
            </Suspense>
          </ErrorBoundary>
        </div>
      ) : null}
      {tab === "formulas" && formulasRoute === "detail" ? (() => {
        const match = window.location.hash.match(/^#\/formulas\/(\d+)/);
        const id = match ? Number(match[1]) : 0;
        return (
          <ErrorBoundary context="Formula details">
            <Suspense fallback={<RouteFallback />}>
              <FormulaDetailsPage
                id={id}
                role={role}
                onBack={() => (setHash("#/formulas"))}
              />
            </Suspense>
          </ErrorBoundary>
        );
      })() : null}
      {tab === "barcodes" && (
        <div className="space-y-3">
          <PageHeader title="Barcode Labels" description="Prepare and print product labels for supported printers." accent="slate" />
          <ErrorBoundary context="Barcode Labels">
            <Suspense fallback={<RouteFallback />}>
              <BulkLabelsPage />
            </Suspense>
          </ErrorBoundary>
        </div>
      )}
      {tab === "vendors" && (
        <RoleGuard minRole="cashier">
          <ErrorBoundary context="Vendors">
            <Suspense fallback={<RouteFallback />}>
              <div className="flex h-full flex-col">
                <VendorList
                  role={role}
                  refreshKey={refreshKey}
                  onCreate={() => setVendorCreateOpen(true)}
                  onSelect={(v) => setVendorDetailTarget(v)}
                  onRecordPayment={(v) => setVendorPaymentTarget(v)}
                />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {tab === "customers" && (
        <RoleGuard minRole="cashier">
          <ErrorBoundary context="Customers">
            <Suspense fallback={<RouteFallback />}>
              <div className="flex h-full flex-col">
                <CustomerList
                  role={role}
                  refreshKey={refreshKey}
                  onCreate={() => setCustomerCreateOpen(true)}
                  onSelect={(c) => setCustomerDetailTarget(c)}
                  onRecordPayment={(c) => setCustomerPaymentTarget(c)}
                />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {tab === "settings" && (
        <RoleGuard minRole="owner">
          <ErrorBoundary context="Settings">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <SettingsPage updater={updater} />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {tab === "health" && (
        <RoleGuard minRole="owner">
          <ErrorBoundary context="Health">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <MasterHealthPage />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {tab === "logs" && (
        <RoleGuard minRole="owner">
          <ErrorBoundary context="Logs">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <AdminLogs />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}

      {/* ── Vendor modals ──────────────────────────────── */}
      <InlineDialog
        open={vendorCreateOpen}
        onClose={() => setVendorCreateOpen(false)}
        title="Add vendor"
      >
        <VendorForm
          mode="create"
          onSaved={(v) => { setVendorCreateOpen(false); setRefreshKey((k) => k + 1); setVendorDetailTarget(v); }}
          onCancel={() => setVendorCreateOpen(false)}
        />
      </InlineDialog>

      <InlineDialog
        open={!!vendorEditTarget}
        onClose={() => setVendorEditTarget(null)}
        title="Edit vendor"
      >
        {vendorEditTarget && (
          <VendorForm
            mode="edit"
            initial={vendorEditTarget}
            onSaved={(v) => { setVendorEditTarget(null); setRefreshKey((k) => k + 1); setVendorDetailTarget(v); }}
            onCancel={() => setVendorEditTarget(null)}
          />
        )}
      </InlineDialog>

      <InlineDialog
        open={!!vendorPaymentTarget}
        onClose={() => setVendorPaymentTarget(null)}
        title="Record vendor payment"
      >
        {vendorPaymentTarget && (
          <VendorPaymentForm
            vendor={vendorPaymentTarget}
            onSaved={() => { setVendorPaymentTarget(null); setRefreshKey((k) => k + 1); }}
            onCancel={() => setVendorPaymentTarget(null)}
          />
        )}
      </InlineDialog>

      <InlineDialog
        open={!!vendorDetailTarget}
        onClose={() => setVendorDetailTarget(null)}
        title="Vendor details"
        size="lg"
      >
        {vendorDetailTarget && (
          <VendorDetail
            vendor={vendorDetailTarget}
            onEdit={(v) => { setVendorDetailTarget(null); setVendorEditTarget(v); }}
            onRecordPayment={(v) => { setVendorDetailTarget(null); setVendorPaymentTarget(v); }}
          />
        )}
      </InlineDialog>

      {/* ── Customer modals ────────────────────────────── */}
      <InlineDialog
        open={customerCreateOpen}
        onClose={() => setCustomerCreateOpen(false)}
        title="Add customer"
      >
        <CustomerForm
          mode="create"
          types={customerTypes}
          onSaved={() => { setCustomerCreateOpen(false); setRefreshKey((k) => k + 1); toast.success("Customer created"); }}
          onCancel={() => setCustomerCreateOpen(false)}
        />
      </InlineDialog>

      <InlineDialog
        open={!!customerEditTarget}
        onClose={() => setCustomerEditTarget(null)}
        title="Edit customer"
      >
        {customerEditTarget && (
          <CustomerForm
            mode="edit"
            initial={customerEditTarget}
            types={customerTypes}
            onSaved={(c) => { setCustomerEditTarget(null); setRefreshKey((k) => k + 1); }}
            onCancel={() => setCustomerEditTarget(null)}
          />
        )}
      </InlineDialog>

      <InlineDialog
        open={!!customerDetailTarget}
        onClose={() => setCustomerDetailTarget(null)}
        title="Customer details"
        size="lg"
      >
        {customerDetailTarget && (
          <CustomerDetail
            customer={customerDetailTarget}
            onEdit={() => { setCustomerDetailTarget(null); setCustomerEditTarget(customerDetailTarget); }}
            onRecordPayment={() => { setCustomerDetailTarget(null); setCustomerPaymentTarget(customerDetailTarget); }}
          />
        )}
      </InlineDialog>

      <InlineDialog
        open={!!customerPaymentTarget}
        onClose={() => setCustomerPaymentTarget(null)}
        title="Record customer payment"
      >
        {customerPaymentTarget && (
          <CustomerPaymentForm
            customer={customerPaymentTarget}
            onSaved={() => { setCustomerPaymentTarget(null); setRefreshKey((k) => k + 1); }}
            onCancel={() => setCustomerPaymentTarget(null)}
          />
        )}
      </InlineDialog>

      <UnsavedChangesModal
        open={showNavGuard}
        onSaveDraft={() => {
          const nav = pendingNav;
          const shouldQuit = pendingQuit;
          setShowNavGuard(false);
          setPendingNav(null);
          setPendingQuit(false);
          if (shouldQuit) void getCurrentWindow().close();
          if (nav) executeNav(nav.tab, nav.hash);
        }}
        onCancel={() => {
          setShowNavGuard(false);
          setPendingNav(null);
          setPendingQuit(false);
        }}
      />
    </AppShell>
  );
}
