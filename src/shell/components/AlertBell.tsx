import { useEffect, useRef, useState } from "react";
import { Bell, Check } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import {
  listAlerts,
  unreadAlertCount,
  markAlertRead,
  markAllAlertsRead,
  ALERTS_QUERY_KEY,
  type Severity,
  type Alert,
} from "../../domain/alerts";
import { Badge, cn, EmptyState, LoadError } from "../../components/ui";
import { useSecurity, type Role } from "../../lib/security/state";
import { popModalScope, pushModalScope } from "../../lib/shortcuts";
import { SkeletonRow } from "../../components/ui/SkeletonRow";
import { INLINE_ERROR_META, invalidateAlerts } from "../../lib/query";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";

const severityClasses: Record<Severity, string> = {
  info: "bg-info/10",
  warning: "bg-warning/10",
  error: "bg-destructive/10",
};

const severityDot: Record<Severity, string> = {
  info: "bg-info",
  warning: "bg-warning",
  error: "bg-destructive",
};

const ROLE_HIERARCHY: Record<Role, number> = {
  stocker: 0,
  cashier: 1,
  owner: 2,
};

function alertTitle(alert: Alert): string {
  return alert.title;
}

/** Where a row click (or the dashboard's Open) lands. */
export function alertHref(alert: Alert): string {
  const id = Number(alert.entity_id);
  const hasId = Number.isInteger(id) && id > 0;
  switch (alert.kind) {
    case "sale_edited":
    case "sale_voided":
      return hasId ? routes.sale(id) : routes.sales;
    case "day_close_overdue": {
      // entity_id is "<user_id>/<day at 00:00 UTC in ms>" (alerts.rs).
      const ms = Number(alert.entity_id?.split("/")[1]);
      return routes.newDayClose(Number.isFinite(ms) && ms > 0 ? new Date(ms).toISOString().slice(0, 10) : undefined);
    }
    case "backup_overdue": return routes.settings("system/backup");
    case "low_stock": return hasId ? routes.item(id) : routes.items;
    case "flagged_customer": return routes.customers;
  }
}

/** Read by this user; `read_by` holds every user's reads. */
export function isAlertReadBy(alert: Alert, userId: number | undefined): boolean {
  return userId !== undefined && String(userId) in alert.read_by;
}

interface AlertBellProps {
  currentRole?: Role;
}

export function AlertBell({ currentRole }: AlertBellProps) {
  // ponytail: early return AFTER all hooks to satisfy React hooks rules.
  // Hooks below must execute unconditionally — role check done in render return.
  const currentLevel = currentRole ? ROLE_HIERARCHY[currentRole] ?? 0 : 0;
  const hide = currentLevel < ROLE_HIERARCHY.cashier;

  const [open, setOpen] = useState(false);
  const panelRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const queryClient = useQueryClient();
  const userId = useSecurity((s) => s.session.user?.id);

  const { data, isLoading, error, refetch } = useQuery({
    queryKey: [...ALERTS_QUERY_KEY, "withCount"],
    queryFn: async () => {
      const [alerts, count] = await Promise.all([listAlerts(), unreadAlertCount()]);
      return { alerts, count };
    },
    refetchInterval: 30_000,
    refetchIntervalInBackground: false,
    refetchOnWindowFocus: false,
    staleTime: 15_000,
    enabled: useSecurity.getState().phase === "unlocked",
    meta: INLINE_ERROR_META,
  });

  const alerts = data?.alerts ?? [];
  const count = data?.count ?? 0;

  useEffect(() => {
    const handle = (e: MouseEvent) => {
      if (!panelRef.current) return;
      if (!(e.target instanceof Node)) return;
      if (!panelRef.current.contains(e.target)) {
        setOpen(false);
      }
    };
    if (open) {
      document.addEventListener("mousedown", handle);
      return () => document.removeEventListener("mousedown", handle);
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // Esc closes the panel, not the page behind it (Esc = back on detail pages).
      // The modal scope alone isn't enough: React can flush the close (and pop the
      // scope) before the event reaches window, so keep it from getting there.
      event.stopPropagation();
      setOpen(false);
      triggerRef.current?.focus();
    };
    pushModalScope();
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      popModalScope();
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  useEffect(() => {
    const handler = () => setOpen(true);
    window.addEventListener("open-alert-bell", handler);
    return () => window.removeEventListener("open-alert-bell", handler);
  }, []);

  const refresh = () => invalidateAlerts(queryClient);

  const markRead = async (action: Promise<unknown>) => {
    try {
      await action;
    } catch (e) {
      toast.error(`Couldn't mark as read: ${extractError(e)}`);
    }
    await refresh();
  };

  if (hide) return null;

  return (
    <div className="relative" ref={panelRef}>
      <button
        ref={triggerRef}
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="relative p-2 rounded-full hover:bg-muted transition-colors duration-fast"
        aria-label="Notifications"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls="alerts-panel"
      >
        <Bell className="w-5 h-5 text-foreground" />
        {count > 0 && (
          <Badge
            className="absolute -top-1 -right-1 h-5 min-w-[1.25rem] px-1 flex items-center justify-center text-xs bg-destructive text-destructive-foreground border-0"
          >
            {count > 99 ? "99+" : count}
          </Badge>
        )}
      </button>

      {open && (
        <div
          id="alerts-panel"
          role="dialog"
          aria-labelledby="alerts-heading"
          className="absolute right-0 z-30 mt-2 w-80 sm:w-96 overflow-hidden rounded-lg border border-border bg-card shadow-overlay"
        >
          <div className="flex items-center justify-between px-4 py-3 border-b border-border">
            <h3 id="alerts-heading" className="font-semibold text-foreground">Alerts</h3>
            {count > 0 && (
              <button
                type="button"
                onClick={() => markRead(markAllAlertsRead())}
                className="min-h-10 rounded px-2 text-xs font-medium text-primary hover:bg-muted hover:text-primary/80"
              >
                Mark all read
              </button>
            )}
          </div>

          <div className="max-h-80 overflow-y-auto">
            {isLoading && alerts.length === 0 && (
              <div className="px-4 py-6">
                <SkeletonRow count={3} />
              </div>
            )}

            {error ? (
              <div className="px-4 py-3">
                <LoadError
                  error={error}
                  title={data ? "Couldn't refresh alerts" : "Couldn't load alerts"}
                  onRetry={() => void refetch()}
                  compact={!!data}
                />
              </div>
            ) : null}

            {!isLoading && !error && alerts.length === 0 && (
              <div className="px-4 py-2">
                <EmptyState
                  icon={Bell}
                  title="No alerts"
                  description="You’re all caught up."
                />
              </div>
            )}

            {alerts.map((alert) => {
              const isRead = isAlertReadBy(alert, userId);
              return (
                <div
                  key={alert.id}
                  className={cn(
                    "px-4 py-3 border-b border-border last:border-0",
                    severityClasses[alert.severity],
                    isRead && "opacity-70"
                  )}
                >
                  <div className="flex items-start gap-3">
                    <button
                      type="button"
                      onClick={() => {
                        if (!isRead) void markRead(markAlertRead(alert.id));
                        setOpen(false);
                        setHash(alertHref(alert));
                      }}
                      className="flex min-w-0 flex-1 items-start gap-3 rounded text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
                    >
                    <div
                      className={cn(
                        "mt-1 w-2 h-2 rounded-full flex-shrink-0",
                        severityDot[alert.severity]
                      )}
                    />
                    <div className="flex-1 min-w-0">
                      <p className="text-sm font-medium text-foreground">
                        {alertTitle(alert)}
                      </p>
                      <p className="text-xs text-muted-foreground mt-0.5 leading-relaxed">
                        {alert.message}
                      </p>
                      <p className="text-xs text-muted-foreground mt-1">
                        {new Date(alert.created_at).toLocaleString()}
                      </p>
                    </div>
                    </button>
                    {!isRead && (
                      <button
                        type="button"
                        onClick={() => markRead(markAlertRead(alert.id))}
                        className="inline-flex h-10 w-10 items-center justify-center rounded text-muted-foreground hover:bg-muted"
                        aria-label={`Mark ${alertTitle(alert)} as read`}
                      >
                        <Check className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
