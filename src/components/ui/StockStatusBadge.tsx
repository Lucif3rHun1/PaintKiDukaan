import { TriangleAlert } from "lucide-react";
import { Badge } from "./Badge";
import { formatQty } from "../../lib/format/qty";

/** Stock on hand as a status pill: "Negative -2 L", "Out", "Low 2 L", "12 L". */
export function StockStatusBadge({
  qty,
  reorderLevel,
  unit,
}: {
  qty: number;
  reorderLevel?: number | null;
  unit?: string;
}) {
  const amount = formatQty(qty, unit ?? "").trim();
  if (qty < 0) {
    return (
      <Badge variant="danger" size="sm">
        <TriangleAlert aria-hidden="true" />
        Negative {amount}
      </Badge>
    );
  }
  if (qty === 0) {
    return (
      <Badge variant="danger" size="sm">
        <TriangleAlert aria-hidden="true" />
        Out
      </Badge>
    );
  }
  if (reorderLevel != null && qty <= reorderLevel) {
    return (
      <Badge variant="warning" size="sm">
        <TriangleAlert aria-hidden="true" />
        Low {amount}
      </Badge>
    );
  }
  return (
    <Badge variant="success" size="sm">
      {amount}
    </Badge>
  );
}
