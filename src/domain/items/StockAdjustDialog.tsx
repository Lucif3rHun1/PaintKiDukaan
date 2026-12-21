/**
 * Stock adjustment (owner). Add, remove, or set the counted quantity at one
 * location; every mode posts a signed adjustment through cmd_adjust_stock.
 * Keyboard: F9 / Ctrl+S save, Esc cancels.
 */
import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button, Field, InlineDialog, LoadError, Radio, Select } from "../../components/ui";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { formatQty } from "../../lib/format/qty";
import { useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { useDialogWrite } from "../../lib/useWriteIntent";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { seedLabels } from "../../barcodes/seed";
import { listLocations } from "../locations/api";
import { adjustStock, itemLedgerQuery } from "./api";
import { hasGroupedProjection, invalidateGroupedInventory } from "./groupedApi";
import type { Item } from "../types";

type AdjustMode = "add" | "remove" | "set";

const MODES: { id: AdjustMode; label: string }[] = [
  { id: "add", label: "Add" },
  { id: "remove", label: "Remove" },
  { id: "set", label: "Set counted qty" },
];

const REASONS = ["Physical count", "Damaged", "Expired", "Found", "Opening stock", "Tint/sample use", "Other"];

/** The signed change to post: a counted qty becomes the difference from what is on hand here.
 *  Not rounded: here + (qty − here) then lands exactly on qty, so a count of 0 leaves 0. */
export function adjustDelta(mode: AdjustMode, qty: number, here: number): number {
  if (mode === "add") return qty;
  if (mode === "remove") return -qty;
  return qty - here;
}

export function StockAdjustDialog({ item, onClose }: { item: Item | null; onClose: () => void }) {
  const write = useDialogWrite();
  return (
    <InlineDialog open={item !== null} onClose={onClose} dismissible={!write.busy} title="Adjust stock" description={item?.name} size="sm">
      {item ? <AdjustForm key={item.id} item={item} onDone={onClose} write={write} /> : null}
    </InlineDialog>
  );
}

function AdjustForm({ item, onDone, write }: { item: Item; onDone: () => void; write: ReturnType<typeof useDialogWrite> }) {
  const qc = useQueryClient();
  const formRef = useRef<HTMLFormElement>(null);
  const reasonRef = useRef<HTMLSelectElement>(null);
  const variation = hasGroupedProjection(item) ? item : null;
  const unit = variation?.stock_unit_code ?? (item.sell_unit || "pcs");
  const ledgerQ = useQuery(itemLedgerQuery(item.id, null));
  const locationsQ = useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false) });
  const locations = locationsQ.data ?? [];
  const [locationId, setLocationId] = useState<number>(item.primary_location_id ?? 0);
  // An archived primary location isn't offered; fall back to the first active one.
  const locId = locations.some((l) => l.id === locationId) ? locationId : (locations[0]?.id ?? 0);
  const [mode, setMode] = useState<AdjustMode>("add");
  const [qtyText, setQtyText] = useState("");
  const [reason, setReason] = useState("");
  const [note, setNote] = useState("");
  const [qtyError, setQtyError] = useState<string | null>(null);
  const [reasonError, setReasonError] = useState<string | null>(null);
  const intent = useClaimedWrite(() => invalidateGroupedInventory(qc));
  const { busy } = write;

  const balances = ledgerQ.data?.balances;
  const here = balances?.find((b) => b.location_id === locId)?.qty ?? 0;
  const total = balances?.reduce((sum, b) => sum + b.qty, 0) ?? 0;
  const locName = locations.find((l) => l.id === locId)?.name ?? "";
  const qty = Number(qtyText);
  const delta = qtyText.trim() === "" || !Number.isFinite(qty) ? null : adjustDelta(mode, qty, here);
  const shown = delta === null ? 0 : Number(delta.toFixed(3));
  const printCount = Math.floor(shown / (variation?.measure ?? 1));

  function check(): boolean {
    let q: string | null = null;
    if (delta === null || qty < 0 || (mode !== "set" && qty === 0)) q = "Enter a quantity";
    else if (mode === "set" && shown === 0) q = "Matches the stock here — nothing to change";
    else if (mode === "remove" && qty > here) q = `Only ${formatQty(here, unit)} here`;
    setQtyError(q);
    setReasonError(reason ? null : "Pick a reason");
    return q === null && reason !== "";
  }

  function save(printLabels: boolean) {
    if (busy || !balances || !locId || !check() || delta === null) return;
    void write.submit(async (live) => {
      const result = await intent.run("cmd_adjust_stock", item.id, {
        itemId: item.id,
        qty: delta,
        locationId: locId,
        notes: note.trim() ? `${reason}: ${note.trim()}` : reason,
      }, adjustStock);
      if (!result || !live()) return;
      const { new_qty } = result.value;
      toast.success(`${item.name} ${formatQty(total, unit)} → ${formatQty(new_qty, unit)} (${reason})`);
      void invalidateGroupedInventory(qc);
      onDone();
      if (printLabels) {
        await seedLabels([{ item_id: item.id, qty: printCount }], `Item ${item.sku_code ?? item.name}`, live);
      }
    }, (err) => setQtyError(extractError(err)));
  }

  const submit = () => formRef.current?.requestSubmit();
  useShortcut({ key: "F9", scope: "global", allowInInputs: true, description: "Save adjustment", onMatch: submit });
  useGlobalShortcuts({ onSave: submit });

  if (ledgerQ.error) {
    return <LoadError compact error={ledgerQ.error} title="Couldn't load stock" onRetry={() => void ledgerQ.refetch()} />;
  }

  return (
    <form
      ref={formRef}
      className="space-y-3"
      onSubmit={(e) => {
        e.preventDefault();
        void save(false);
      }}
    >
      {intent.dialog}
      <fieldset disabled={busy} className="min-w-0 space-y-3">
        <Field
          label="Location"
          error={locationsQ.error ? "Couldn't load locations. Close and reopen to retry." : undefined}
          hint={balances ? `Here ${formatQty(here, unit)} · Total ${formatQty(total, unit)}` : "Loading stock…"}
        >
          <Select
            value={String(locId)}
            onChange={(e) => setLocationId(Number(e.target.value))}
            options={locations.map((l) => ({ value: String(l.id), label: l.name }))}
            size="md"
          />
        </Field>
        <div className="flex gap-4" role="radiogroup" aria-label="Adjustment">
          {MODES.map((m) => (
            <Radio key={m.id} name="adjust-mode" label={m.label} checked={mode === m.id} onChange={() => setMode(m.id)} />
          ))}
        </div>
        <Field label={mode === "set" ? "Counted qty" : "Qty"} required error={qtyError ?? undefined} hint={unit}>
          <input
            autoFocus
            data-autofocus
            type="number"
            min="0"
            step="any"
            value={qtyText}
            onChange={(e) => {
              setQtyText(e.target.value);
              setQtyError(null);
            }}
            onKeyDown={(e) => {
              // Enter moves on to Reason; Enter there saves.
              if (e.key === "Enter") {
                e.preventDefault();
                reasonRef.current?.focus();
              }
            }}
            autoComplete="off"
            className="input"
          />
        </Field>
        {delta !== null && shown !== 0 && balances ? (
          <p className="text-sm text-muted-foreground" aria-live="polite">
            → change {delta > 0 ? "+" : "−"}
            {formatQty(Math.abs(delta), unit)}, new {formatQty(here + delta, unit)} at {locName}
          </p>
        ) : null}
        <Field label="Reason" required error={reasonError ?? undefined}>
          <Select
            ref={reasonRef}
            value={reason}
            onChange={(e) => {
              setReason(e.target.value);
              setReasonError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                submit();
              }
            }}
            options={[{ value: "", label: "Select a reason…" }, ...REASONS.map((r) => ({ value: r, label: r }))]}
            size="md"
          />
        </Field>
        <Field label="Note">
          <input value={note} onChange={(e) => setNote(e.target.value)} autoComplete="off" className="input" />
        </Field>
      </fieldset>
      <div className="flex justify-end gap-2 pt-2">
        <Button type="button" variant="secondary" onClick={onDone} disabled={busy}>
          Cancel
        </Button>
        {printCount > 0 ? (
          <Button type="button" variant="secondary" onClick={() => void save(true)} disabled={busy}>
            Save &amp; print {printCount} labels
          </Button>
        ) : null}
        <Button type="submit" loading={busy} disabled={busy || !balances || !locId} shortcut="F9">
          Save
        </Button>
      </div>
    </form>
  );
}
