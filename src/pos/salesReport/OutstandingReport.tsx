// Outstanding section of Reports: who owes the shop and whom the shop owes, as
// of now, side by side. A row opens that party's ledger.

import { useQuery } from "@tanstack/react-query";
import {
  DataList,
  DownloadMenu,
  EmptyState,
  LoadError,
  Money,
  SearchInput,
  ShortcutsHint,
  type ColumnDef,
} from "../../components/ui";
import { outstandingReport } from "../api";
import { todayLocalYyyymmdd } from "../../lib/date";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useSecurity } from "../../lib/security/state";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { AccountingReconciliation } from "./AccountingReconciliation";

interface Party {
  id: number;
  name: string;
  phone: string | null;
  outstanding: number;
}

function partyColumns(balance: "receivable" | "payable"): ColumnDef<Party>[] {
  return [
    { id: "name", header: "Name", flex: true, minWidth: "10rem", cell: (p) => <span className="truncate">{p.name}</span> },
    { id: "phone", header: "Phone", width: "8rem", cell: (p) => <span className="text-muted-foreground">{p.phone ?? ""}</span> },
    { id: "balance", header: "Balance", width: "8rem", align: "right", cell: (p) => <Money paise={p.outstanding} balance={balance} /> },
  ];
}
const CUSTOMER_COLUMNS = partyColumns("receivable");
const VENDOR_COLUMNS = partyColumns("payable");

export function OutstandingReport() {
  const session = useSecurity((s) => s.phase === "unlocked" ? s.session : null);
  const [query, setQuery] = useHashQuery({ q: "" });
  const out = useQuery({ queryKey: ["report", "outstanding"], queryFn: outstandingReport, refetchOnMount: "always" });
  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });

  const customers: Party[] = (out.data?.customers ?? []).map((c) => ({ ...c, id: c.customer_id }));
  const vendors: Party[] = (out.data?.vendors ?? []).map((v) => ({ ...v, id: v.vendor_id }));
  const needle = query.q.trim().toLowerCase();
  const match = (p: Party) => !needle || `${p.name} ${p.phone ?? ""}`.toLowerCase().includes(needle);

  const side = (
    title: string,
    total: number,
    balance: "receivable" | "payable",
    parties: Party[],
    href: (id: number) => string,
    clear: string,
  ) => (
    <div className="space-y-2">
      <h2 className="flex items-baseline justify-between text-sm font-medium">
        {title}
        {out.data && <Money paise={total} balance={balance} className="text-base font-semibold" />}
      </h2>
      <DataList
        source={{ data: parties.filter(match), loading: out.isLoading }}
        columns={balance === "receivable" ? CUSTOMER_COLUMNS : VENDOR_COLUMNS}
        keyExtractor={(p) => p.id}
        caption={title}
        height={520}
        onRowClick={(p) => setHash(`${href(p.id)}?ref=customers`)}
        emptyState={() => <EmptyState title={parties.length ? "No matches" : clear} />}
      />
    </div>
  );

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <SearchInput
          value={query.q}
          onChange={(q) => setQuery({ q })}
          placeholder="Search name or phone"
          ariaLabel="Search name or phone"
          className="w-72"
          data-shortcut="search"
        />
        <p className="text-sm text-muted-foreground">As of now</p>
        <ShortcutsHint shortcuts={[{ key: "F2", label: "Search" }]} />
        <DownloadMenu
          className="ml-auto"
          headers={["Name", "Type", "Phone", "Outstanding (₹)"]}
          numericCsvColumns={["Outstanding (₹)"]}
          rows={[
            ...customers.filter(match).map((c) => [c.name, "Customer", c.phone ?? "", c.outstanding / 100]),
            ...vendors.filter(match).map((v) => [v.name, "Vendor", v.phone ?? "", v.outstanding / 100]),
          ]}
          filename={`outstanding-report-${todayLocalYyyymmdd()}`}
          title="Outstanding Report"
        />
      </div>

      {out.error && (
        <LoadError
          error={out.error}
          title={out.data ? "Couldn't refresh" : "Couldn't load outstanding balances"}
          onRetry={() => void out.refetch()}
        />
      )}
      {(out.data || out.isLoading) && (
        <div className="grid gap-4 lg:grid-cols-2">
          {side("Customers owe you", out.data?.customer_total ?? 0, "receivable", customers, routes.customer, "No customer dues")}
          {side("You owe suppliers", out.data?.vendor_total ?? 0, "payable", vendors, routes.vendor, "No supplier dues")}
        </div>
      )}
      {session && !session.locked && session.user?.role === "owner" && (
        <AccountingReconciliation session={session} />
      )}
    </div>
  );
}
