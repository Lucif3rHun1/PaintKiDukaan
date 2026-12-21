import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import {
  Alert,
  Button,
  DataTable,
  EmptyState,
  LoadError,
  Money,
  MoneyStatic,
  Section,
  SkeletonRow,
  SummaryLine,
} from "../../components/ui";
import { formatQtyNumber } from "../../lib/format/qty";
import { invoke } from "../../lib/ipc";
import { takeUiLease, useSecurity, type Session } from "../../lib/security/state";

const reconciliation = z.object({
  account_totals: z.array(z.object({
    account: z.string(),
    debit_paise: z.number().int(),
    credit_paise: z.number().int(),
  })),
  debit_paise: z.number().int(),
  credit_paise: z.number().int(),
  unknown_cost_lines: z.number().int().nonnegative(),
  issues: z.array(z.object({
    source_kind: z.string(),
    source_id: z.number().int(),
    code: z.string(),
    expected: z.number().int(),
    actual: z.number().int(),
  })),
});

function issueValue(code: string, value: number) {
  if (code.endsWith("_count")) return value;
  if (code.endsWith("_milli")) return `Qty ${formatQtyNumber(value / 1000)}`;
  return <MoneyStatic paise={value} />;
}

export function AccountingReconciliation({ session }: { session: Session }) {
  const check = useQuery({
    queryKey: ["report", "accounting-reconciliation", session.user?.id, session.generation],
    enabled: false,
    retry: false,
    gcTime: 0,
    networkMode: "always",
    queryFn: async ({ signal }) => {
      const current = useSecurity.getState();
      const active = takeUiLease();
      if (!active() || current.session !== session || current.phase !== "unlocked" || session.locked || session.user?.role !== "owner") {
        throw new Error("An unlocked owner session is required.");
      }
      const result = await invoke<unknown>("cmd_accounting_reconciliation");
      signal.throwIfAborted();
      if (!active()) throw new Error("The session changed. Run reconciliation again.");
      const parsed = reconciliation.safeParse(result);
      if (!parsed.success) throw new Error("The reconciliation data was incomplete or invalid.");
      return parsed.data;
    },
  });
  const report = check.data;
  const run = () => void check.refetch({ cancelRefetch: false });

  return (
    <Section
      title="Accounting reconciliation"
      description="The search above does not filter this check. Matching debits and credits can still hide source discrepancies or missing costs."
      action={
        <Button type="button" variant="secondary" loading={check.isFetching} onClick={run}>
          {report ? "Refresh reconciliation" : "Run reconciliation"}
        </Button>
      }
    >
      {check.isFetching ? (
        <div role="status" aria-label="Checking accounts"><SkeletonRow /></div>
      ) : check.isError ? (
        <LoadError title="Couldn't run reconciliation" error={check.error} onRetry={run} />
      ) : report ? (
        <>
          <div role="status">
            <SummaryLine segments={[
              { label: "Derived debits", value: <Money paise={report.debit_paise} /> },
              { label: "Derived credits", value: <Money paise={report.credit_paise} /> },
              { label: "Source discrepancies:", value: report.issues.length },
              { label: "Lines with unknown cost:", value: report.unknown_cost_lines },
            ]} />
          </div>
          {report.debit_paise !== report.credit_paise && (
            <Alert variant="destructive">Derived debits and credits do not match.</Alert>
          )}
          {report.unknown_cost_lines > 0 && (
            <Alert variant="warning" title="Incomplete costs">
              Cost of goods sold excludes sale lines with unknown costs.
            </Alert>
          )}
          {report.issues.length > 0 && (
            <DataTable
              caption="Source discrepancies"
              className="max-h-80"
              stickyHeader
              data={report.issues}
              keyExtractor={(_, index) => index}
              columns={[
                { header: "Source", cell: (i) => `${i.source_kind} #${i.source_id}` },
                { header: "Discrepancy", cell: (i) => i.code },
                { header: "Expected", align: "right", cell: (i) => issueValue(i.code, i.expected) },
                { header: "Actual", align: "right", cell: (i) => issueValue(i.code, i.actual) },
              ]}
            />
          )}
          <DataTable
            caption="Derived account totals"
            data={report.account_totals}
            keyExtractor={(a) => a.account}
            emptyState={<EmptyState title="No account totals to show" />}
            columns={[
              { header: "Account", cell: (a) => a.account },
              { header: "Debit", align: "right", cell: (a) => <MoneyStatic paise={a.debit_paise} /> },
              { header: "Credit", align: "right", cell: (a) => <MoneyStatic paise={a.credit_paise} /> },
            ]}
          />
        </>
      ) : null}
    </Section>
  );
}
