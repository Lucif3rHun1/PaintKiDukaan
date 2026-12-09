import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { Alert, Button, Combobox, Field, InlineDialog, LoadError, Select, Skeleton } from "../../components/ui";
import { VariationPickerDialog } from "../../components/ui/VariationPickerDialog";
import {
  createVariation, getGroup, GROUP_PAGE_SIZE, groupDetailKey, groupListKey, invalidateGroupedInventory, listGroups,
  rateInput, type AxisPair, type GroupDetail, type Variation,
} from "../../domain/items/groupedApi";
import type { Unit } from "../../domain/units/api";
import { extractError } from "../../lib/extractError";
import { takeUiLease } from "../../lib/security/state";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import type { InwardVariationCheckpoint } from "../../lib/security/idleCheckpoint";
import { dimensionsUnits } from "./receiptQuantity";

export const productInputId = "inward-product";
export const groupQuery = (id: number) => ({ queryKey: groupDetailKey(id), queryFn: () => getGroup(id) });

interface Props {
  units: Unit[];
  defaultDimUnitId?: number | null;
  restored?: InwardVariationCheckpoint | null;
  capture: RefObject<(() => InwardVariationCheckpoint) | null>;
  onPick: (group: GroupDetail, variation: Variation) => void;
}

export function InwardProductPicker({ units, onPick, defaultDimUnitId, restored, capture }: Props) {
  const [search, setSearch] = useState("");
  const [groupId, setGroupId] = useState<number | null>(restored?.groupId ?? null);
  const [dialog, setDialog] = useState<"pick" | "create" | null>(restored ? "create" : null);
  const [resume, setResume] = useState(restored);
  const close = () => { setResume(null); setDialog(null); };
  const groups = useInfiniteQuery({
    queryKey: [...groupListKey, "inward"], initialPageParam: 0,
    queryFn: async ({ pageParam }) => {
      const rows = await listGroups(false, pageParam);
      if (!Array.isArray(rows)) throw new Error("Invalid product group response.");
      return rows;
    },
    getNextPageParam: (last, pages) => last.length === GROUP_PAGE_SIZE ? pages.length * GROUP_PAGE_SIZE : undefined,
  });
  const detail = useQuery({ ...groupQuery(groupId ?? 0), enabled: groupId !== null });
  const matches = (groups.data?.pages.flat() ?? []).filter((group) =>
    group.is_active && group.name.toLowerCase().includes(search.trim().toLowerCase()));
  const group = detail.data;
  const variations = group?.variations.filter((variant) => variant.is_active) ?? [];
  const sell = units.find((unit) => unit.id === group?.sell_unit_id);
  const stock = units.find((unit) => unit.id === group?.stock_unit_id);
  const price = (rate: number) => `₹${rateInput(rate)} / ${group?.price_basis === "per_unit" ? sell?.code ?? "piece" : stock?.code ?? "basis unit"}`;

  function pick(variant: Variation) {
    if (!group) return;
    close();
    onPick(group, variant);
  }

  return (
    <div className="space-y-2">
      <Combobox
        id={productInputId} label="Search product group" placeholder="Search product group"
        query={search} onQueryChange={setSearch} options={matches.slice(0, 30)}
        optionKey={(row) => row.id} renderOption={(row) => row.name}
        onPick={(row) => { setGroupId(row.id); setSearch(row.name); setDialog("pick"); }}
      />
      {groups.isPending && <Skeleton aria-label="Loading product groups" className="h-7 w-48" />}
      {groups.isError && <LoadError compact title="Couldn't load product groups" error={groups.error} onRetry={() => void groups.refetch()} />}
      {groups.hasNextPage && <Button type="button" variant="ghost" loading={groups.isFetchingNextPage} onClick={() => void groups.fetchNextPage()}>Load more groups</Button>}
      {groupId != null && detail.isPending && <Skeleton aria-label="Loading variations" className="h-10 w-56" />}
      {detail.isError && <LoadError compact title="Couldn't load variations" error={detail.error} onRetry={() => void detail.refetch()} />}
      {group && (
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-medium">{group.name}</span>
          <Button type="button" size="sm" variant="outline" onClick={() => setDialog("pick")}>Choose variation</Button>
          <Button type="button" size="sm" variant="outline" onClick={() => setDialog("create")}>Create missing variation</Button>
          <VariationPickerDialog
            isOpen={dialog === "pick"} onClose={() => setDialog(null)}
            onSelect={(id) => { const variant = variations.find((row) => row.id === id); if (variant) pick(variant); }}
            mode="inward" groupName={group.name}
            sharedPriceLabel={group.retail_rate_milli != null && variations.some((variant) => variant.rate_source === "group") ? price(group.retail_rate_milli) : undefined}
            variations={variations.map((variant) => ({
              id: variant.id, label: variant.variation_label || variant.name,
              unitLabel: sell?.label ?? variant.sell_unit,
              stockQty: variant.current_qty,
              stockDisplay: `${variant.current_qty} ${stock?.code ?? variant.stock_unit_code}`,
              priceLabel: variant.rate_source !== "group" && variant.catalogue_rate_milli != null ? price(variant.catalogue_rate_milli) : undefined,
            }))}
          />
          {dialog === "create" && <QuickVariation group={group} units={units} defaultDimUnitId={defaultDimUnitId}
            restored={resume} capture={capture} onClose={close} onSaved={pick} />}
        </div>
      )}
    </div>
  );
}

function QuickVariation({ group, units, defaultDimUnitId, onClose, onSaved, restored, capture }: {
  group: GroupDetail;
  units: Unit[];
  defaultDimUnitId?: number | null;
  restored?: InwardVariationCheckpoint | null;
  capture: RefObject<(() => InwardVariationCheckpoint) | null>;
  onClose: () => void;
  onSaved: (variation: Variation) => void;
}) {
  const qc = useQueryClient();
  const lengths = dimensionsUnits(units);
  const sheet = group.price_basis === "sqft" && units.some((unit) => unit.id === group.sell_unit_id && unit.code === "pc");
  const [label, setLabel] = useState(restored?.label ?? "");
  const [axes, setAxes] = useState<AxisPair[]>(restored?.axes ?? []);
  const [length, setLength] = useState(restored?.length ?? "");
  const [width, setWidth] = useState(restored?.width ?? "");
  const [unitId, setUnitId] = useState(restored?.unitId ?? defaultDimUnitId ?? lengths[0]?.id ?? 0);
  const [busy, setBusy] = useState(false);
  const writing = useRef(false);
  const [error, setError] = useState("");
  useLayoutEffect(() => {
    capture.current = () => ({
      groupId: group.id, label, axes, length, width, unitId, interrupted: writing.current || !!restored?.interrupted,
    });
    return () => { capture.current = null; };
  });
  return (
    <InlineDialog open onClose={() => { if (!busy) onClose(); }} title={`New variation · ${group.name}`} description="Creates a SKU without entering catalogue or vendor prices.">
      <form className="space-y-3" onSubmit={async (event) => {
        event.preventDefault();
        if (writing.current || restored?.interrupted) return;
        const live = takeUiLease();
        writing.current = true;
        setBusy(true);
        setError("");
        try {
          const variation = await createVariation(group.id, {
            variation_label: label.trim(), axis_values: axes, quick_create: true,
            ...(sheet && { dimensions: { length: Number(length), width: Number(width), unit_id: unitId } }),
          });
          if (!live()) return;
          qc.setQueryData<GroupDetail>(groupDetailKey(group.id), (current) =>
            current ? { ...current, variations: [...current.variations, variation] } : current);
          void invalidateGroupedInventory(qc);
          onSaved(variation);
        } catch (e) {
          if (live()) setError(extractError(e));
        } finally {
          writing.current = false;
          if (live()) setBusy(false);
        }
      }}>
        <Field label="Variation name" htmlFor="inward-variant-name">
          <input id="inward-variant-name" className="input h-10 w-full px-3" value={label} onChange={(e) => setLabel(e.target.value)} required />
        </Field>
        {group.axes.map((axis) => <Field key={axis.id} label={axis.name} htmlFor={`inward-axis-${axis.id}`}>
          <Select id={`inward-axis-${axis.id}`} placeholder="Choose value"
            options={axis.values.map((value) => ({ value: String(value.id), label: value.value }))}
            value={String(axes.find(([id]) => id === axis.id)?.[1] ?? "")}
            onChange={(e) => setAxes((current) => [...current.filter(([id]) => id !== axis.id), ...(e.target.value ? [[axis.id, Number(e.target.value)] satisfies AxisPair] : [])])} />
        </Field>)}
        {sheet && <div className="grid grid-cols-3 gap-2">
          <Field label="Length" htmlFor="quick-length"><input id="quick-length" type="number" step="any" min="0.000001" required className="input h-10 w-full px-2" value={length} onChange={(e) => setLength(e.target.value)} /></Field>
          <Field label="Width" htmlFor="quick-width"><input id="quick-width" type="number" step="any" min="0.000001" required className="input h-10 w-full px-2" value={width} onChange={(e) => setWidth(e.target.value)} /></Field>
          <Field label="Dimension unit" htmlFor="quick-unit"><Select id="quick-unit" required value={String(unitId)} options={lengths.map((unit) => ({ value: String(unit.id), label: unit.code }))} onChange={(e) => setUnitId(Number(e.target.value))} /></Field>
        </div>}
        {error && <Alert variant="destructive">{error}</Alert>}
        {restored?.interrupted && <InterruptedWriteNotice />}
        <Button type="submit" loading={busy} disabled={!!restored?.interrupted || !label.trim() || sheet && !lengths.some((unit) => unit.id === unitId)}>Create variation</Button>
      </form>
    </InlineDialog>
  );
}
