/** The one hash router: every page the app can show, parsed from `location.hash`. */

import { isPastOrToday } from "../lib/date";

export type ReportSection = "sales" | "inventory" | "customers";

export type Route =
  | { tab: "dashboard" | "barcodes" | "settings" | "health" | "logs" }
  | { tab: "day-close"; view: "list" | "new" }
  | { tab: "day-close"; view: "detail"; day: string }
  | { tab: "items"; view: "list" | "new" | "group-new" | "variations" }
  | { tab: "items"; view: "detail" | "edit" | "group-detail"; id: number }
  | { tab: "sales"; view: "list" | "new" | "return-list" | "return-new" | "held" }
  | { tab: "sales"; view: "detail" | "edit" | "return-detail" | "held-resume"; id: number }
  | { tab: "inward"; view: "list" | "new" }
  | { tab: "inward"; view: "detail"; id: number }
  | { tab: "customers"; view: "list" }
  | { tab: "customers"; view: "detail"; id: number }
  | { tab: "vendors"; view: "list" }
  | { tab: "vendors"; view: "detail"; id: number }
  | { tab: "formulas"; view: "list" | "new" }
  | { tab: "formulas"; view: "detail"; id: number }
  | { tab: "sales-report"; section: ReportSection }
  | { tab: "not-found" };

/** Old links that still arrive from drafts, docs and muscle memory. Exact match. */
export const HASH_REDIRECTS: Readonly<Record<string, string>> = {
  "#/pos": "#/sales",
  "#/pos/inward": "#/inward",
  "#/pos/dayclose": "#/day-close",
  "#/pos/day-close": "#/day-close",
  "#/pos/reports": "#/reports/sales",
  "#/sales-report": "#/reports/sales",
  "#/items/barcodes": "#/barcodes",
};

/** Settings pages as category/item, in rail order; a category opens on its first page. */
export const SETTINGS_PAGES = [
  "shop/shop-info",
  "catalog/catalog",
  "printing/printers",
  "printing/scanner",
  "team/users",
  "team/devices",
  "system/backup",
  "system/security",
  "system/owner-security",
  "system/theme",
  "system/updates",
] as const;
export type SettingsPage = (typeof SETTINGS_PAGES)[number];

/** Old settings items that moved or merged, by their last path segment. */
const SETTINGS_MOVED: Readonly<Record<string, string>> = {
  currency: "#/settings/shop/shop-info",
  "customer-types": "#/settings/catalog/catalog?tab=customer-types",
  locations: "#/settings/catalog/catalog?tab=locations",
  hardware: "#/settings/printing/printers",
  "master-health": "#/health",
};

/** Null when `hash` is a settings page; otherwise the hash it lives at now
 *  (bare #/settings, a category, an old flat item, or a moved item). */
export function settingsRedirect(hash: string): string | null {
  const path = hash.split("?")[0].replace(/^#\/settings\/?/, "").replace(/\/+$/, "");
  if ((SETTINGS_PAGES as readonly string[]).includes(path)) return null;
  const parts = path.split("/");
  const name = parts[parts.length - 1];
  if (SETTINGS_MOVED[name]) return SETTINGS_MOVED[name];
  const page =
    SETTINGS_PAGES.find((candidate) => candidate.endsWith(`/${name}`)) ??
    SETTINGS_PAGES.find((candidate) => candidate.startsWith(`${parts[0]}/`)) ??
    SETTINGS_PAGES[0];
  return `#/settings/${page}`;
}

// Matched against the path with "#/", the query string and trailing slashes removed.
// Ids are numeric everywhere; anything else is Not found rather than a silent fallback.
const ROUTES: ReadonlyArray<readonly [RegExp, (m: RegExpMatchArray) => Route]> = [
  [/^$/, () => ({ tab: "dashboard" })],
  [/^sales$/, () => ({ tab: "sales", view: "list" })],
  [/^sales\/new$/, () => ({ tab: "sales", view: "new" })],
  [/^sales\/(\d+)$/, (m) => ({ tab: "sales", view: "detail", id: Number(m[1]) })],
  [/^sales\/edit\/(\d+)$/, (m) => ({ tab: "sales", view: "edit", id: Number(m[1]) })],
  [/^sales\/return$/, () => ({ tab: "sales", view: "return-list" })],
  [/^sales\/return\/new$/, () => ({ tab: "sales", view: "return-new" })],
  [/^sales\/return\/(\d+)$/, (m) => ({ tab: "sales", view: "return-detail", id: Number(m[1]) })],
  [/^sales\/held$/, () => ({ tab: "sales", view: "held" })],
  [/^sales\/held\/(\d+)$/, (m) => ({ tab: "sales", view: "held-resume", id: Number(m[1]) })],
  [/^inward$/, () => ({ tab: "inward", view: "list" })],
  [/^inward\/new$/, () => ({ tab: "inward", view: "new" })],
  [/^inward\/(\d+)$/, (m) => ({ tab: "inward", view: "detail", id: Number(m[1]) })],
  [/^items$/, () => ({ tab: "items", view: "list" })],
  [/^items\/groups\/new$/, () => ({ tab: "items", view: "group-new" })],
  [/^items\/groups\/(\d+)$/, (m) => ({ tab: "items", view: "group-detail", id: Number(m[1]) })],
  [/^items\/variations$/, () => ({ tab: "items", view: "variations" })],
  [/^items\/new$/, () => ({ tab: "items", view: "new" })],
  [/^items\/(\d+)$/, (m) => ({ tab: "items", view: "detail", id: Number(m[1]) })],
  [/^items\/(\d+)\/edit$/, (m) => ({ tab: "items", view: "edit", id: Number(m[1]) })],
  [/^customers$/, () => ({ tab: "customers", view: "list" })],
  [/^customers\/(\d+)$/, (m) => ({ tab: "customers", view: "detail", id: Number(m[1]) })],
  [/^vendors$/, () => ({ tab: "vendors", view: "list" })],
  [/^vendors\/(\d+)$/, (m) => ({ tab: "vendors", view: "detail", id: Number(m[1]) })],
  [/^formulas$/, () => ({ tab: "formulas", view: "list" })],
  [/^formulas\/new$/, () => ({ tab: "formulas", view: "new" })],
  [/^formulas\/(\d+)$/, (m) => ({ tab: "formulas", view: "detail", id: Number(m[1]) })],
  [/^reports(?:\/(sales|inventory|customers))?$/, (m) => ({ tab: "sales-report", section: (m[1] ?? "sales") as ReportSection })],
  // Settings owns its sub-paths (category/item); settingsRedirect maps the rest onto them.
  [/^settings(?:\/.*)?$/, () => ({ tab: "settings" })],
  [/^day-close$/, () => ({ tab: "day-close", view: "list" })],
  [/^day-close\/new$/, () => ({ tab: "day-close", view: "new" })],
  // A day that can't have been closed yet (future, or not a date) is Not found.
  [/^day-close\/(.+)$/, (m) => (isPastOrToday(m[1]) ? { tab: "day-close", view: "detail", day: m[1] } : { tab: "not-found" })],
  [/^(barcodes|health|logs)$/, (m) => ({ tab: m[1] as "barcodes" })],
];

export function parseHash(rawHash: string): Route {
  const hash = HASH_REDIRECTS[rawHash] ?? rawHash;
  const path = hash.split("?")[0].replace(/^#\/?/, "").replace(/\/+$/, "");
  if (path === "items" && new URLSearchParams(hash.split("?")[1]).has("stock")) {
    return { tab: "items", view: "variations" };
  }
  for (const [pattern, toRoute] of ROUTES) {
    const match = path.match(pattern);
    if (match) return toRoute(match);
  }
  return { tab: "not-found" };
}
