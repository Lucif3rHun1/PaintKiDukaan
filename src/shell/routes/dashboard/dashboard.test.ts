import { describe, expect, it } from "vitest";

import type { Alert } from "../../../domain/alerts";
import { shiftDaysLocal, todayLocalYyyymmdd } from "../../../lib/date";
import { alertHref } from "../../components/AlertBell";
import { dashboardAlerts, dayCloseStatus } from "../Dashboard";
import { chartRange, counterCollected, datesBetween, sortReorder } from "./shared";

const alert = (id: number, patch: Partial<Alert> = {}): Alert => ({
  id,
  kind: "day_close_overdue",
  severity: "warning",
  title: "t",
  message: "m",
  roles: [],
  entity_id: null,
  created_at: id,
  read_by: {},
  resolved_at: null,
  ...patch,
});

describe("dashboard alerts", () => {
  it("hides resolved alerts and ones this user dismissed, not ones another user dismissed", () => {
    const { shown } = dashboardAlerts(
      [alert(1, { resolved_at: 5 }), alert(2, { read_by: { "7": 1 } }), alert(3, { read_by: { "8": 1 } })],
      7,
    );
    expect(shown.map((a) => a.id)).toEqual([3]);
  });

  it("folds low stock into one line and shows at most 3 lines by severity, then recency", () => {
    const rows = [
      alert(1, { kind: "low_stock" }),
      alert(2, { kind: "low_stock" }),
      alert(3),
      alert(4, { kind: "backup_overdue", severity: "error" }),
      alert(5),
      alert(6, { severity: "info" }),
    ];
    const { lowStock, shown, more } = dashboardAlerts(rows, 7);
    expect(lowStock).toBe(2);
    expect(shown.map((a) => a.id)).toEqual([4, 5]);
    expect(more).toBe(2);
  });

  it("opens the missed day, the item, or backup settings", () => {
    const dayMs = Date.UTC(2026, 8, 24);
    expect(alertHref(alert(1, { entity_id: `3/${dayMs}` }))).toBe("#/day-close/new?date=2026-09-24");
    expect(alertHref(alert(1, { kind: "low_stock", entity_id: "12" }))).toBe("#/items/12");
    expect(alertHref(alert(1, { kind: "backup_overdue", entity_id: "backup" }))).toBe("#/settings/system/backup");
  });
});

describe("day-close status", () => {
  it("is overdue only while yesterday is unclosed, like the backend alert", () => {
    const y = "2026-09-24";
    expect(dayCloseStatus([{ day: "2026-09-24" }, { day: "2026-09-23" }], y)).toEqual({ latest: y, overdue: false });
    // Today closed does not make up for a missed yesterday.
    expect(dayCloseStatus([{ day: "2026-09-25" }, { day: "2026-09-23" }], y)).toEqual({ latest: "2026-09-25", overdue: true });
    expect(dayCloseStatus([], y)).toEqual({ latest: null, overdue: true });
  });
});

describe("dashboard figures", () => {
  it("sorts the reorder list negative, then out, then lowest against its minimum", () => {
    const rows = [
      { id: 1, current_qty: 4, min_stock: 5 },
      { id: 2, current_qty: 0, min_stock: 5 },
      { id: 3, current_qty: 1, min_stock: 10 },
      { id: 4, current_qty: -2, min_stock: 5 },
    ];
    expect(sortReorder(rows).map((r) => r.id)).toEqual([4, 2, 3, 1]);
  });

  it("counts counter takings without the khata (balance) mode", () => {
    const row = (by_mode: { mode: string; amount: number }[]) => ({ date: "", bill_count: 0, grand_total: 0, total_discount: 0, by_mode });
    expect(counterCollected([row([{ mode: "cash", amount: 500 }, { mode: "balance", amount: 300 }]), row([{ mode: "upi", amount: 200 }])])).toBe(700);
  });

  it("widens Today to 7 days and All time to 30 for the chart", () => {
    const today = todayLocalYyyymmdd();
    expect(chartRange({ from: today, to: today }, today)).toEqual({ from: shiftDaysLocal(6), to: today, label: "last 7 days" });
    expect(chartRange({ from: "", to: "" }, today)).toEqual({ from: shiftDaysLocal(29), to: today, label: "last 30 days" });
    expect(datesBetween("2026-02-27", "2026-03-01")).toEqual(["2026-02-27", "2026-02-28", "2026-03-01"]);
  });
});
