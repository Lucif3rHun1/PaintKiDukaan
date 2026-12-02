import { ArrowDownToLine, Barcode, CalendarCheck, Package, PlusCircle, Undo2, type LucideIcon } from "lucide-react";
import { Badge, Button } from "../../../components/ui";
import { setHash } from "../../../lib/navigate";
import { routes } from "../../../lib/routes";
import type { Role } from "../../../lib/security/state";
import { quickActionIdsForRole, type QuickActionId } from "./access";

// Every action opens a create screen (or the stocker's two work areas).
const QUICK_ACTIONS: Readonly<Record<QuickActionId, { icon: LucideIcon; title: string; href: string }>> = {
  "new-sale": { icon: PlusCircle, title: "New Sale", href: routes.newSale },
  "new-return": { icon: Undo2, title: "New Return", href: routes.newReturn },
  "new-inward": { icon: ArrowDownToLine, title: "New Inward", href: routes.newInward },
  "day-close": { icon: CalendarCheck, title: "Close Day", href: routes.newDayClose() },
  items: { icon: Package, title: "Items", href: routes.items },
  barcodes: { icon: Barcode, title: "Barcodes", href: routes.labels },
};

interface QuickActionsBarProps {
  readonly role: Role;
  readonly dayCloseOverdue: boolean;
}

export function QuickActionsBar({ role, dayCloseOverdue }: QuickActionsBarProps) {
  return (
    <nav aria-label="Actions" className="flex min-w-0 flex-wrap gap-2">
      {quickActionIdsForRole(role).map((id, index) => {
        const { icon, title, href } = QUICK_ACTIONS[id];
        return (
          <Button
            key={id}
            type="button"
            size="sm"
            variant={index === 0 ? "default" : "outline"}
            icon={icon}
            shortcut={id === "new-sale" ? "F6" : undefined}
            onClick={() => setHash(href)}
          >
            {title}
            {id === "day-close" && dayCloseOverdue ? <Badge variant="warning" size="sm">Overdue</Badge> : null}
          </Button>
        );
      })}
    </nav>
  );
}
