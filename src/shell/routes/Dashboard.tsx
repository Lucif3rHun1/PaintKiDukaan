import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { Alert, Badge, Button, LoadError, Skeleton, TabsLegacy, type TabItem } from "../../components/ui";
import { formatYyyymmdd, shiftDaysLocal } from "../../lib/date";
import { listDayClose } from "../../pos/api";
import { useSecurity } from "../../lib/security/state";
import { useShortcut } from "../../lib/shortcuts";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { listAlerts, markAlertRead, ALERTS_QUERY_KEY, type Alert as AlertRow, type Severity } from "../../domain/alerts";
import { alertHref, isAlertReadBy } from "../components/AlertBell";
import { roleCanOpenHref } from "../access";
import { CashierTodayTab } from "./dashboard/CashierTodayTab";
import { QuickActionsBar } from "./dashboard/QuickActionsBar";
import {
  dashboardTabsForRole,
  roleCanReadAlerts,
  roleCanReadBusiness,
  roleCanReadDayClose,
  type DashTab,
} from "./dashboard/access";
import { invalidateAlerts, invalidateDashboard } from "../../lib/query";

const BusinessTab = lazy(() =>
  import("./dashboard/BusinessTab").then((module) => ({ default: module.BusinessTab })),
);
const InventoryTab = lazy(() =>
  import("./dashboard/InventoryTab").then((module) => ({ default: module.InventoryTab })),
);

const STAGGER = {
  dayClose: 60_000,
  alerts: 26_000,
};

const DASH_TABS: ReadonlyArray<TabItem<DashTab>> = [
  { id: "business", label: "Business" },
  { id: "inventory", label: "Stock" },
];

const severityToAlertVariant: Record<Severity, "destructive" | "warning" | "info"> = {
  error: "destructive",
  warning: "warning",
  info: "info",
};

const severityRank: Record<Severity, number> = {
  error: 0,
  warning: 1,
  info: 2,
};

const MAX_ALERT_LINES = 3;

/** Unresolved alerts this user hasn't dismissed: low stock folds into one count
 *  (one alert per item would crowd out the rest), others by severity then recency. */
export function dashboardAlerts(alerts: readonly AlertRow[], userId: number | undefined) {
  const open = alerts.filter((a) => !a.resolved_at && !isAlertReadBy(a, userId));
  const lowStock = open.filter((a) => a.kind === "low_stock").length;
  const others = open
    .filter((a) => a.kind !== "low_stock")
    .sort((a, b) => severityRank[a.severity] - severityRank[b.severity] || b.created_at - a.created_at);
  const room = MAX_ALERT_LINES - (lowStock > 0 ? 1 : 0);
  return { lowStock, shown: others.slice(0, room), more: Math.max(0, others.length - room) };
}

/** Overdue = yesterday not closed, the backend alert's rule (alerts.rs
 *  refresh_day_close_alerts); today stays open until it's closed. `rows` are
 *  newest first with reopened days left out (cmd_list_day_close). */
export function dayCloseStatus(rows: readonly { day: string }[], yesterday: string) {
  return { latest: rows[0]?.day ?? null, overdue: !rows.some((r) => r.day === yesterday) };
}

function DashboardSkeleton() {
  return (
    <div className="space-y-4" aria-hidden="true">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {[0, 1, 2, 3].map((i) => <Skeleton key={i} className="h-28 rounded-lg" />)}
      </div>
      <div className="grid grid-cols-1 gap-3 lg:grid-cols-3">
        <Skeleton className="h-64 rounded-lg lg:col-span-2" />
        <Skeleton className="h-64 rounded-lg" />
      </div>
      <div className="grid grid-cols-1 gap-3 lg:grid-cols-3">
        {[0, 1, 2].map((i) => <Skeleton key={i} className="h-56 rounded-lg" />)}
      </div>
    </div>
  );
}

export function Dashboard() {
  const queryClient = useQueryClient();
  const role = useSecurity((state) => state.session.user?.role ?? "stocker");
  const userId = useSecurity((state) => state.session.user?.id);
  const canReadBusiness = roleCanReadBusiness(role);
  const canReadDayClose = roleCanReadDayClose(role);
  const canReadAlerts = roleCanReadAlerts(role);
  const availableTabIds = dashboardTabsForRole(role);
  const availableTabs = DASH_TABS.filter((tab) => availableTabIds.includes(tab.id))
    .map((tab) => role === "cashier" && tab.id === "business" ? { ...tab, label: "Today" } : tab);
  const [dashTab, setDashTab] = useState<DashTab>(() => canReadBusiness ? "business" : "inventory");

  useEffect(() => {
    if (!availableTabIds.includes(dashTab)) setDashTab(canReadBusiness ? "business" : "inventory");
  }, [availableTabIds, canReadBusiness, dashTab]);

  useShortcut({
    key: "F6",
    scope: "page",
    description: "New sale",
    onMatch: () => {
      if (role !== "stocker") setHash(routes.newSale);
    },
  });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh dashboard",
    onMatch: () => void invalidateDashboard(queryClient),
  });

  const yesterday = shiftDaysLocal(1);
  const dayClose = useQuery({
    queryKey: ["dashboard", "dayClose", "latest", yesterday],
    // Yesterday, if closed, is within the newest few rows.
    queryFn: async () => dayCloseStatus(await listDayClose(5), yesterday),
    refetchInterval: STAGGER.dayClose,
    enabled: canReadDayClose,
  });

  const alerts = useQuery({
    queryKey: [...ALERTS_QUERY_KEY, "list"],
    queryFn: () => listAlerts(),
    refetchInterval: STAGGER.alerts,
    enabled: canReadAlerts,
  });

  const visible = useMemo(() => dashboardAlerts(alerts.data ?? [], userId), [alerts.data, userId]);

  const dismiss = async (id: number) => {
    try {
      await markAlertRead(id);
      void invalidateAlerts(queryClient);
    } catch (e) {
      toast.error(`Couldn't dismiss: ${extractError(e)}`);
    }
  };

  return (
    <div className="mx-auto w-full max-w-screen-xl min-w-0 space-y-2">
      <header className="space-y-2">
        <h1 className="text-lg font-semibold tracking-tight">Dashboard</h1>
        {availableTabs.length > 1 ? (
          <div className="flex justify-start">
            <TabsLegacy
              items={availableTabs}
              value={dashTab}
              onChange={setDashTab}
              ariaLabel="Dashboard sections"
            />
          </div>
        ) : null}
      </header>

      <QuickActionsBar role={role} dayCloseOverdue={Boolean(dayClose.data?.overdue)} />

      {canReadDayClose ? (
        dayClose.error && !dayClose.data ? (
          <LoadError compact error={dayClose.error} title="Couldn't load day-close status" onRetry={() => void dayClose.refetch()} />
        ) : dayClose.data ? (
          <p className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
            <span>{dayClose.data.latest ? `Last close: ${formatYyyymmdd(dayClose.data.latest)}` : "No day closed yet"}</span>
            {dayClose.data.latest === yesterday ? <span>· Today open</span> : null}
            {dayClose.data.overdue ? <Badge variant="warning" size="sm">Overdue</Badge> : null}
          </p>
        ) : null
      ) : null}

      {canReadAlerts && alerts.error && !alerts.data ? (
        <LoadError compact error={alerts.error} title="Couldn't load alerts" onRetry={() => void alerts.refetch()} />
      ) : null}

      {visible.shown.length > 0 || visible.lowStock > 0 ? (
        <section aria-label="Alerts" className="space-y-2">
          {visible.shown.map((alert) => (
            <Alert
              key={alert.id}
              title={alert.title}
              variant={severityToAlertVariant[alert.severity]}
              onDismiss={() => void dismiss(alert.id)}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span>{alert.message}</span>
                {/* A cashier gets the day-close alert but can't open Close Day. */}
                {roleCanOpenHref(role, alertHref(alert)) ? (
                  <Button type="button" size="sm" variant="outline" onClick={() => setHash(alertHref(alert))}>
                    {alert.kind === "day_close_overdue" ? "Close Day" : "Open"}
                  </Button>
                ) : null}
              </div>
            </Alert>
          ))}
          {visible.lowStock > 0 ? (
            <Alert variant="warning" title={`${visible.lowStock} item${visible.lowStock === 1 ? "" : "s"} at or below minimum stock`}>
              <div className="flex justify-end">
                <Button type="button" size="sm" variant="outline" onClick={() => setDashTab("inventory")}>
                  Reorder list
                </Button>
              </div>
            </Alert>
          ) : null}
          {visible.more > 0 ? (
            <p className="text-xs text-muted-foreground">+{visible.more} more in the bell</p>
          ) : null}
        </section>
      ) : null}

      <Suspense fallback={<DashboardSkeleton />}>
        {dashTab === "business" && canReadBusiness
          ? role === "owner" ? <BusinessTab /> : <CashierTodayTab />
          : <InventoryTab />}
      </Suspense>
    </div>
  );
}
