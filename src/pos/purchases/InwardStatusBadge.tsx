import { Badge } from "../../components/ui";
import type { InwardStatus } from "../types";

export function InwardStatusBadge({ status }: { status: InwardStatus }) {
  switch (status) {
    case "received": return <Badge variant="warning">Received</Badge>;
    case "finalized": return <Badge variant="success">Finalized</Badge>;
    case "cancelled": return <Badge variant="muted">Cancelled</Badge>;
  }
}
