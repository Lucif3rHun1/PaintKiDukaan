import { useQuery } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";

import { fetchMasterHealth } from "./api";
import { Alert, Badge, Button, Card, LoadError, PageHeader, Skeleton } from "../../components/ui";
import { formatDateTime } from "../../lib/date";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";

/** Hours as the owner reads them: "30 h ago", "2 days ago"; negative means it never happened. */
function formatAgeHours(hours: number): string {
  if (hours < 0) return "Never";
  return hours < 48 ? `${hours} h ago` : `${Math.floor(hours / 24)} days ago`;
}

export function MasterHealthPage() {
  const health = useQuery({ queryKey: ["masterHealth"], queryFn: fetchMasterHealth });
  const runCheck = () => void health.refetch();
  useShortcut({ key: "F5", scope: "page", description: "Run health check", onMatch: runCheck });

  const data = health.data;
  const ops = data?.ops;
  const overallVariant = data?.overall === "ok" ? "success" : data?.overall === "warn" ? "warning" : "danger";
  const overallLabel = data?.overall === "ok" ? "Healthy" : data?.overall === "warn" ? "Attention needed" : "Action required";
  // The backend reports "unknown" when a probe cannot read the value; show that as a state, not a raw token.
  const notDetected = (value: string) => (value.trim().toLowerCase() === "unknown" ? "Not detected" : value);

  return (
    <div className="space-y-3 text-sm">
      <PageHeader
        title="Health"
        titleAddon={data ? <Badge variant={overallVariant}>{overallLabel}</Badge> : null}
        description={data ? `Checked ${formatDateTime(Date.parse(data.checked_at))}` : undefined}
        actions={
          <>
            <Button type="button" variant="ghost" onClick={() => setHash(routes.logs)}>
              View logs
            </Button>
            <Button type="button" icon={RefreshCw} shortcut="F5" onClick={runCheck} loading={health.isFetching}>
              Run check
            </Button>
          </>
        }
      />

      {health.error ? (
        <LoadError error={health.error} title="Health check failed" onRetry={runCheck} />
      ) : !data ? (
        <div className="grid gap-3 lg:grid-cols-2" aria-label="Loading system health">
          <Skeleton variant="card" className="h-48" />
          <Skeleton variant="card" className="h-48" />
        </div>
      ) : (
        <>
          {data.overall === "ok" ? (
            <Alert variant="success" title="No health risks detected">
              Continue normal operation. Re-run diagnostics after system or hardware changes.
            </Alert>
          ) : (
            <Alert variant={data.overall === "warn" ? "warning" : "destructive"} title={overallLabel}>
              Review the checks below, fix what they point to, then run the check again.
            </Alert>
          )}

          <div className="grid gap-3 lg:grid-cols-2">
            {ops && (ops.day_close_age_hours != null || ops.low_stock_count != null || ops.pending_sales != null) ? (
              <HealthSection title="Operations" className="lg:col-span-2">
                {ops.day_close_age_hours != null ? (
                  <Row k="Day close" v={formatAgeHours(ops.day_close_age_hours)} href={routes.newDayClose()} fix="Close day" />
                ) : null}
                {ops.low_stock_count != null ? (
                  <Row k="Low stock" v={`${ops.low_stock_count} items`} href={`${routes.items}?stock=reorder`} fix="Items" />
                ) : null}
                {ops.pending_sales != null ? <Row k="Pending sales" v={String(ops.pending_sales)} /> : null}
              </HealthSection>
            ) : null}

            <HealthSection title="Application">
              <Row k="Version" v={data.app.version} />
              <Row k="Browser engine" v={notDetected(data.app.webview2)} />
              <Row k="Database engine" v={data.app.sqlcipher} />
              <Row k="Last backup" v={data.app.last_backup} />
              <Row k="Last test restore" v={data.app.last_test_restore} />
              <Row k="Tray" v={data.app.tray_status} />
            </HealthSection>

            <HealthSection title="System">
              <Row k="Drive protection (C:)" v={notDetected(data.system.bitlocker_c_drive)} />
              <Row k="Disk free (GB)" v={data.system.disk_free_gb?.toFixed(1) ?? "—"} />
              <Row k="Sleep prevented" v={data.system.sleep_prevented ? "yes" : "no"} />
              <Row k="Auto-lock policy" v={data.system.auto_lock_policy} />
            </HealthSection>

            <HealthSection title="Data">
              <Row k="Data health" v={data.data.db_integrity} />
              <Row k="Rows" v={`sales=${data.data.rows_count.sales}, items=${data.data.rows_count.items}, customers=${data.data.rows_count.customers}`} />
              <Row k="Backup" v={formatAgeHours(data.data.backup_age_hours)} href={routes.settings("system/backup")} fix="Backup & restore" />
            </HealthSection>

            <HealthSection title="Network">
              <Row k="Network discovery" v={data.network.mdns_active ? "yes" : "no"} />
              <Row k="LAN IP" v={data.network.lan_ip || "—"} />
              <Row k="Connected devices" v={String(data.network.connected_devices)} />
            </HealthSection>
          </div>
        </>
      )}
    </div>
  );
}

function HealthSection({ title, className, children }: { title: string; className?: string; children: React.ReactNode }) {
  return (
    <Card depth="flat" className={className}>
      <Card.Header>
        <h2 className="text-base font-semibold text-foreground">{title}</h2>
      </Card.Header>
      <Card.Body className="divide-y divide-border py-0">{children}</Card.Body>
    </Card>
  );
}

/** One check; `href`/`fix` name the page where it is fixed. */
function Row({ k, v, href, fix }: { k: string; v: string; href?: string; fix?: string }) {
  return (
    <div className="flex min-w-0 items-center justify-between gap-3 py-2 text-sm">
      <span className="text-muted-foreground">{k}</span>
      <span className="flex min-w-0 items-center gap-3">
        <span className="min-w-0 break-all text-right font-mono tabular-nums text-foreground">{v}</span>
        {href ? (
          <a href={href} className="shrink-0 font-medium text-primary hover:underline">
            {fix} →
          </a>
        ) : null}
      </span>
    </div>
  );
}
