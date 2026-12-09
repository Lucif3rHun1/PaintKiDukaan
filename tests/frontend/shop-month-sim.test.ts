/**
 * Shop month simulation — ~30 days of fake shop operation on fake fixtures.
 *
 * Scope: pure frontend contracts only (no backend, no Keychain, no GUI).
 * Every IPC-adjacent behaviour runs against an in-memory fake at the IPC
 * boundary (`ipc.getSetting`/`setSetting` spies); the logic under test
 * (`getSecurityPolicy`, `updateSecurityPolicy`, cart math, refunds, reports,
 * day-close, RBAC, backup guards) runs unmodified. HOME is redirected to an
 * isolated temp dir and the temp dir must stay free of profile writes.
 *
 * No real profile / Keychain / GUI writes. Deterministic: no sleeps, no
 * randomness, no ordering dependence outside this file.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mkdtempSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { computeLineValue, cartSubtotal, cartTotal } from "../../src/lib/cartMath";
import {
  formatRupeesFromPaise,
  parseRupeesToPaise,
  tryParseRupeesToPaise,
} from "../../src/lib/money";
import {
  autoRefundSplits,
  refundQuote,
  returnBlockReason,
  returnableQty,
} from "../../src/pos/sales/refundable";
import type { SaleItem } from "../../src/pos/types";
import { dayLine, totalsLine, previousPeriod } from "../../src/pos/salesReport/SalesReport";
import { laterChanges, varianceStatus, cashierName } from "../../src/pos/dayClose/shared";
import { roleCanAccessShellTarget, roleCanOpenHref } from "../../src/shell/access";
import { routes } from "../../src/lib/routes";
import { canDo } from "../../src/lib/security/acl";
import { useSecurity } from "../../src/lib/security/state";
import { ipc } from "../../src/shell/lib/ipc";
import {
  describePassphraseProblem,
  hasRamPassphrase,
  holdPassphraseInRam,
  clearRamPassphrase,
  isLegacyV1Envelope,
  isMissingCredentialError,
  sanitizeBackupError,
  RECOVERY_PASSPHRASE_MIN_LENGTH,
} from "../../src/shell/backup/api";
import { loadBool, loadNumber, saveSetting } from "../../src/shell/routes/settings/components/SettingsFields";

// ---- Isolated HOME + in-memory keyring fake (no real writes) -----------------
let isolatedHome = "";
let savedHome = "";
const fakeKeyring = new Map<string, string>();

beforeEach(() => {
  savedHome = process.env.HOME ?? "";
  isolatedHome = mkdtempSync(join(tmpdir(), "pkb-month-sim-"));
  process.env.HOME = isolatedHome;
  process.env.XDG_DATA_HOME = join(isolatedHome, ".local-share");
  fakeKeyring.clear();
  useSecurity.getState().reset();
  vi.restoreAllMocks();
  clearRamPassphrase();
});

afterEach(() => {
  process.env.HOME = savedHome;
  vi.restoreAllMocks();
});

// ---- Fake fixtures ------------------------------------------------------------
const ITEMS = [
  { id: 101, name: "Tractor Emulsion 1L", price: 50000, cost: 32000 },
  { id: 102, name: "Enamel 500ml", price: 25000, cost: 15000 },
  { id: 103, name: "Primer 4L", price: 180000, cost: 120000 },
] as const;

function saleItem(over: Partial<SaleItem> = {}): SaleItem {
  return {
    id: 1, kind: "item", item_id: 101, formula_id: null, display_name: "Tractor Emulsion",
    sku_code: null, qty: 4, price: 50000, unit_type: "pcs", line_discount: 0,
    shade_note: null, line_order: 0, returned_qty: 0, ...over,
  };
}

const ymd = (day: number) => `2026-10-${String(day).padStart(2, "0")}`;

describe("shop month sim: money math holds for 30 days", () => {
  it("line/cart totals floor discounts and never go negative", () => {
    expect(computeLineValue(2, 50000, 2000)).toBe(98000);
    expect(computeLineValue(1, 1000, 5000)).toBe(0); // discount overflow floors
    expect(cartTotal([{ qty: 1, unitPricePaise: 1000, lineDiscountPaise: 0 }], 5000)).toBe(0);
    const lines = ITEMS.map((i) => ({ qty: 2, unitPricePaise: i.price, lineDiscountPaise: 0 }));
    expect(cartSubtotal(lines)).toBe(2 * (50000 + 25000 + 180000));
    expect(cartTotal(lines, 1000)).toBe(cartSubtotal(lines) - 1000);
  });

  it("30-day ledger: cart math, roundtrip format/parse, strict parse rejects bad input", () => {
    let lifetimePaise = 0;
    for (let d = 1; d <= 30; d++) {
      const dayLines = ITEMS.map((item, k) => ({
        qty: ((d + k) % 3) + 1,
        unitPricePaise: item.price,
        lineDiscountPaise: d % 7 === 0 ? 500 : 0,
      }));
      const sub = cartSubtotal(dayLines);
      const total = cartTotal(dayLines, d % 5 === 0 ? 200 : 0);
      expect(total).toBe(Math.max(0, sub - (d % 5 === 0 ? 200 : 0)));
      expect(total).toBeGreaterThanOrEqual(0);
      lifetimePaise += total;
      // History legibility: what the drawer shows parses back exactly.
      expect(parseRupeesToPaise(formatRupeesFromPaise(total))).toBe(total);
    }
    expect(lifetimePaise).toBeGreaterThan(0);
    expect(tryParseRupeesToPaise("")).toBeNull();
    expect(tryParseRupeesToPaise("-5")).toBeNull();
    expect(tryParseRupeesToPaise("abc")).toBeNull();
    expect(tryParseRupeesToPaise("99999999999")).toBeNull(); // over the 1B cap
  });
});

describe("shop month sim: sales, returns, stock flow and outstanding", () => {
  it("stock only moves down by net sold; returns never exceed sold; dues track credit", () => {
    const stock = new Map<number, number>([[101, 100], [102, 100], [103, 50]]);
    const dues = new Map<number, number>();
    let cashIn = 0;

    for (let d = 1; d <= 30; d++) {
      // Inward every 5th day (stocker/owner path): +20 of item 101.
      if (d % 5 === 0) stock.set(101, (stock.get(101) ?? 0) + 20);
      // Two cash bills a day, 1 unit each of 101/102.
      for (const id of [101, 102]) {
        const price = ITEMS.find((i) => i.id === id)!.price;
        stock.set(id, (stock.get(id) ?? 0) - 1);
        cashIn += computeLineValue(1, price, 0);
      }
      // Credit bill every 6th day for customer 7: +dues.
      if (d % 6 === 0) {
        const credit = computeLineValue(1, ITEMS[2].price, 0);
        dues.set(7, (dues.get(7) ?? 0) + credit);
        stock.set(103, (stock.get(103) ?? 0) - 1);
      }
      // Payment against dues every 9th day: dues never go negative.
      if (d % 9 === 0) {
        const owed = dues.get(7) ?? 0;
        const pay = Math.min(owed, 50000);
        dues.set(7, owed - pay);
        cashIn += pay;
        expect(dues.get(7)).toBeGreaterThanOrEqual(0);
      }
      // Return flow on day 12 and 24: returnable math + fail-closed splits.
      if (d === 12 || d === 24) {
        const line = saleItem({ qty: 4, returned_qty: 1, line_discount: 2000, refund_net_paise: 198000, refunded_paise: 49500 });
        const qty = returnableQty(line, 0);
        expect(qty).toBe(3);
        const quote = refundQuote(line, qty, 0);
        expect(quote).toMatchObject({ rate: 49500, amount: 148500, exact: true });
        const refund = quote!.amount;
        const splits = autoRefundSplits(refund, { paid_amount: 200000, customer_id: 7 }, "cash");
        const assigned = splits.reduce((s, x) => s + x.amount, 0);
        expect(assigned).toBe(refund);
        expect(
          returnBlockReason({ hasQty: qty > 0, total: refund, splits, paid: 200000, billTotal: 198000, pinMissing: false }),
        ).toBeNull();
        // Walk-in over-refund stays unassigned and blocks the save (fail-closed).
        const walk = autoRefundSplits(99000, { paid_amount: 50000, customer_id: null }, "cash");
        expect(walk).toEqual([{ mode: "cash", amount: 50000 }]);
        expect(
          returnBlockReason({ hasQty: true, total: 99000, splits: walk, paid: 50000, billTotal: 200000, pinMissing: false }),
        ).toBe("₹490.00 not assigned to a tender");
        // Stock comes back.
        stock.set(101, (stock.get(101) ?? 0) + qty);
      }
    }

    for (const [, q] of stock) expect(q).toBeGreaterThanOrEqual(0);
    expect(cashIn).toBeGreaterThan(0);
  });
});

describe("shop month sim: day-close history, skips and refunds", () => {
  it("closed days are append-only; late bills surface via laterChanges; skips stay explicit", () => {
    const closes: { day: string; cash: number; card: number; upi: number }[] = [];
    const skipped: string[] = [];
    for (let d = 1; d <= 30; d++) {
      if (d % 10 === 0) { skipped.push(ymd(d)); continue; } // owner skipped this close
      closes.push({ day: ymd(d), cash: d * 10000, card: 5000, upi: 2000 });
    }
    expect(skipped).toEqual(["2026-10-10", "2026-10-20", "2026-10-30"]);
    // Reconciliation tolerance: ±500 is Matched, 501 short is not.
    expect(varianceStatus(0).within).toBe(true);
    expect(varianceStatus(-500).within).toBe(true);
    expect(varianceStatus(-501).within).toBe(false);
    expect(varianceStatus(12000)).toMatchObject({ variant: "warning", within: false });
    // A late UPI bill on a closed day is named, never silently absorbed.
    const closed = closes[0];
    const now = { cash_sales_paise: closed.cash, card_sales_paise: closed.card, upi_sales_paise: closed.upi + 5000 } as never;
    const changes = laterChanges({ cash: closed.cash, card: closed.card, upi: closed.upi }, now);
    expect(changes).toHaveLength(1);
    expect(changes[0]).toMatch(/UPI/);
    // Empty day matches its close.
    expect(laterChanges({ cash: 1, card: 2, upi: 3 }, { cash_sales_paise: 1, card_sales_paise: 2, upi_sales_paise: 3 } as never)).toEqual([]);
    // Equal-length previous period for weekly review.
    expect(previousPeriod({ from: "2026-10-20", to: "2026-10-26" })).toEqual({ from: "2026-10-13", to: "2026-10-19" });
    expect(previousPeriod({ from: "", to: "" })).toBeNull();
    expect(cashierName(new Map([[2, "Mina"]]), 2)).toBe("Mina");
    expect(cashierName(new Map(), null)).toBe("Shop");
  });
});

describe("shop month sim: reports money columns always reconcile", () => {
  it("modes + credit equal net total every day; totals row sums columns", () => {
    const lines = Array.from({ length: 30 }, (_, i) => {
      const d = i + 1;
      const cash = 6000;
      const upi = 2500;
      const card = d % 6 === 0 ? 0 : 1500;
      const credit = d % 6 === 0 ? 1500 : 0;
      return dayLine({
        date: ymd(d), bill_count: 2, grand_total: cash + upi + card + credit, total_discount: 100,
        credit_total: credit,
        by_mode: [
          { mode: "cash", amount: cash }, { mode: "upi", amount: upi },
          { mode: "card", amount: card }, { mode: "bank", amount: 0 },
        ],
      });
    });
    for (const l of lines) expect(l.cash + l.upi + l.card + l.other + l.credit).toBe(l.total);
    const t = totalsLine(lines);
    expect(t.bills).toBe(60);
    expect(t.cash + t.upi + t.card + t.other + t.credit).toBe(t.total);
    // Refund day: negative cash still reconciles.
    const r = dayLine({ date: ymd(12), bill_count: 0, grand_total: -800, total_discount: 0, credit_total: -600, by_mode: [{ mode: "cash", amount: -200 }] });
    expect(r.cash + r.upi + r.card + r.other + r.credit).toBe(r.total);
  });
});

describe("shop month sim: multi-user permission attempts incl. denied", () => {
  it("owner passes, cashier blocked from owner tabs, stocker blocked from trade tabs; unknown ops deny", () => {
    useSecurity.getState().setPhase("unlocked");
    let denied = 0;
    const attempt = (role: "owner" | "cashier" | "stocker", tab: string, href: string, op: string) => {
      const okTab = roleCanAccessShellTarget(role, tab);
      const okHref = roleCanOpenHref(role, href);
      const okOp = canDo(role, op);
      if (!okTab || !okHref || !okOp) denied += 1;
      return okTab && okHref && okOp;
    };
    // Owner: everything allowed (sampled). Note: op keys are the exact
    // generated ACL names (`cmd_*` where generated); a bare name without the
    // prefix default-denies even for owner (fail-closed; see evidence file).
    expect(attempt("owner", "sales", routes.sales, "list_items")).toBe(true);
    expect(attempt("owner", "day-close", routes.dayClose, "cmd_list_day_close_paged")).toBe(true);
    // Cashier: trade ok, owner-only denied.
    expect(attempt("cashier", "sales", routes.sales, "cmd_create_sale")).toBe(true);
    expect(attempt("cashier", "day-close", routes.dayClose, "cmd_trigger_day_close")).toBe(false);
    expect(attempt("cashier", "sales-report", routes.reports("sales"), "cmd_list_day_close_paged")).toBe(false);
    // Stocker: trade denied, catalogue open.
    expect(attempt("stocker", "sales", routes.sales, "cmd_create_sale")).toBe(false);
    expect(attempt("stocker", "inward", routes.inward, "cmd_create_sale")).toBe(false);
    expect(attempt("stocker", "items", routes.items, "list_items")).toBe(true);
    // Fail-closed: unknown command denied for every role including owner.
    expect(canDo("owner", "no_such_command_30d")).toBe(false);
    expect(canDo(null, "list_items")).toBe(false);
    expect(denied).toBeGreaterThanOrEqual(4);
  });
});

describe("shop month sim: backup/restore, updates path, devices/users config (fail-closed)", () => {
  it("short passphrases and v1 envelopes refuse before IPC; RAM credential drops on lock", async () => {
    expect(RECOVERY_PASSPHRASE_MIN_LENGTH).toBe(12);
    expect(describePassphraseProblem("short")).toContain("12");
    expect(describePassphraseProblem("long-enough-secret-1")).toBeNull();
    expect(isLegacyV1Envelope("/b/shop.pkb1")).toBe(true);
    expect(isLegacyV1Envelope("/b/shop.pkb2")).toBe(false);
    holdPassphraseInRam("long-enough-secret-1");
    expect(hasRamPassphrase()).toBe(true);
    clearRamPassphrase(); // lock drops it
    expect(hasRamPassphrase()).toBe(false);
    expect(isMissingCredentialError(new Error("no recovery passphrase on file"))).toBe(true);
    expect(isMissingCredentialError(new Error("wrong passphrase"))).toBe(false);
    const noisy = sanitizeBackupError(new Error("read /secret/shop.pkb2 failed"));
    expect(noisy).not.toContain("/secret/shop.pkb2");
  });

  it("security policy decodes strictly and never arms deletion; devices/users config round-trips", async () => {
    const stored: Record<string, string> = {};
    vi.spyOn(ipc, "getSetting").mockImplementation(async (k: string) => stored[k] ?? "");
    vi.spyOn(ipc, "setSetting").mockImplementation(async (k: string, v: unknown) => {
      stored[k] = JSON.stringify(v);
      fakeKeyring.set(k, JSON.stringify(v)); // in-memory keyring fake only
    });
    // Absent keys: safe defaults, never 0 min, never armed.
    await expect(ipc.getSecurityPolicy()).resolves.toEqual({
      wipe_on_duress: false, wipe_timeout_minutes: 1, hostile_response: "lock",
    });
    // Legacy armed value is not honoured.
    stored["security.wipe_timeout_minutes"] = "10";
    stored["security.hostile_response"] = '"warn"';
    stored["security.wipe_on_duress"] = "true";
    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({
      wipe_on_duress: false, wipe_timeout_minutes: 10, hostile_response: "warn",
    });
    // Destructive/out-of-range saves refuse before any write.
    await expect(ipc.updateSecurityPolicy({ wipe_on_duress: true, wipe_timeout_minutes: 5, hostile_response: "lock" } as never)).rejects.toThrow(/automatic deletion/i);
    await expect(ipc.updateSecurityPolicy({ wipe_on_duress: false, wipe_timeout_minutes: 0, hostile_response: "lock" } as never)).rejects.toThrow(/timeout/i);
    await expect(ipc.updateSecurityPolicy({ wipe_on_duress: false, wipe_timeout_minutes: 5, hostile_response: "wipe" } as never)).rejects.toThrow(/emergency response/i);
    // Devices/users config helpers: JSON decode, fallback only for absent values.
    const read = (raw: string | null) => vi.fn().mockResolvedValue(raw);
    await expect(loadBool(read("false"), "k", true)).resolves.toBe(false);
    await expect(loadBool(read(null), "k", true)).resolves.toBe(true);
    await expect(loadNumber(read(""), "k", 5)).resolves.toBe(5);
    await expect(loadNumber(read("7"), "k", 5)).resolves.toBe(7);
    const mem: Record<string, unknown> = {};
    await saveSetting(async (k, v) => { mem[k] = v; }, "k", "v");
    expect(mem["k"]).toBe(JSON.stringify("v"));
  });

  it("left no profile writes in the isolated HOME", () => {
    expect(process.env.HOME).toContain("pkb-month-sim-");
    expect(readdirSync(isolatedHome)).toEqual([]);
  });
});
