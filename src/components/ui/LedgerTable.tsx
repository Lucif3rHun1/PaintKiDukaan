import { useMemo, type ReactNode } from "react";

import { DataList, type ColumnDef } from "./DataList";
import { Money } from "./Money";
import { formatYyyymmdd } from "../../lib/date";
import { setHash } from "../../lib/navigate";

export interface LedgerEntry {
  key: string;
  /** Local YYYY-MM-DD. */
  date: string;
  type: string;
  ref: string | null;
  /** The record's page (`recordHref`), or null when it has none. */
  href: string | null;
  particulars: string | null;
  mode: string | null;
  debit: number;
  credit: number;
  /** Running balance after this row. */
  balance: number;
  /** Who recorded it (payments); shown in the Particulars tooltip. */
  recordedBy?: string | null;
}

export interface LedgerData {
  /** Balance brought forward into the period. */
  opening: number;
  closing: number;
  entries: LedgerEntry[];
}

export interface LedgerTableProps {
  /** Undefined while loading or when the first load failed. */
  ledger: LedgerData | undefined;
  loading: boolean;
  error: Error | null;
  onRetry: () => void;
  debitLabel: string;
  creditLabel: string;
  balance: "receivable" | "payable";
  /** Shown under the Opening row when the period has no entries. */
  empty: ReactNode;
  caption: string;
}

type Row = LedgerEntry & { total?: boolean };

/** A record reference link inside a ledger row. */
export const recordLinkClass =
  "rounded font-mono tabular-nums text-foreground underline-offset-2 hover:underline focus-visible:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring whitespace-nowrap";

/** Opening b/f, the period's records with a running balance, then Closing. No
 *  search or type filter: hiding rows would break the running balance. */
export function LedgerTable({ ledger, loading, error, onRetry, debitLabel, creditLabel, balance, empty, caption }: LedgerTableProps) {
  const rows = useMemo<Row[]>(() => {
    if (!ledger) return [];
    const edge = (key: string, particulars: string, value: number): Row => ({
      key, date: "", type: "", ref: null, href: null, particulars, mode: null, debit: 0, credit: 0, balance: value, total: true,
    });
    return [
      edge("opening", "Opening balance b/f", ledger.opening),
      ...ledger.entries,
      edge("closing", "Closing balance", ledger.closing),
    ];
  }, [ledger]);

  const columns = useMemo<ColumnDef<Row>[]>(() => {
    const amount = (paise: number) => (paise ? <Money paise={paise} /> : null);
    return [
      { id: "date", header: "Date", width: "6.5rem", cell: (r) => (r.date ? formatYyyymmdd(r.date) : null) },
      { id: "type", header: "Type", width: "5.5rem", cell: (r) => r.type },
      {
        id: "ref",
        header: "Ref",
        width: "7.5rem",
        cell: (r) =>
          r.href ? (
            <a href={r.href} onClick={(e) => e.stopPropagation()} className={recordLinkClass}>
              {r.ref}
            </a>
          ) : (
            <span className="font-mono tabular-nums text-muted-foreground">{r.ref}</span>
          ),
      },
      {
        id: "particulars",
        header: "Particulars",
        flex: true,
        minWidth: "10rem",
        cell: (r) => (
          <span className={r.total ? "font-medium text-foreground" : "truncate text-muted-foreground"} title={[r.particulars, r.recordedBy ? `Recorded by ${r.recordedBy}` : null].filter(Boolean).join(" · ") || undefined}>
            {r.particulars}
          </span>
        ),
      },
      { id: "mode", header: "Mode", width: "6.5rem", cell: (r) => <span className="truncate">{r.mode}</span> },
      { id: "debit", header: debitLabel, width: "7.5rem", align: "right", cell: (r) => amount(r.debit) },
      { id: "credit", header: creditLabel, width: "7.5rem", align: "right", cell: (r) => amount(r.credit) },
      {
        id: "balance",
        header: "Balance",
        width: "8rem",
        align: "right",
        cell: (r) => <Money paise={r.balance} balance={balance} className={r.total ? "font-semibold" : undefined} />,
      },
    ];
  }, [debitLabel, creditLabel, balance]);

  return (
    <DataList<Row>
      source={{ data: rows, loading, error, refetch: onRetry }}
      columns={columns}
      keyExtractor={(r) => r.key}
      caption={caption}
      onRowClick={(r) => {
        if (r.href) setHash(r.href);
      }}
      rowClassName={(r) => (r.total ? "cursor-default bg-muted/40" : r.href ? "" : "cursor-default")}
      footer={ledger && ledger.entries.length === 0 ? empty : null}
      fill
    />
  );
}

const rupees = (paise: number) => (paise / 100).toFixed(2);

/** The rows on screen (Opening b/f, entries, Closing) in rupees for Export. */
export function ledgerExportRows(l: LedgerData): string[][] {
  return [
    ["", "", "", "Opening balance b/f", "", "", "", rupees(l.opening)],
    ...l.entries.map((e) => [e.date, e.type, e.ref ?? "", e.particulars ?? "", e.mode ?? "", rupees(e.debit), rupees(e.credit), rupees(e.balance)]),
    ["", "", "", "Closing balance", "", "", "", rupees(l.closing)],
  ];
}
