// The bulk-labels item picker: a server search over items, where Enter first
// takes an exact barcode/SKU match (a scan) through lookup_item. Items without
// a barcode are listed but can't be picked.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Badge, Button, Combobox } from "../components/ui";
import { getItem, listItemsPaged, lookupItem } from "../domain/items/api";
import { formatItemName } from "../domain/items/display";
import type { Brand, Item } from "../domain/types";
import { extractError } from "../lib/extractError";
import { toast } from "../lib/feedback/toast";
import { formatQtyNumber } from "../lib/format/qty";
import { useDebounce } from "../lib/hooks/useDebounce";
import { INLINE_ERROR_META } from "../lib/query";

export const ITEM_PICKER_ID = "label-item-picker";

interface Props {
  brands: Brand[];
  onCommit: (item: Item) => void;
  /** How many labels of each item are already queued, keyed by item id. */
  queuedCounts: Map<number, number>;
}

export function ItemPicker({ brands, onCommit, queuedCounts }: Props) {
  const [query, setQuery] = useState("");
  const typed = query.trim();
  const search = useDebounce(typed, 200);
  const results = useQuery({
    queryKey: ["label-picker", search],
    queryFn: () => listItemsPaged({ search, limit: 25, offset: 0 }),
    enabled: search !== "",
    meta: INLINE_ERROR_META,
  });
  const settled = typed !== "" && search === typed;
  const options = settled ? results.data?.rows ?? [] : [];

  const statusLine = (text: string) => <p className="px-3 py-2 text-xs text-muted-foreground">{text}</p>;
  const status = !typed ? null
    : results.error && settled ? (
      <div className="flex items-center justify-between gap-2 px-3 py-2 text-xs text-destructive">
        <span>Couldn't search items: {extractError(results.error)}</span>
        <Button type="button" size="xs" variant="outline" onClick={() => void results.refetch()}>Retry</Button>
      </div>
    )
    : !settled || results.isFetching ? statusLine("Searching…")
    : options.length === 0 ? statusLine("No items found")
    : null;

  return (
    <Combobox<Item>
      id={ITEM_PICKER_ID}
      label="Item"
      placeholder="Scan or search name, SKU or barcode…"
      query={query}
      onQueryChange={setQuery}
      options={options}
      optionKey={(i) => i.id}
      isOptionDisabled={(i) => !i.barcode}
      resolveExact={async (code) => {
        const hit = await lookupItem(code);
        const item = hit ? await getItem(hit.id) : null;
        // Returned anyway, so the disabled match blocks picking some other row.
        if (item && !item.barcode) toast.warning(`${item.sku_code} has no barcode — generate one from the item first.`);
        return item;
      }}
      onPick={(i) => {
        setQuery("");
        onCommit(i);
      }}
      status={status}
      renderOption={(i) => {
        const inBatch = queuedCounts.get(i.id) ?? 0;
        return (
          <div className="flex items-center justify-between gap-3">
            <span className="min-w-0 truncate">
              {formatItemName(i, brands)}
              <span className="text-muted-foreground"> · {i.sku_code} · </span>
              <span className="font-mono text-xs text-muted-foreground">{i.barcode ?? "no barcode"}</span>
            </span>
            <span className="flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
              {inBatch > 0 && <Badge variant="default" size="sm">{inBatch} in batch</Badge>}
              {formatQtyNumber(i.current_qty)} in stock
            </span>
          </div>
        );
      }}
    />
  );
}
