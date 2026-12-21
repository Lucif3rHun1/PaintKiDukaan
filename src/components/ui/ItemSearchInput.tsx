import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  Paintbrush,
  Search,
  ScanBarcode,
} from "lucide-react";
import { invalidateList } from "@/lib/query/invalidateList";
import { createItem, getItem, listItems, lookupItem } from "../../domain/items/api";
import { getGroup, groupDetailKey, hasGroupedProjection } from "../../domain/items/groupedApi";
import { rateLabel, variationQuantity, wholePiecesAvailable, type SaleVariation } from "../../pos/sales/rates";
import { listSaleUnits } from "../../domain/units/api";
import { formatHitName } from "../../domain/items/display";
import { listFormulas } from "../../domain/ipc";
import { listLocations } from "../../domain/locations/api";
import { useBarcodeScan } from "../../lib/hooks/useBarcodeScan";
import { Badge, Button, LoadError, MoneyInput, Skeleton } from "../ui";
import { cn } from "../ui/cn";
import { useListboxNav } from "./Combobox";
import { VariationPickerDialog } from "./VariationPickerDialog";
import { toTitleCase } from "../../lib/format/titleCase";
import { formatRupeesFromPaise } from "../../lib/money";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { takeUiLease } from "../../lib/security/state";
import type { FormulaSearchHit, Location } from "../../domain/types";
import type { Item, ItemLookup, ItemSearchHit, SaleUnit } from "../../lib/types";

export interface SearchDisplayConfig {
  priceField?: "retail" | "cost";
  showBrand?: boolean;
  /** Show SKU code in suggestion. Default true. */
  showSku?: boolean;
  /** Show stock pill in suggestion. Default true. */
  showStock?: boolean;
}

interface Props {
  onPick: (hit: SaleItemSearchHit | FormulaSearchHit) => void;
  groupedSale?: boolean;
  allowOutOfStock?: boolean;
  onCreateItem?: () => void;
  /** Quick-create refuses a ₹0 retail price (the sales picker, which can't sell an unpriced item). */
  requirePrice?: boolean;
  onCreateFormula?: () => void;
  acceptFormula?: boolean;
  /**
   * False parks the barcode listener. Exactly one mounted ItemSearchInput may
   * listen at a time — a page-level input must pass `false` while a dialog that
   * contains its own item search is open, or one scan fires both handlers.
   */
  scanEnabled?: boolean;
  display?: SearchDisplayConfig;
  /**
   * Optional scope that restricts which items appear in the search dropdown
   * and supplies per-item bought/refundable/retail info sourced from linked
   * invoices. When set, rows whose refundable is ≤ 0 are disabled and
   * labelled "fully refunded" (parent-bound to sales with no remaining headroom).
   * Forward-compatible shape for future scopes (vendor returns, exchanges).
   */
  scope?: {
    kind: "linked_invoices";
    /**
     * Per-item context indexed by item id; merged across all linked sales
     * so the first sale that mentioned the item wins. Items not present
     * in the map are assumed to have `refundable = Infinity` (unscoped).
     */
    itemsByItemId: ReadonlyMap<number, ScopeItem>;
  };
}

export interface ScopeItem {
  bought: number;
  refundable: number;
  retail_price_paise: number;
  display_name: string;
}

export type SaleItemSearchHit = ItemSearchHit & { variation?: SaleVariation; projectionUnavailable?: boolean };
type SearchHit = SaleItemSearchHit | FormulaSearchHit | { kind: "group"; id: number; name: string };

function isItem(hit: SearchHit): hit is SaleItemSearchHit {
  return !("kind" in hit);
}

function hasStock(variation: SaleVariation) {
  return variation.current_qty > 0 && (variation.measure == null || !variationQuantity(variation).whole_units_only
    || wholePiecesAvailable(variation.current_qty, variation.measure) > 0);
}

type StockStatus = "in-stock" | "low" | "out";

function stockStatus(item: ItemSearchHit): StockStatus {
  if (item.current_qty <= 0) return "out";
  const minQty = item.min_stock ?? 0;
  if (minQty > 0 && item.current_qty <= minQty) return "low";
  return "in-stock";
}

const STATUS_STYLES: Record<StockStatus, { pill: string; text: string; icon: typeof CheckCircle2 }> = {
  "in-stock": {
    pill: "bg-success/15 text-success",
    text: "text-success",
    icon: CheckCircle2,
  },
  low: {
    pill: "bg-warning/15 text-warning",
    text: "text-warning",
    icon: AlertTriangle,
  },
  out: {
    pill: "bg-destructive/15 text-destructive",
    text: "text-destructive",
    icon: AlertTriangle,
  },
};

function stockLabel(item: ItemSearchHit, status: StockStatus): string {
  if (status === "out") return "Out of stock";
  if (status === "low") return `Low · ${item.current_qty} left`;
  return `${item.current_qty} in stock`;
}

export function itemToSearchHit(item: Item): SaleItemSearchHit {
  return {
    id: item.id,
    sku_code: item.sku_code,
    barcode: item.barcode ?? "",
    name: item.name,
    brand: item.brand,
    retail_price_paise: item.retail_price_paise,
    cost_paise: item.cost_paise,
    unit_code: item.unit_code ?? "",
    unit_label: item.unit_label ?? "",
    sell_unit: item.sell_unit || "pcs",
    current_qty: item.current_qty,
    min_stock: item.min_stock,
    ...(hasGroupedProjection(item) && { variation: item }),
  };
}

export function ItemSearchInput({
  onPick,
  groupedSale = false,
  allowOutOfStock = false,
  onCreateItem,
  requirePrice = false,
  onCreateFormula,
  acceptFormula = true,
  display,
  scope,
  scanEnabled = true,
}: Props) {
  const allowRow = (itemId: number): boolean => {
    const info = scope?.itemsByItemId.get(itemId);
    if (!info) return true;
    return info.refundable > 0;
  };
  const priceField = display?.priceField ?? "retail";
  const showSku = display?.showSku ?? true;
  const showStock = display?.showStock ?? true;
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SearchHit[]>([]);
  const [scanHint, setScanHint] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searchAttempt, setSearchAttempt] = useState(0);
  const [groupId, setGroupId] = useState<number | null>(null);
  const restoreSearchFocus = useRef(false);
  const group = useQuery({
    queryKey: groupDetailKey(groupId ?? 0),
    queryFn: () => getGroup(groupId!),
    enabled: groupId != null,
    staleTime: 0,
    refetchOnMount: "always",
  });
  const [quickName, setQuickName] = useState("");
  const [quickPrice, setQuickPrice] = useState(0);
  const [quickMinStock, setQuickMinStock] = useState(0);
  const [quickBusy, setQuickBusy] = useState(false);
  const [quickError, setQuickError] = useState<string | null>(null);
  const [locations, setLocations] = useState<Location[]>([]);
  const saleUnits: SaleUnit[] = useQuery({ queryKey: ["sale-units"], queryFn: () => listSaleUnits() }).data ?? [];
  const [quickSuggestions, setQuickSuggestions] = useState<ItemSearchHit[]>([]);
  const listId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const canScan = scanEnabled && groupId == null && !quickBusy;
  const lastScan = useRef<{ code: string; source: "enter" | "native"; ts: number } | null>(null);
  useLayoutEffect(() => {
    lastScan.current = null;
  }, [canScan]);
  useLayoutEffect(() => {
    if (groupId !== null || !restoreSearchFocus.current) return;
    restoreSearchFocus.current = false;
    inputRef.current?.focus({ preventScroll: true });
  }, [groupId]);
  const listboxRef = useRef<HTMLDivElement>(null);
  const quickNameRef = useRef<HTMLInputElement>(null);
  const quickSearchSkipRef = useRef(false);
  const searchSeqRef = useRef(0);

  useEffect(() => {
    if (!query.trim()) {
      searchSeqRef.current++; // drop a search still in flight
      setResults([]);
      setSearching(false);
      setSearchError(null);
      return;
    }
    setSearching(true);
    setSearchError(null);
    const seq = ++searchSeqRef.current;
    const timer = setTimeout(() => {
      const trimmed = query.trim();
      const itemSearch = listItems({ query: trimmed, limit: 20 });
      const matches = groupedSale ? Promise.allSettled([itemSearch, listItems({ brand: trimmed, limit: 20 })]).then((pages) => {
        const items = pages.flatMap((page) => page.status === "fulfilled" ? page.value : []);
        if (pages.every((page) => page.status === "rejected")) throw new Error("Couldn't search products");
        if (pages.some((page) => page.status === "rejected") && searchSeqRef.current === seq) {
          setSearchError("Some search results couldn't load.");
        }
        return [...new Map(items.map((item) => [item.id, item])).values()];
      }) : itemSearch;
      const promises: [
        Promise<unknown>,
        ((value: unknown) => void) | null,
      ][] = [
        [
          matches.then((items) => {
            if (!groupedSale) return items.map(itemToSearchHit);
            const groups = new Map<number, Extract<SearchHit, { kind: "group" }>>();
            const hits = items.map(itemToSearchHit).filter((hit) => {
              const v = hit.variation;
              if (!v || v.is_default_variation) return true;
              const suffix = ` · ${v.variation_label}`;
              const name = v.name.endsWith(suffix) ? v.name.slice(0, -suffix.length) : v.name;
              const term = trimmed.toLowerCase();
              const exactVariation = [hit.sku_code, hit.barcode, v.variation_label, hit.name]
                .some((text) => text?.toLowerCase() === term);
              const groupMatch = [name, hit.brand].some((text) => text?.toLowerCase().includes(term));
              if (exactVariation || !groupMatch) return true;
              groups.set(v.group_id, { kind: "group", id: v.group_id, name });
              return false;
            });
            return [...hits.filter((hit) => !hit.variation?.is_default_variation || !groups.has(hit.variation.group_id)
              || [hit.sku_code, hit.barcode].some((code) => code?.toLowerCase() === trimmed.toLowerCase())), ...groups.values()];
          }),
          null,
        ],
      ];
      if (acceptFormula) {
        promises.push([
          listFormulas({ query: trimmed }).then((rows) =>
            rows
              .filter((f) => f.is_active)
              .slice(0, 8)
              .map<FormulaSearchHit>((f) => ({
                kind: "formula",
                id: f.id,
                id_code: f.id_code,
                name: f.name,
                retail_price_paise: f.retail_price_paise,
                with_base: f.with_base,
                base_item_name: f.base_item_name,
              })),
          ),
          null,
        ]);
      }
      Promise.allSettled(promises.map(([p]) => p))
        .then((settled) => {
          if (searchSeqRef.current !== seq) return;
          let combined: SearchHit[] = [];
          for (const r of settled) {
            if (r.status === "fulfilled") combined.push(...(r.value as SearchHit[]));
          }
          if (settled.some((r) => r.status === "rejected")) setSearchError("Some search results couldn't load.");
          if (scope?.kind === "linked_invoices") {
            const allowed = scope.itemsByItemId;
            combined = combined.filter(
              (h) => !isItem(h) || allowed.has(h.id),
            );
          }
          combined.sort((a, b) => {
            const aKind = !isItem(a) && a.kind === "formula" ? 1 : 0;
            const bKind = !isItem(b) && b.kind === "formula" ? 1 : 0;
            return aKind - bKind;
          });
          setResults(combined);
        })
        .finally(() => {
          if (searchSeqRef.current === seq) setSearching(false);
        });
    }, 200);
    return () => { clearTimeout(timer); searchSeqRef.current++; };
  }, [query, acceptFormula, groupedSale, searchAttempt]);

  useEffect(() => {
    let mounted = true;
    listLocations(false).then(
      (value) => {
        if (mounted) setLocations(value);
      },
      () => {},
    );
    return () => {
      mounted = false;
    };
  }, []);

  // ponytail: removed auto-focus on quick-create name field — it steals focus from the search input after first keystroke when no results found

  useEffect(() => {
    if (quickSearchSkipRef.current) {
      quickSearchSkipRef.current = false;
      return;
    }
    if (!quickName.trim()) {
      setQuickSuggestions([]);
      return;
    }
    const timer = setTimeout(() => {
      listItems({ query: quickName.trim(), limit: 5 })
        .then((items) => {
          setQuickSuggestions(items.map(itemToSearchHit));
        })
        .catch(() => setQuickSuggestions([]));
    }, 300);
    return () => clearTimeout(timer);
  }, [quickName]);

  function lookupToHit(item: ItemLookup): ItemSearchHit | null {
    if (item.scope === "stocker") {
      const current_qty = item.qty_per_loc.reduce((sum, q) => sum + q.qty, 0);
      return {
        id: item.id,
        sku_code: item.sku_code,
        barcode: "",
        name: item.name,
        brand: null,
        retail_price_paise: 0,
        cost_paise: 0,
        unit_code: "",
        unit_label: "",
        sell_unit: "pcs",
        current_qty,
        min_stock: item.min_stock ?? 0,
      };
    }
    if (item.scope === "cashier") {
      return {
        id: item.id,
        sku_code: item.sku_code,
        barcode: "",
        name: item.name,
        brand: null,
        retail_price_paise: item.retail_price_paise,
        cost_paise: 0,
        unit_code: item.unit,
        unit_label: item.unit,
        sell_unit: item.sell_unit,
        current_qty: item.in_stock,
        min_stock: 0,
      };
    }
    return {
      id: item.id,
      sku_code: item.sku_code,
      barcode: item.barcode ?? "",
      name: item.name,
      brand: item.brand,
      retail_price_paise: item.retail_price_paise,
      cost_paise: item.cost_paise ?? 0,
      unit_code: item.unit_code ?? "",
      unit_label: item.unit_label ?? "",
      sell_unit: item.sell_unit,
      current_qty: item.current_qty,
      min_stock: item.min_stock ?? 0,
    };
  }

  const rowDisabled = (hit: SearchHit): boolean =>
    isItem(hit) && (hit.projectionUnavailable === true
      || (!allowOutOfStock && (groupedSale && hit.variation ? !hasStock(hit.variation) : stockStatus(hit) === "out"))
      || !allowRow(hit.id));

  /** Exact barcode/SKU match for scan-and-Enter; prefers the listed row, which carries the full fields. */
  async function findExact(code: string, live: () => boolean): Promise<SearchHit | null> {
    const found = await lookupItem(code);
    if (!live() || !inputRef.current) return null;
    if (found && groupedSale) {
      const full = await getItem(found.id).catch(() => null);
      if (!live() || !inputRef.current) return null;
      if (!full) {
        setScanHint(`Scanned: ${code} — couldn't load this variation. Scan again to retry.`);
        const compact = lookupToHit(found);
        return compact && { ...compact, projectionUnavailable: true };
      }
      const hit = itemToSearchHit(full);
      if (rowDisabled(hit)) setScanHint(`Scanned: ${code} — insufficient stock`);
      return hit;
    }
    const hit = found ? lookupToHit(found) : null;
    if (!hit || (scope && !scope.itemsByItemId.has(hit.id))) return null;
    if (rowDisabled(hit)) setScanHint(`Scanned: ${code} — ${allowRow(hit.id) ? "out of stock" : "fully refunded"}`);
    return results.find((r) => isItem(r) && r.id === hit.id) ?? hit;
  }

  // A keyboard wedge can deliver both Enter and a native event in either order.
  // Consume only the matching opposite half, never two successive scans.
  function pairedScan(code: string, source: "enter" | "native", ts: number) {
    const previous = lastScan.current;
    const paired = previous && previous.source !== source && previous.code === code.toLowerCase()
      && Math.abs(previous.ts - ts) <= 250;
    lastScan.current = paired ? null : { code: code.toLowerCase(), source, ts };
    return paired;
  }

  const live = takeUiLease();
  const keyboardActive = () => live() && inputRef.current?.dataset.scanEnabled === "true"
    && (document.activeElement === inputRef.current || document.activeElement === document.body);
  const options = searching ? [] : results;
  const nav = useListboxNav<SearchHit>({
    id: listId,
    query,
    options,
    hasContent: query.trim().length > 0,
    onPick: (hit) => { if (keyboardActive()) handlePick(hit); },
    isDisabled: rowDisabled,
    resolveExact: (code) => findExact(code, keyboardActive),
  });
  const { open, setOpen, activeIndex } = nav;

  useBarcodeScan({
    inputRef,
    enabled: canScan,
    onScan: (barcode, ts, current) => {
      const trimmed = barcode.trim();
      if (!trimmed || pairedScan(trimmed, "native", ts)) return;
      setScanHint(`Scanned: ${trimmed}`);
      setOpen(true);
      void findExact(trimmed, current)
        .catch(() => null)
        .then((hit) => {
          if (!current() || !inputRef.current) return;
          if (hit && !rowDisabled(hit)) {
            handlePick(hit);
            return;
          }
          setQuery(trimmed);
          inputRef.current?.focus();
        });
    },
  });

  useEffect(() => {
    if (!open) return;
    function handleClick(event: MouseEvent) {
      if (
        inputRef.current && !inputRef.current.contains(event.target as Node) &&
        listboxRef.current && !listboxRef.current.contains(event.target as Node)
      ) {
        setOpen(false);
      }
    }
    document.addEventListener("mousedown", handleClick);
    return () => document.removeEventListener("mousedown", handleClick);
  }, [open]);

  function handlePick(hit: SearchHit) {
    if (!inputRef.current) return;
    if (!isItem(hit) && hit.kind === "group") setGroupId(hit.id);
    else onPick(hit);
    // Focus first: any onFocus→setOpen(true) it triggers is overwritten by the
    // setOpen(false) below in the same batch, and `onFocus` is now gated on a
    // non-empty query anyway.
    inputRef.current?.focus();
    setQuery("");
    setOpen(false);
    setQuickSuggestions([]);
  }

  const groupData = groupId == null || group.isFetching ? undefined : group.data;
  const variations = groupData?.variations.filter((v) => v.is_active || v.current_qty > 0) ?? [];
  const oneDefault = variations.length === 1 && variations[0].is_default_variation ? variations[0] : null;
  const basisCode = variations[0]?.stock_unit_code ?? "basis unit";
  useEffect(() => {
    if (!oneDefault) return;
    setGroupId(null);
    if (hasStock(oneDefault)) onPick(itemToSearchHit(oneDefault));
    else setScanHint(`${oneDefault.name} — insufficient stock`);
  }, [oneDefault, onPick]);

  async function handleQuickSave() {
    const name = quickName.trim();
    if (!name) {
      setQuickError("Name is required");
      return;
    }
    if (quickPrice < 0) {
      setQuickError("Price cannot be negative");
      return;
    }
    if (requirePrice && quickPrice === 0) {
      setQuickError("Enter a retail price above ₹0");
      return;
    }
    const location = locations[0];
    if (!location) {
      setQuickError("No location configured");
      return;
    }
    setQuickBusy(true);
    setQuickError(null);
    const live = takeUiLease();
    const defaultUnit = saleUnits.find((su) => su.code === "unit") ?? saleUnits[0] ?? null;
    try {
      const item = await createItem({
        name,
        retail_price_paise: quickPrice,
        cost_paise: 0,
        min_stock: quickMinStock,
        sell_unit: defaultUnit?.code ?? "unit",
        sell_unit_id: defaultUnit?.id ?? null,
        primary_location_id: location.id,
      });
      if (!live()) return;
      toast.success(`Added ${item.name}`);
      handlePick(itemToSearchHit(item));
      setQuickSuggestions([]);
      setQuickName("");
      setQuickPrice(0);
      setQuickMinStock(0);
      void invalidateList(queryClient, "cmd_list_items_paged");
    } catch (err) {
      if (live()) setQuickError(extractError(err));
    } finally {
      if (live()) setQuickBusy(false);
    }
  }

  return (
    <div className="relative">
      <div className="flex gap-2">
        <div className="relative flex-1">
          <Search
            className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
            aria-hidden="true"
          />
          <input
            ref={inputRef}
            data-shortcut="scan"
            data-scan-enabled={canScan}
            type="text"
            role="combobox"
            aria-label={groupedSale ? "Scan or search products" : undefined}
            aria-expanded={nav.expanded}
            aria-controls={nav.listboxId}
            aria-autocomplete="list"
            aria-activedescendant={nav.expanded && activeIndex >= 0 ? nav.optionId(activeIndex) : undefined}
            placeholder={acceptFormula ? "Scan barcode or search item / shade ID…" : "Scan barcode or search item…"}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setOpen(true);
              if (scanHint) setScanHint(null);
            }}
            onFocus={(event) => {
              if (event.currentTarget.value.trim()) setOpen(true);
            }}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="none"
            spellCheck={false}
            onKeyDown={(event) => {
              if (event.key === "Enter" && (!keyboardActive() || (query.trim() && pairedScan(query.trim(), "enter", Date.now())))) {
                event.preventDefault();
                return;
              }
              nav.onKeyDown(event);
            }}
            className="input h-10 w-full pl-9 pr-20"
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            icon={ScanBarcode}
            onClick={() => inputRef.current?.focus()}
            title="Focus the scan input (Ctrl/Cmd-K)"
            className="absolute right-2 top-1/2 -translate-y-1/2"
          >
            Scan
          </Button>
        </div>
      </div>
      {scanHint ? (
        <div
          role="status"
          aria-live="polite"
          className="mt-1 flex items-center gap-1.5 text-xs text-muted-foreground"
        >
          <ScanBarcode className="h-3 w-3" aria-hidden="true" />
          <span className="font-mono">{scanHint}</span>
        </div>
      ) : null}
      {nav.expanded ? (
        <div
          id={nav.listboxId}
          ref={listboxRef}
          role={options.length > 0 ? "listbox" : undefined}
          className="surface-overlay absolute z-50 mt-1 max-h-72 w-full overflow-auto rounded-lg border border-border shadow-overlay"
        >
          {searchError && !searching && (
            <LoadError compact title={searchError} error={searchError} onRetry={() => setSearchAttempt((n) => n + 1)} />
          )}
          {searching ? (
            <Skeleton aria-label="Searching products" className="m-3 h-6" />
          ) : results.length > 0 ? (
            results.map((hit, index) => {
              const isActive = index === activeIndex;
              if (!isItem(hit) && hit.kind === "group") {
                return (
                  <button key={`g-${hit.id}`} id={nav.optionId(index)} type="button" role="option" aria-selected={isActive}
                    onClick={() => handlePick(hit)}
                    className={cn("flex w-full justify-between gap-3 border-b border-border px-3 py-2 text-left text-sm", isActive ? "bg-muted" : "hover:bg-muted")}>
                    <span className="font-medium">{toTitleCase(hit.name)}</span>
                    <span className="text-muted-foreground">Choose variation</span>
                  </button>
                );
              }
              if (!isItem(hit)) {
                const display = hit.name ? `${hit.id_code} — ${hit.name}` : hit.id_code;
                return (
                  <button
                    key={`f-${hit.id}`}
                    id={nav.optionId(index)}
                    type="button"
                    role="option"
                    aria-selected={isActive}
                    onClick={() => handlePick(hit)}
                    className={cn(
                      "flex w-full items-start gap-3 border-b border-border px-3 py-2 text-left text-sm last:border-b-0",
                      isActive ? "bg-muted" : "hover:bg-muted",
                    )}
                  >
                    <Paintbrush
                      className="mt-0.5 h-4 w-4 shrink-0 text-primary"
                      aria-hidden="true"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-baseline justify-between gap-2">
                        <span className="truncate font-medium text-foreground">
                          {toTitleCase(display)}
                        </span>
                        <Badge variant="info" size="sm" className="shrink-0">
                          {hit.with_base ? (hit.base_item_name ? `base: ${hit.base_item_name}` : "with base") : "no base"}
                        </Badge>
                      </div>
                      <div className="mt-0.5 flex items-center justify-between gap-2 text-xs text-muted-foreground">
                        <span className="font-mono">shade {hit.id_code}</span>
                      </div>
                    </div>
                  </button>
                );
              }
              const status = stockStatus(hit);
              const isOut = status === "out";
              const scopeInfo = scope?.kind === "linked_invoices" ? scope.itemsByItemId.get(hit.id) : undefined;
              const fullyRefunded = scopeInfo != null && scopeInfo.refundable <= 0;
              const isRowDisabled = rowDisabled(hit);
              return (
                <button
                  key={`i-${hit.id}`}
                  id={nav.optionId(index)}
                  type="button"
                  role="option"
                  aria-selected={isActive}
                  aria-disabled={isRowDisabled}
                  disabled={isRowDisabled}
                  title={
                    fullyRefunded
                      ? "Fully refunded — no headroom left in the linked sale"
                      : isOut && !allowOutOfStock
                        ? "Out of stock — cannot be added to the bill"
                        : undefined
                  }
                  onClick={() => {
                    if (isRowDisabled) return;
                    handlePick(hit);
                  }}
                  className={cn(
                    "flex w-full items-center justify-between gap-3 border-b border-border px-3 py-2 text-left text-sm last:border-b-0",
                    isActive && !isRowDisabled ? "bg-muted" : "hover:bg-muted",
                    isRowDisabled && "cursor-not-allowed opacity-60",
                  )}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span
                        className={cn(
                          "truncate font-medium",
                          isRowDisabled ? "text-muted-foreground" : "text-foreground",
                        )}
                      >
                        {display?.showBrand ? formatHitName(hit) : toTitleCase(hit.name)}
                      </span>
                      {fullyRefunded && (
                        <Badge variant="muted" size="sm" className="shrink-0">
                          Fully refunded
                        </Badge>
                      )}
                      {scopeInfo && (
                        <Badge variant="info" size="sm" className="shrink-0">
                          Refundable {scopeInfo.refundable}
                        </Badge>
                      )}
                    </div>
                  </div>
                  <span className="shrink-0 font-semibold tabular-nums text-foreground">
                    {groupedSale && hit.variation
                      ? hit.variation.catalogue_rate_milli == null ? "Enter price"
                        : rateLabel(hit.variation.catalogue_rate_milli, hit.variation.stock_unit_code)
                      : formatRupeesFromPaise(priceField === "cost" ? hit.cost_paise : hit.retail_price_paise)}
                  </span>
                </button>
              );
            })
          ) : onCreateItem ? (
            <div className="p-3">
              <p className="mb-2 text-xs text-muted-foreground">No items found</p>
              {quickSuggestions.length > 0 ? (
                <div className="mb-2 rounded-md border border-border bg-muted/30">
                  <p className="px-2.5 pt-1.5 text-xs font-medium text-muted-foreground">Similar items — click to pre-fill</p>
                  {quickSuggestions.map((s) => {
                    return (
                      <button
                        key={`qs-${s.id}`}
                        type="button"
                        onClick={() => {
                          quickSearchSkipRef.current = true;
                          setQuickName(s.name);
                          setQuickPrice(s.retail_price_paise);
                          setQuickMinStock(s.min_stock ?? 0);
                          setQuickSuggestions([]);
                        }}
                        className="flex w-full items-center justify-between px-2.5 py-1.5 text-left text-xs hover:bg-muted"
                      >
                        <span className="truncate font-medium text-foreground">{toTitleCase(s.name)}</span>
                        <span className="shrink-0 text-muted-foreground">{s.brand ?? ""} · {s.unit_code}</span>
                      </button>
                    );
                  })}
                </div>
              ) : null}
              <div className="flex items-start gap-2">
                <input
                  ref={quickNameRef}
                  type="text"
                  value={quickName}
                  onChange={(e) => {
                    quickSearchSkipRef.current = false;
                    setQuickName(e.target.value);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void handleQuickSave();
                    }
                  }}
                  placeholder="Item name"
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  className="input h-9 flex-1"
                />
                <MoneyInput
                  value={quickPrice}
                  onChange={setQuickPrice}
                  min={0}
                  className="w-28"
                />
                <Button
                  type="button"
                  size="sm"
                  onClick={() => void handleQuickSave()}
                  loading={quickBusy}
                  disabled={quickBusy}
                >
                  Save
                </Button>
              </div>
              <div className="mt-1.5 flex items-center gap-2">
                <span className="text-xs text-muted-foreground">Unit: <strong>unit</strong></span>
                <label className="flex items-center gap-1 text-xs text-muted-foreground">
                  Min stock
                  <input
                    type="number"
                    value={quickMinStock}
                    onChange={(e) => setQuickMinStock(Number(e.target.value) || 0)}
                    min={0}
                    autoComplete="off"
                    autoCorrect="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    className="input h-8 w-16 text-xs"
                  />
                </label>
              </div>
              {quickError ? (
                <p className="mt-2 text-xs text-destructive">{quickError}</p>
              ) : null}
              <div className="mt-2 flex items-center gap-3">
                <button
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onCreateItem();
                  }}
                  className="text-xs text-primary hover:underline"
                >
                  Add item
                </button>
                {onCreateFormula && acceptFormula ? (
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onCreateFormula();
                    }}
                    className="text-xs text-primary hover:underline"
                  >
                    New shade formula
                  </button>
                ) : null}
              </div>
            </div>
          ) : (
            <div className="p-3 text-xs text-muted-foreground">No items found</div>
          )}
        </div>
      ) : null}
      {groupId != null && group.isFetching && <Skeleton aria-label="Loading variations" className="mt-2 h-8 w-48" />}
      {groupId != null && group.isError && (
        <LoadError compact title="Couldn't load variations" error={group.error} onRetry={() => void group.refetch()} />
      )}
      {groupData && !oneDefault && (
        <VariationPickerDialog
          isOpen onClose={() => {
            restoreSearchFocus.current = true;
            setGroupId(null);
          }} mode="sale" groupName={groupData.name}
          sharedPriceLabel={groupData.retail_rate_milli == null || !variations.some((v) => v.rate_source === "group")
            ? undefined : rateLabel(groupData.retail_rate_milli, basisCode)}
          onSelect={(id) => {
            const variant = variations.find((v) => v.id === id);
            if (!variant) return;
            handlePick(itemToSearchHit(variant));
            setGroupId(null);
          }}
          variations={variations.map((v) => ({
            id: v.id,
            label: v.variation_label || v.name,
            unitLabel: v.unit_label || v.sell_unit,
            stockQty: v.current_qty,
            stockDisplay: v.measure == null || !variationQuantity(v).whole_units_only ? `${v.current_qty} ${v.stock_unit_code}`
              : `${wholePiecesAvailable(v.current_qty, v.measure)} ${v.sell_unit} (${v.current_qty} ${v.stock_unit_code})`,
            priceLabel: v.rate_source !== "variation" || v.catalogue_rate_milli == null
              ? undefined : rateLabel(v.catalogue_rate_milli, v.stock_unit_code),
            requiresPrice: !v.has_catalogue_rate,
            canSelect: hasStock(v),
          }))}
        />
      )}
    </div>
  );
}
