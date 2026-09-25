/** The one hash router: every page the app can show, parsed from `location.hash`. */

import { isPastOrToday } from "../lib/date";

export type ReportSection = "sales" | "inventory" | "customers";

export type Route =
  | { tab: "dashboard" | "barcodes" | "settings" | "health" | "logs" }
  | { tab: "day-close"; view: "list" | "new" }
  | { tab: "day-close"; view: "detail"; day: string }
  | { tab: "items"; view: "list" | "new" }
  | { tab: "items"; view: "detail" | "edit"; id: number }
  | { tab: "sales"; view: "list" | "new" | "return-list" | "return-new" }
  | { tab: "sales"; view: "detail" | "edit" | "return-detail"; id: number }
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
  [/^inward$/, () => ({ tab: "inward", view: "list" })],
  [/^inward\/new$/, () => ({ tab: "inward", view: "new" })],
  [/^inward\/(\d+)$/, (m) => ({ tab: "inward", view: "detail", id: Number(m[1]) })],
  [/^items$/, () => ({ tab: "items", view: "list" })],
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
  // Settings owns its sub-paths (category/item) and redirects unknown ones itself.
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
  for (const [pattern, toRoute] of ROUTES) {
    const match = path.match(pattern);
    if (match) return toRoute(match);
  }
  return { tab: "not-found" };
}
