import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { UserPlus, Users } from "lucide-react";
import { Badge, Combobox } from "../../components/ui";
import { listCustomers } from "../../domain/customers/api";
import { toTitleCase } from "../../lib/format/titleCase";
import { useDebounce } from "../../lib/hooks/useDebounce";
import { INLINE_ERROR_META } from "../../lib/query";
import type { Customer } from "../../domain/types";

type Option = { kind: "walk-in" } | { kind: "customer"; customer: Customer } | { kind: "new" };

interface Props {
  /** Input id; F3 focuses it. */
  id: string;
  onPick: (customer: Customer) => void;
  onWalkIn: () => void;
  onCreate: () => void;
}

/** Customer search for the counter: Walk-in first, matches, then "New customer". */
export function CustomerPicker({ id, onPick, onWalkIn, onCreate }: Props) {
  const [query, setQuery] = useState("");
  const typed = query.trim().toLowerCase();
  const q = useDebounce(typed, 200);
  const search = useQuery({
    queryKey: ["customer-search", q],
    queryFn: () => listCustomers(q, false),
    enabled: q !== "",
    meta: INLINE_ERROR_META,
  });

  // Until the rows match what is typed, nothing is pickable: a fast Enter
  // would otherwise pick Walk-in or "New customer" from a stale list.
  const pending = typed !== q || (q !== "" && search.isPending);
  const matches = q ? (search.data ?? []) : [];
  const options: Option[] = pending
    ? []
    : [
        ...(q ? [] : [{ kind: "walk-in" } as const]),
        ...matches.map((customer) => ({ kind: "customer", customer }) as const),
        { kind: "new" },
      ];

  const status = !typed ? null : pending ? (
    <p className="border-t border-border px-3 py-2 text-sm text-muted-foreground">Searching…</p>
  ) : search.isError ? (
    <p className="border-t border-border px-3 py-2 text-sm text-destructive">
      Couldn't search customers ·{" "}
      <button type="button" onClick={() => void search.refetch()} className="underline">
        Retry
      </button>
    </p>
  ) : matches.length === 0 ? (
    <p className="border-t border-border px-3 py-2 text-sm text-muted-foreground">No customers match “{query.trim()}”</p>
  ) : null;

  return (
    <Combobox
      id={id}
      label="Search customer"
      placeholder="Search name or phone…"
      query={query}
      onQueryChange={setQuery}
      options={options}
      optionKey={(o) => (o.kind === "customer" ? o.customer.id : o.kind)}
      renderOption={renderOption}
      onPick={(o) => {
        setQuery("");
        if (o.kind === "walk-in") onWalkIn();
        else if (o.kind === "new") onCreate();
        else onPick(o.customer);
      }}
      status={status}
    />
  );
}

function renderOption(o: Option) {
  if (o.kind === "walk-in") {
    return (
      <span className="flex items-center gap-2">
        <Users className="size-4 text-muted-foreground" aria-hidden="true" />
        <span className="font-medium text-foreground">Walk-in</span>
        <span className="text-xs text-muted-foreground">no customer</span>
      </span>
    );
  }
  if (o.kind === "new") {
    return (
      <span className="flex items-center gap-2 font-medium text-primary">
        <UserPlus className="size-4" aria-hidden="true" />
        New customer
      </span>
    );
  }
  const c = o.customer;
  return (
    <span className="flex items-center justify-between gap-2">
      <span className="min-w-0 truncate">
        <span className="font-medium text-foreground">{toTitleCase(c.name)}</span>
        {c.phone ? <span className="ml-2 font-mono text-xs text-muted-foreground">{c.phone}</span> : null}
        {c.type_name ? <span className="ml-2 text-xs text-muted-foreground">{c.type_name}</span> : null}
      </span>
      <span className="flex shrink-0 gap-1">
        {!c.is_active ? <Badge variant="danger" size="sm">Inactive</Badge> : null}
        {c.is_flagged ? <Badge variant="warning" size="sm">Flagged</Badge> : null}
      </span>
    </span>
  );
}
