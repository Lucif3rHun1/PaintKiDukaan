import { cmdQuitApp, ipc as shellIpc } from "./shell/lib/ipc";
import { type LockAcknowledgement, logoutForSwitch as securityLogoutForSwitch, touchActivity } from "./lib/security/ipc";
import { toast } from "./lib/feedback/toast";
import { Button, EmptyState, PageHeader, SkeletonRow, Toaster } from "./components/ui";
import logo from "./assets/logo-64.png";
import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { z } from "zod";

/* ── Security UI ─────────────────────────────────────────── */
import { AppLockStatus, applyNativeSessionLock, applyTrayLockRequest, requestAppLock } from "./lib/security/appLock";
import { clearIdleCheckpoint } from "./lib/security/idleCheckpoint";
import { FirstLaunch } from "./lib/security/firstLaunch";
import { KeystoreError, wipeErrorMessage } from "./lib/security/keystoreError";
import { LockScreen } from "./lib/security/lockScreen";
import { UsbGateContext, usbAdmissionOpen, useUsbGateMonitor } from "./lib/security/usb";
import { UsbGateBlocker } from "./lib/security/usbGateView";
import { RestoreFromRecovery } from "./lib/security/restoreFromRecovery";
import { isSessionGeneration, LOCKED_SESSION, takeUiLease, useSecurity } from "./lib/security/state";
import { RoleGuard } from "./lib/security/roleGuard";
import { queryClient } from "./lib/query/queryClient";

/* ── POS UI (Slice C) ────────────────────────────────────── */
import { AppShell } from "./shell/AppShell";
import { HASH_REDIRECTS, parseHash } from "./shell/routing";
import { routes } from "./lib/routes";
import { roleCanAccessShellTarget } from "./shell/access";
import { ErrorBoundary } from "./components/ui/ErrorBoundary";
import { UnsavedChangesModal } from "./components/ui/UnsavedChangesModal";
import { getNavGuardActions, isAnyFormDirty, resetAllFormsDirty } from "./pos/hooks";
import { isModalOpen } from "./lib/shortcuts";
import { extractError } from "./lib/extractError";
import { setHash } from "./lib/navigate";
import { useUpdater } from "./shell/hooks/useUpdater";

async function requestGracefulQuit(
  generation: number,
  requestConfirmation: () => void,
  guardPending = false,
): Promise<void> {
  const needsConfirmation = guardPending || isAnyFormDirty();
  await emit("app://graceful-quit-acknowledged", {
    generation,
    needs_confirmation: needsConfirmation,
  });
  if (needsConfirmation || isAnyFormDirty()) {
    requestConfirmation();
    return;
  }
  await cmdQuitApp();
}

/* Route pages are split into per-route Vite chunks via React.lazy so the
 * initial bundle ships only the shell + Dashboard. The `.then(m => ({ default: m.X }))`
 * wrapper is required because most pages use named exports. */
const ItemList = lazy(() =>
  import("./domain/items/ItemList").then((m) => ({ default: m.ItemList })),
);
const GroupList = lazy(() =>
  import("./domain/items/GroupList").then((m) => ({ default: m.GroupList })),
);
const GroupDetailPage = lazy(() =>
  import("./domain/items/GroupDetailPage").then((m) => ({ default: m.GroupDetailPage })),
);
const NewGroupPage = lazy(() =>
  import("./domain/items/GroupEditor").then((m) => ({ default: m.NewGroupPage })),
);
const ItemDetailPage = lazy(() =>
  import("./domain/items/ItemDetailPage").then((m) => ({ default: m.ItemDetailPage })),
);
const ItemFormPage = lazy(() =>
  import("./domain/items/ItemForm").then((m) => ({ default: m.ItemFormPage })),
);
const FormulasPage = lazy(() =>
  import("./domain/formulas/FormulasPage").then((m) => ({ default: m.FormulasPage })),
);
const FormulaDetailsPage = lazy(() =>
  import("./domain/formulas/FormulaDetailsPage").then((m) => ({ default: m.FormulaDetailsPage })),
);
const FormulaFormPage = lazy(() =>
  import("./domain/formulas/FormulaForm").then((m) => ({ default: m.FormulaFormPage })),
);
const BulkLabelsPage = lazy(() =>
  import("./barcodes/BulkLabelsPage").then((m) => ({ default: m.BulkLabelsPage })),
);
const CustomerList = lazy(() =>
  import("./domain/customers/CustomerList").then((m) => ({ default: m.CustomerList })),
);
const CustomerDetailPage = lazy(() =>
  import("./domain/customers/CustomerDetailPage").then((m) => ({ default: m.CustomerDetailPage })),
);
const VendorList = lazy(() =>
  import("./domain/vendors/VendorList").then((m) => ({ default: m.VendorList })),
);
const VendorDetailPage = lazy(() =>
  import("./domain/vendors/VendorDetailPage").then((m) => ({ default: m.VendorDetailPage })),
);
const SalesPage = lazy(() => import("./pos/sales/SalesPage"));
const HeldBillsPage = lazy(() =>
  import("./pos/heldBills/HeldBillsPage").then((m) => ({ default: m.HeldBillsPage })),
);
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
const DayCloseListPage = lazy(() =>
  import("./pos/dayClose/DayCloseListPage").then((m) => ({ default: m.DayCloseListPage })),
);
const CloseDayPage = lazy(() =>
  import("./pos/dayClose/CloseDayPage").then((m) => ({ default: m.CloseDayPage })),
);
const DayCloseDetailPage = lazy(() =>
  import("./pos/dayClose/DayCloseDetailPage").then((m) => ({ default: m.DayCloseDetailPage })),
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

const BootstrapUnlockedSchema = z.object({
  kind: z.literal("unlocked"),
  user_id: z.number(),
  user: z.string().min(1).max(64),
  role: z.enum(["owner", "cashier", "stocker"]),
  pin_role: z.enum(["real", "decoy", "duress"]).optional(),
  generation: z.string().refine(isSessionGeneration).optional(),
}).refine((value) => value.generation === undefined || value.pin_role !== undefined);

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

export default function App() {
  const phase = useSecurity((s) => s.phase);
  const session = useSecurity((s) => s.session);
  const setPhase = useSecurity((s) => s.setPhase);
  const setSession = useSecurity((s) => s.setSession);
  const acceptSession = useSecurity((s) => s.acceptSession);
  const setLoginUsers = useSecurity((s) => s.setLoginUsers);
  const usbGate = useUsbGateMonitor();
  const usbOpen = usbAdmissionOpen(usbGate.status);
  const refreshUsbGate = usbGate.refresh;
  const currentUsbStatus = usbGate.current;
  const presentedSession = useRef<typeof session | null>(null);
  const previousPhase = useRef(phase);
  const updater = useUpdater(phase === "unlocked" && usbOpen);
  const lastTouchAt = useRef(0);
  const [bootstrapError, setBootstrapError] = useState<string | null>(null);
  const [keystoreErrorReason, setKeystoreErrorReason] = useState<string | null>(null);
  const [hash, setHashState] = useState(() => window.location.hash);
  const route = parseHash(hash);
  const [showNavGuard, setShowNavGuard] = useState(false);
  const [pendingNav, setPendingNav] = useState<string | null>(null);
  const pendingQuit = useRef(false);
  const guardBusy = useRef(false);

  useLayoutEffect(() => {
    if (phase !== "unlocked") presentedSession.current = null;
    else if (usbOpen) presentedSession.current = session;
  }, [phase, session, usbOpen]);

  useLayoutEffect(() => {
    const previous = previousPhase.current;
    previousPhase.current = phase;
    if (phase === "locked" && (previous === "first-launch" || previous === "restore-recovery")
        && currentUsbStatus()?.state !== "unsupported") {
      void refreshUsbGate();
    }
  }, [phase, currentUsbStatus, refreshUsbGate]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    let unlistenLock: (() => void) | undefined;
    let unlistenTrayLock: (() => void) | undefined;
    void listen<number>("app://graceful-quit-requested", ({ payload }) => {
      if (disposed) return;
      void requestGracefulQuit(payload, () => {
        if (disposed) return;
        pendingQuit.current = true;
        setShowNavGuard(true);
      }, pendingQuit.current || guardBusy.current)
        .catch((e) => toast.error(`Could not quit: ${extractError(e)}`));
    }).then((dispose) => {
      if (disposed) dispose();
      else unlisten = dispose;
    }).catch((e) => console.error("Could not listen for quit requests:", e));
    void listen<LockAcknowledgement>("tray:lock", ({ payload }) => {
      if (!disposed) applyTrayLockRequest(payload);
    }).then((dispose) => {
      if (disposed) dispose();
      else unlistenTrayLock = dispose;
    }).catch((e) => console.error("Could not listen for tray lock:", e));
    // Native teardown is separate from an in-flight app lock request.
    void listen<LockAcknowledgement>("app://session-locked", ({ payload }) => {
      if (!disposed) applyNativeSessionLock(payload);
    }).then((dispose) => {
      if (disposed) dispose();
      else unlistenLock = dispose;
    }).catch((e) => console.error("Could not listen for session lock:", e));
    return () => {
      disposed = true;
      unlisten?.();
      unlistenLock?.();
      unlistenTrayLock?.();
    };
  }, []);

  /* ── Bootstrap ─────────────────────────────────────────── */
  useEffect(() => {
    let cancelled = false;
    const live = takeUiLease();
    // Rewrites the fragment in place (no document reload), so bootstrap must
    // still run — returning here left `phase` stuck on "loading" forever.
    const redirect = HASH_REDIRECTS[window.location.hash];
    if (redirect) window.location.replace(redirect);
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
        if (cancelled || !live()) return;
        void refreshUsbGate();
        console.log("[BOOT] Bootstrap phase:", b.kind);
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
            setPhase("lock-failed");
            return;
          }
          const v = parsed.data;
          acceptSession({
            user: { id: v.user_id, name: v.user, role: v.role },
            locked: false,
            pinRole: v.pin_role ?? null,
            generation: v.generation,
          });
        }
      })
      .catch((err) => {
        if (cancelled || !live()) return;
        void refreshUsbGate();
        console.error("[BOOT] Bootstrap error:", err);
        setBootstrapError(err instanceof Error ? err.message : String(err));
        setSession(LOCKED_SESSION);
        setPhase("locked");
      });
    return () => { cancelled = true; };
  }, [acceptSession, refreshUsbGate, setPhase, setSession]);

  /* ── Hash routing ──────────────────────────────────────── */
  const prevHash = useRef(window.location.hash);
  useEffect(() => {
    let suppressing = false;
    const onHash = () => {
      if (suppressing) { suppressing = false; return; }
      if (isAnyFormDirty()) {
        // Capture full target hash BEFORE restoring the old one
        const targetHash = window.location.hash;
        suppressing = true;
        // replace(), not setHash(): this undoes a navigation, so it must not
        // push an entry and eat the user's Back history.
        window.location.replace(prevHash.current);
        // A page dialog is already asking: never stack a second overlay on it.
        // Its Save/Discard resolves the dirty state; the user re-tries the nav.
        if (isModalOpen()) return;
        setPendingNav(targetHash);
        setShowNavGuard(true);
        return;
      }
      prevHash.current = window.location.hash;
      if (useSecurity.getState().phase === "unlocked") clearIdleCheckpoint();
      setHashState(window.location.hash);
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  /* ── Role downgrade: bounce off a tab this role cannot open ─ */
  // The locked phase is an early return inside App, so `tab` survives a
  // lock/unlock. A lower-privileged user unlocking on, say, #/reports/sales
  // would otherwise get an empty content area (RoleGuard has no fallback) with
  // no nav item to click away from. Same access table the sidebar filters by.
  const activeRole = session.user?.role;
  useEffect(() => {
    if (phase !== "unlocked" || !activeRole) return;
    if (roleCanAccessShellTarget(activeRole, route.tab)) return;
    setHash(routes.dashboard);
    setHashState(routes.dashboard);
  }, [phase, activeRole, route.tab]);

  /* ── Activity tracking + idle auto-lock ───────────────── */
  // Single combined effect: the previous split added 6 window listeners
  // (3 for activity, 3 for idle-lock) on every phase change. Each mousemove
  // fired 6 callbacks. Consolidated to 3 callbacks per event.
  useEffect(() => {
    if (phase !== "unlocked" || !usbOpen) return;
    let idleTimer: ReturnType<typeof setTimeout>;
    const resetIdle = () => {
      clearTimeout(idleTimer);
      idleTimer = setTimeout(requestAppLock, FIFTEEN_MINUTES);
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
  }, [phase, usbOpen]);

  /* ── Locked however it happened (button, idle, tray, backend session gone):
        no shop data stays in the query cache or the window title. ── */
  useEffect(() => {
    if (phase === "unlocked") return;
    setShowNavGuard(false);
    setPendingNav(null);
    pendingQuit.current = false;
    queryClient.clear();
    document.title = "PaintKiDukaan";
  }, [phase]);

  useEffect(() => {
    if (phase !== "unlocked" || usbOpen) return;
    document.title = "PaintKiDukaan";
    const suppressShellShortcuts = (event: KeyboardEvent) => event.stopPropagation();
    document.addEventListener("keydown", suppressShellShortcuts);
    return () => document.removeEventListener("keydown", suppressShellShortcuts);
  }, [phase, usbOpen]);

  /* ── Lock action ───────────────────────────────────────── */
  async function logoutForSwitch() {
    clearIdleCheckpoint();
    setPhase("locking");
    const live = takeUiLease();
    try {
      const users = await securityLogoutForSwitch();
      if (live()) {
        setSession(LOCKED_SESSION);
        setLoginUsers(users);
        setPhase("locked");
      }
    } catch {
      if (live()) setPhase("lock-failed");
    }
  }

  function navigate(target: string) {
    // Already there (e.g. Ctrl+N on New sale): nothing to guard.
    if (target === window.location.hash) return;
    if (isAnyFormDirty()) {
      // A page dialog is already asking: never stack the guard on top of it.
      if (isModalOpen()) return;
      setPendingNav(target);
      setShowNavGuard(true);
      return;
    }
    executeNav(target);
  }

  function executeNav(target: string) {
    setHash(target);
    // The hash is live immediately (only the event is async), and the queued
    // hashchange is still blocked by the dirty flag when this runs from the
    // nav guard — so derive the route here rather than waiting for it.
    setHashState(window.location.hash);
  }

  /* The mounted dirty page owns its draft: the guard runs that page's
     registered save/discard cores, then completes the pending nav or quit.
     No save action (edits, master forms) means no Save button — Discard +
     Cancel only. A failed save keeps the user on the page. */
  const guardActions = showNavGuard ? getNavGuardActions() : null;

  function resetGuard() {
    setShowNavGuard(false);
    setPendingNav(null);
    pendingQuit.current = false;
  }

  async function handleGuardAction(action?: () => Promise<void>) {
    if (guardBusy.current) return;
    guardBusy.current = true;
    const live = takeUiLease();
    try {
      if (action) {
        await action();
        if (!live()) return;
        if (pendingQuit.current && isAnyFormDirty()) {
          toast.error("Some changes are still unsaved. The app was not closed.");
          return;
        }
      } else if (!pendingQuit.current) {
        resetAllFormsDirty();
      }
      const shouldQuit = pendingQuit.current;
      resetGuard();
      if (shouldQuit) await cmdQuitApp();
      else if (pendingNav) executeNav(pendingNav);
    } catch (e) {
      if (live()) toast.error(extractError(e));
    } finally {
      guardBusy.current = false;
    }
  }

  const doWipe = useCallback(async () => {
    try {
      await shellIpc.wipeAndReset();
      setKeystoreErrorReason(null);
      setSession(LOCKED_SESSION);
      setPhase("first-launch");
    } catch (e) {
      toast.error("Wipe failed: " + wipeErrorMessage(e));
    }
  }, [setSession, setPhase, setKeystoreErrorReason]);

  /* ── Security phases (before unlock) ────────────────────── */
  if (phase === "locking" || phase === "lock-failed") {
    return <AppLockStatus pending={phase === "locking"} />;
  }
  if (phase !== "loading" && phase !== "unlocked") {
    if (phase === "locked") return <LockScreen usbGate={usbGate} />;
    return (
      <>
        {(phase === "first-launch" || phase === "keystore-error") && <Toaster />}
        {phase === "first-launch" && <FirstLaunch usbGate={usbGate} />}
        {phase === "restore-recovery" && <RestoreFromRecovery usbBlocked={!usbOpen} />}
        {phase === "keystore-error" && (
          <KeystoreError
            reason={keystoreErrorReason}
            onTryPin={() => {
              setKeystoreErrorReason(null);
              setPhase("locked");
            }}
            onWipe={doWipe}
          />
        )}
      </>
    );
  }
  if (!usbOpen && (phase === "loading" || presentedSession.current !== session)) {
    return <UsbGateBlocker gate={usbGate} />;
  }

  /* ── Unlocked: full app shell ──────────────────────────── */
  const user = session.user;
  const role = user?.role ?? "stocker";

  return (
    <UsbGateContext.Provider value={usbGate}>
    {!usbOpen && <UsbGateBlocker gate={usbGate} />}
    <div className={usbOpen ? "contents" : undefined} hidden={!usbOpen} inert={!usbOpen}>
    <AppShell
      route={route}
      hash={hash}
      user={user}
      bootstrapError={bootstrapError}
      onNavigate={navigate}
      onLock={requestAppLock}
      onLogout={logoutForSwitch}
      updater={updater}
    >
      {route.tab === "dashboard" && (
        <ErrorBoundary context="Dashboard">
          <Suspense fallback={<RouteFallback />}>
            <div>
              <Dashboard />
            </div>
          </Suspense>
        </ErrorBoundary>
      )}
      {route.tab === "sales" && (
        <RoleGuard minRole="cashier">
          {route.view === "new" ? (
            <ErrorBoundary context="Sales — new">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <SalesPage
                    user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                  />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "return-new" ? (
            <ErrorBoundary context="Sales — return">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <ReturnPage />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "return-list" ? (
            <ErrorBoundary context="Sales — return list">
              <Suspense fallback={<RouteFallback />}>
                <div className="flex h-full flex-col">
                  <ReturnListPage onCreate={() => setHash(routes.newReturn)} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "return-detail" ? (
            <ErrorBoundary context="Sales — return detail">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <ReturnDetailPage id={route.id} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "held" ? (
            <ErrorBoundary context="Sales — held bills">
              <Suspense fallback={<RouteFallback />}>
                <div className="flex h-full flex-col">
                  <HeldBillsPage />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "held-resume" ? (
            <ErrorBoundary context="Sales — resume held bill">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <SalesPage
                    user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                    heldId={route.id}
                  />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "list" ? (
            <ErrorBoundary context="Sales — list">
              <Suspense fallback={<RouteFallback />}>
                <div className="flex h-full flex-col">
                  <SalesListPage onCreate={() => setHash(routes.newSale)} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "detail" ? (
            <ErrorBoundary context="Sales — detail">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <SaleDetailPage id={route.id} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "edit" ? (
            <ErrorBoundary context="Sales — edit">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <SalesPage
                    user={{ id: user?.id ?? 0, name: user?.name ?? "Owner", role }}
                    editSaleId={route.id}
                  />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
        </RoleGuard>
      )}
      {route.tab === "inward" && (
        <RoleGuard minRole="stocker">
          {route.view === "new" ? (
            <ErrorBoundary context="Inward — new">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <InwardPage />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "list" ? (
            <ErrorBoundary context="Inward — list">
              <Suspense fallback={<RouteFallback />}>
                <div className="flex h-full flex-col">
                  <InwardListPage onCreate={() => setHash(routes.newInward)} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "detail" ? (
            <ErrorBoundary context="Inward — detail">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <InwardDetailPage id={route.id} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
        </RoleGuard>
      )}
      {route.tab === "sales-report" && (
        <RoleGuard minRole="owner">
          <ErrorBoundary context="Reports">
            <Suspense fallback={<RouteFallback />}>
              <div>
                <ReportsPage section={route.section} />
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {route.tab === "day-close" && (
        <RoleGuard minRole="owner">
          {route.view === "list" ? (
            <ErrorBoundary context="Day Close — list">
              <Suspense fallback={<RouteFallback />}>
                <div className="flex h-full flex-col">
                  <DayCloseListPage />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "new" ? (
            <ErrorBoundary context="Close Day">
              <Suspense fallback={<RouteFallback />}>
                <div>
                  <CloseDayPage />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
          {route.view === "detail" ? (
            <ErrorBoundary context="Day Close — detail">
              <Suspense fallback={<RouteFallback />}>
                <div className="flex h-full flex-col">
                  <DayCloseDetailPage key={route.day} day={route.day} />
                </div>
              </Suspense>
            </ErrorBoundary>
          ) : null}
        </RoleGuard>
      )}
      {route.tab === "items" && (
        <RoleGuard minRole="stocker">
          <ErrorBoundary context="Inventory">
            <Suspense fallback={<RouteFallback />}>
              <div className="flex h-full flex-col">
                {route.view === "detail" ? (
                  <ItemDetailPage key={route.id} id={route.id} role={role} />
                ) : route.view === "edit" ? (
                  <ItemFormPage key={route.id} id={route.id} role={role} />
                ) : route.view === "new" ? (
                  <ItemFormPage role={role} />
                ) : route.view === "group-new" ? (
                  <NewGroupPage />
                ) : route.view === "group-detail" ? (
                  <GroupDetailPage key={route.id} id={route.id} role={role} />
                ) : route.view === "variations" ? (
                  <ItemList role={role} />
                ) : (
                  <GroupList role={role} />
                )}
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {route.tab === "formulas" && (
        <ErrorBoundary context="Formulas">
          <Suspense fallback={<RouteFallback />}>
            <div className="flex h-full flex-col">
              {route.view === "detail" ? (
                <FormulaDetailsPage key={route.id} id={route.id} role={role} />
              ) : route.view === "new" ? (
                <FormulaFormPage role={role} />
              ) : (
                <FormulasPage role={role} />
              )}
            </div>
          </Suspense>
        </ErrorBoundary>
      )}
      {route.tab === "barcodes" && (
        <ErrorBoundary context="Barcode Labels">
          <Suspense fallback={<RouteFallback />}>
            <div className="flex h-full flex-col">
              <BulkLabelsPage />
            </div>
          </Suspense>
        </ErrorBoundary>
      )}
      {route.tab === "vendors" && (
        <RoleGuard minRole="cashier">
          <ErrorBoundary context="Vendors">
            <Suspense fallback={<RouteFallback />}>
              <div className="flex h-full flex-col">
                {route.view === "detail" ? (
                  <VendorDetailPage key={route.id} id={route.id} role={role} />
                ) : (
                  <VendorList role={role} />
                )}
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {route.tab === "customers" && (
        <RoleGuard minRole="cashier">
          <ErrorBoundary context="Customers">
            <Suspense fallback={<RouteFallback />}>
              <div className="flex h-full flex-col">
                {route.view === "detail" ? (
                  <CustomerDetailPage key={route.id} id={route.id} role={role} />
                ) : (
                  <CustomerList role={role} />
                )}
              </div>
            </Suspense>
          </ErrorBoundary>
        </RoleGuard>
      )}
      {route.tab === "settings" && (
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
      {route.tab === "health" && (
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
      {route.tab === "logs" && (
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
      {route.tab === "not-found" && (
        <EmptyState
          title="Page not found"
          description={`No page matches ${hash}.`}
          primary={
            <Button type="button" onClick={() => navigate(routes.dashboard)}>
              Go to dashboard
            </Button>
          }
        />
      )}

      <UnsavedChangesModal
        open={showNavGuard}
        onSaveDraft={guardActions?.saveDraft ? () => void handleGuardAction(guardActions.saveDraft) : undefined}
        onDiscard={() => void handleGuardAction(guardActions?.discard)}
        onCancel={() => { if (!guardBusy.current) resetGuard(); }}
      />
    </AppShell>
    </div>
    </UsbGateContext.Provider>
  );
}
