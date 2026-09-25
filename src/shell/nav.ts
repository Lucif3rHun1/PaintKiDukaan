// ponytail: non-component module so AppShell stays hot-reloadable.
import type { LucideIcon } from "lucide-react";
import {
  BarChart3,
  Barcode,
  Boxes,
  ClipboardCheck,
  HeartPulse,
  LayoutDashboard,
  Package,
  Paintbrush,
  RotateCcw,
  Scale,
  ScrollText,
  ShoppingCart,
  Truck,
  UserCheck,
  Users,
} from "lucide-react";

import { routes } from "../lib/routes";
import { SETTINGS_CATEGORIES } from "./settingsCategories";

export interface NavEntry {
  /** Access target for roleCanAccessShellTarget (src/shell/access.ts). */
  id: string;
  label: string;
  icon: LucideIcon;
  href: string;
  /** Sidebar group heading; the dashboard sits above every group. */
  group?: string;
  /** Digit for the global Alt+<digit> shortcut. */
  alt?: string;
}

/** The one list behind the sidebar, the collapsed rail, mobile nav, Alt shortcuts and the cheatsheet. */
export const NAV: readonly NavEntry[] = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard, href: routes.dashboard, alt: "1" },
  { id: "sales", label: "Sales", icon: ShoppingCart, href: routes.sales, group: "Counter", alt: "2" },
  { id: "sales-return", label: "Returns", icon: RotateCcw, href: routes.returns, group: "Counter", alt: "9" },
  { id: "inward", label: "Inward", icon: Truck, href: routes.inward, group: "Counter", alt: "3" },
  { id: "day-close", label: "Day Close", icon: ClipboardCheck, href: routes.dayClose, group: "Counter" },
  { id: "customers", label: "Customers", icon: Users, href: routes.customers, group: "Parties", alt: "4" },
  { id: "vendors", label: "Vendors", icon: UserCheck, href: routes.vendors, group: "Parties", alt: "8" },
  { id: "items", label: "Items", icon: Package, href: routes.items, group: "Stock", alt: "7" },
  { id: "formulas", label: "Shade formulas", icon: Paintbrush, href: routes.formulas, group: "Stock" },
  { id: "barcode-labels", label: "Barcode labels", icon: Barcode, href: routes.labels, group: "Stock", alt: "0" },
  { id: "sales-report", label: "Reports", icon: BarChart3, href: routes.reports("sales"), group: "Reports", alt: "5" },
  { id: "reports-stock", label: "Stock", icon: Boxes, href: routes.reports("inventory"), group: "Reports" },
  { id: "reports-outstanding", label: "Outstanding", icon: Scale, href: routes.reports("customers"), group: "Reports" },
  // ponytail: one entry per settings category until the two-pane settings hub replaces them with a single "Settings".
  ...SETTINGS_CATEGORIES.map((category) => ({
    id: `settings-${category.id}`,
    label: category.label,
    icon: category.icon,
    href: routes.settings(category.id),
    group: "Admin",
    alt: category.id === "shop" ? "6" : undefined,
  })),
  { id: "health", label: "Health", icon: HeartPulse, href: routes.health, group: "Admin" },
  { id: "logs", label: "Logs", icon: ScrollText, href: routes.logs, group: "Admin" },
];
