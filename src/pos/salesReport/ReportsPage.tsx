// Reports frame: header and section tabs. Each section owns its queries,
// loading, error and empty states (template E).

import { PageHeader, TabsLegacy } from "../../components/ui";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import type { ReportSection } from "../../shell/routing";
import { OutstandingReport } from "./OutstandingReport";
import { SalesReport } from "./SalesReport";
import { StockReport } from "./StockReport";

const SECTIONS: { id: ReportSection; label: string }[] = [
  { id: "sales", label: "Sales" },
  { id: "inventory", label: "Stock" },
  { id: "customers", label: "Outstanding" },
];

export default function ReportsPage({ section }: { section: ReportSection }) {
  return (
    <div className="space-y-4">
      <PageHeader
        title="Reports"
        description="Analyze sales, stock health, and outstanding balances across the shop."
        accent="purple"
      >
        <TabsLegacy
          items={SECTIONS}
          value={section}
          onChange={(id) => setHash(withLastQuery(routes.reports(id as ReportSection)))}
          ariaLabel="Report sections"
        />
      </PageHeader>
      {section === "sales" ? <SalesReport /> : section === "inventory" ? <StockReport /> : <OutstandingReport />}
    </div>
  );
}
