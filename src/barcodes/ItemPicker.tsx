// The searchable item combobox on the bulk-labels compose panel: a filter over
// the item list, arrow-key navigation, and a click-outside close. It owns its
// query and open state — the page only cares which item is selected.
import { useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, Card } from "../components/ui";
import { formatItemName } from "../domain/items/display";
import type { Brand, Item } from "../domain/types";

/** Case-insensitive match over name, brand name, SKU and barcode. */
export function filterItems(items: Item[], query: string, brandMap: Map<number, string>): Item[] {
  const q = query.toLowerCase().trim();
  if (!q) return items;
  return items.filter(
    (i) =>
      i.name.toLowerCase().includes(q) ||
      (i.brand_id != null && brandMap.get(i.brand_id)?.toLowerCase().includes(q)) ||
      i.sku_code.toLowerCase().includes(q) ||
      (i.barcode && i.barcode.toLowerCase().includes(q)),
  );
}

interface Props {
  items: Item[];
  brands: Brand[];
  brandMap: Map<number, string>;
  selectedItem: Item | null;
  onSelect: (id: number) => void;
  /** How many copies of each item are already queued, keyed by item id. */
  queuedCounts: Map<number, number>;
  loading: boolean;
  error: string | null;
}

export function ItemPicker({
  items, brands, brandMap, selectedItem, onSelect, queuedCounts, loading, error,
}: Props) {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  const filtered = useMemo(() => filterItems(items, query, brandMap), [items, query, brandMap]);

  useEffect(() => {
    if (!open) return;
    const handler = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, [open]);

  const selectedLabel = selectedItem
    ? `${formatItemName(selectedItem, brands)}${selectedItem.barcode ? ` · ${selectedItem.barcode}` : ""}`
    : query;

  return (
    <div className="space-y-1.5" ref={rootRef}>
      <label className="text-xs font-medium text-muted-foreground">Item</label>
      <div className="relative">
        <input
          type="search"
          data-shortcut="item-picker"
          className="input w-full"
          placeholder={loading ? "Loading items…" : "Search by name, SKU, or barcode…"}
          value={open ? query : selectedLabel}
          onChange={(e) => { setQuery(e.target.value); setOpen(true); }}
          onFocus={() => { setOpen(true); setQuery(""); }}
          onKeyDown={(e) => {
            if (!open || filtered.length === 0) return;
            const cur = filtered.findIndex((i) => i.id === selectedItem?.id);
            if (e.key === "ArrowDown") {
              e.preventDefault();
              onSelect(filtered[cur < filtered.length - 1 ? cur + 1 : 0].id);
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              onSelect(filtered[cur > 0 ? cur - 1 : filtered.length - 1].id);
            } else if (e.key === "Enter") {
              e.preventDefault();
              if (cur >= 0) { setQuery(""); setOpen(false); }
            } else if (e.key === "Escape") {
              setOpen(false);
            }
          }}
          disabled={loading}
        />
        {open && (
          <Card depth="overlay" className="absolute z-50 mt-1 max-h-60 w-full gap-0 overflow-y-auto rounded-md bg-surface-overlay py-0 shadow-overlay">
            {filtered.length === 0 ? (
              <div className="px-3 py-2 text-sm text-muted-foreground">
                {items.length === 0 ? "No items found" : "No matches"}
              </div>
            ) : (
              filtered.map((i) => {
                const inBatch = queuedCounts.get(i.id) ?? 0;
                return (
                  <Button
                    key={i.id}
                    type="button"
                    variant="ghost"
                    className={`h-auto w-full justify-start rounded-none px-3 py-2 text-left text-sm transition-[color,background-color,border-color,box-shadow] duration-fast ${i.id === selectedItem?.id ? "bg-surface-selected text-foreground" : ""}`}
                    onClick={() => { onSelect(i.id); setQuery(""); setOpen(false); }}
                  >
                    <span>{formatItemName(i, brands)}</span>
                    {inBatch > 0 && (
                      <Badge variant="default" size="sm" className="ml-1.5 text-xs">
                        {inBatch} in batch
                      </Badge>
                    )}
                  </Button>
                );
              })
            )}
          </Card>
        )}
      </div>
      {error && <p className="text-xs text-destructive">{error}</p>}
    </div>
  );
}
