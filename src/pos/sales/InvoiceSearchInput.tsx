import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Combobox, MoneyStatic } from "../../components/ui";
import { listSalesPaged } from "../api";
import { formatYyyymmdd } from "../../lib/date";
import { useDebounce } from "../../lib/hooks/useDebounce";
import { INLINE_ERROR_META } from "../../lib/query";
import type { Sale } from "../types";

interface Props {
  id: string;
  onPick: (sale: Sale) => void;
}

/** Final-bill search by bill no, customer or phone, over any date; empty shows the latest bills. */
export function InvoiceSearchInput({ id, onPick }: Props) {
  const [query, setQuery] = useState("");
  const typed = query.trim();
  const q = useDebounce(typed, 200);
  const search = useQuery({
    // Under the sales list's key, so every save, return or payment refreshes it too.
    queryKey: ["list", "cmd_list_sales_paged", "bill-search", q],
    queryFn: () =>
      listSalesPaged({ search: q || undefined, limit: 8, offset: 0, filters: { status: "final" }, sort_field: "date", sort_dir: "desc" }),
    meta: INLINE_ERROR_META,
  });

  // Rows that don't match what is typed yet are not pickable.
  const pending = typed !== q || search.isPending;
  const bills = pending ? [] : (search.data?.rows ?? []);

  const status = pending ? (
    <p className="border-t border-border px-3 py-2 text-sm text-muted-foreground">Searching…</p>
  ) : search.isError ? (
    <p className="border-t border-border px-3 py-2 text-sm text-destructive">
      Couldn't search bills ·{" "}
      <button type="button" onClick={() => void search.refetch()} className="underline">
        Retry
      </button>
    </p>
  ) : bills.length === 0 ? (
    <p className="border-t border-border px-3 py-2 text-sm text-muted-foreground">
      {typed ? `No final bills match “${typed}”` : "No final bills yet"}
    </p>
  ) : null;

  return (
    <Combobox
      id={id}
      label="Search bill"
      placeholder="Bill no, customer or phone…"
      query={query}
      onQueryChange={setQuery}
      options={bills}
      optionKey={(s) => s.id}
      renderOption={(s) => (
        <span className="flex items-center justify-between gap-3">
          <span className="min-w-0 truncate">
            <span className="font-mono font-medium text-foreground">{s.no}</span>
            <span className="ml-2 text-muted-foreground">
              {formatYyyymmdd(s.date)} · {s.customer_name ?? "Walk-in"}
            </span>
          </span>
          <MoneyStatic paise={s.total} className="shrink-0" />
        </span>
      )}
      onPick={(s) => {
        setQuery("");
        onPick(s);
      }}
      status={status}
    />
  );
}
