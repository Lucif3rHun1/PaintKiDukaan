/**
 * ItemForm — create or edit a single item. Owner/stocker only; the retail,
 * promo and cost prices are the owner's. Used by the #/items/new and
 * #/items/:id/edit routes (ItemFormPage) and by the "New item" dialogs of the
 * sale and inward counters.
 * Keyboard: F9 / Ctrl+S save, Esc cancels.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { PackageX, Printer } from "lucide-react";
import {
  Alert,
  Button,
  EmptyState,
  Field,
  LoadError,
  Money,
  MoneyInput,
  PageHeader,
  Section,
  Select,
  Skeleton,
} from "../../components/ui";
import { toast } from "../../lib/feedback/toast";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { useFormShortcuts } from "../../lib/shortcuts/useFormShortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { adjustStock, createItem, getItem, listBrands, listItems, updateItem, previewNextBarcode } from "./api";
import { listLocations, listSubLocations } from "../locations/api";
import { listCategories } from "../categories/api";
import { formatItemName } from "./display";
import { seedLabels } from "../../barcodes/seed";
import { takeUiLease, useSecurity, type Role } from "../../lib/security/state";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { useIdleEditor, type IdleEditorSlot } from "../../lib/security/idleEditor";
import type { ItemMoneyField } from "../../lib/security/idleCheckpoint";
import { useRawMoney } from "../../lib/security/useIdleCheckpoint";
import { definitiveRejection } from "../../lib/useWriteIntent";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { BarcodeThumb } from "../../components/ui/BarcodeThumb";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { hasGroupedProjection, invalidateGroupedInventory } from "./groupedApi";
import type { Brand, Category, Item, SaleUnit, NewItem, Location, SubLocation } from "../types";
import { listSaleUnits } from "../units/api";
import { invalidateUnitViews } from "../../lib/query/invalidateList";
import { extractError } from "../../lib/extractError";
import { setNavGuardActions, useDirtyForm } from "../../pos/hooks";
import { getPref, setPref } from "../../lib/storage";

interface Props {
  initial?: Item;
  /** `openingError` is set when the item saved but its opening stock did not. */
  onSaved: (item: Item, openingError?: string) => void;
  onCancel: () => void;
  onDirty?: () => void;
  idle?: IdleEditorSlot<"item">;
}

type SourceList = "locations" | "brands" | "categories" | "saleUnits";

export function ItemForm({ initial, onSaved, onCancel, onDirty, idle }: Props) {
  const mode = initial ? "edit" : "create";
  const role = useSecurity((s) => s.session.user?.role ?? "stocker");
  const isOwner = role === "owner";
  const editor = useIdleEditor("item", initial ? routes.editItem(initial.id) : routes.newItem, idle, onDirty);
  const { memory, write } = editor;
  const prices = isOwner ? memory?.prices : undefined;
  const raw = useRawMoney<ItemMoneyField>(prices?.raw);
  const formRef = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(memory?.name ?? initial?.name ?? "");
  const [brandId, setBrandId] = useState<number | null>(() =>
    memory ? memory.brandId : initial?.brand_id ?? getPref<number | null>("itemForm:lastBrand", null),
  );
  const [brands, setBrands] = useState<Brand[]>([]);
  const [category, setCategory] = useState(() => memory?.category ?? initial?.category ?? getPref("itemForm:lastCategory", ""));
  const [categories, setCategories] = useState<Category[]>([]);
  const [sellUnitId, setSellUnitId] = useState<number | null>(memory ? memory.sellUnitId : initial?.sell_unit_id ?? null);
  const [sellUnitCode, setSellUnitCode] = useState(() => memory?.sellUnitCode ?? initial?.sell_unit ?? getPref("itemForm:lastSaleUnit", "pcs"));
  const queryClient = useQueryClient();
  const opening = useClaimedWrite(() => invalidateGroupedInventory(queryClient));
  const saleUnitsQ = useQuery({ queryKey: ["sale-units"], queryFn: () => listSaleUnits() });
  const saleUnits: SaleUnit[] = saleUnitsQ.data ?? [];
  const [unitsPerPack, setUnitsPerPack] = useState(memory?.unitsPerPack ?? initial?.units_per_pack?.toString() ?? "");
  const [retailPricePaise, setRetailPricePaise] = useState(prices?.retail ?? initial?.retail_price_paise ?? 0);
  const [costPaise, setCostPaise] = useState(prices?.cost ?? initial?.cost_paise ?? 0);
  const [promoPricePaise, setPromoPricePaise] = useState<number | null>(prices ? prices.promo : initial?.promo_price_paise ?? null);
  const [primaryLocationId, setPrimaryLocationId] = useState(() =>
    memory?.primaryLocationId ?? initial?.primary_location_id ?? getPref("itemForm:lastLocation", 0),
  );
  const [subLocationId, setSubLocationId] = useState<number | null>(memory ? memory.subLocationId : initial?.sub_location_id ?? null);
  const [subLocations, setSubLocations] = useState<SubLocation[]>([]);
  const [position, setPosition] = useState(memory?.position ?? initial?.position ?? "");
  const [labelLine1, setLabelLine1] = useState(memory?.labelLine1 ?? initial?.label_line1 ?? "");
  const [labelLine2, setLabelLine2] = useState(memory?.labelLine2 ?? initial?.label_line2 ?? "");
  const [minStock, setMinStock] = useState(memory?.minStock ?? initial?.min_stock?.toString() ?? "1");
  const [locations, setLocations] = useState<Location[]>([]);
  const [listFailed, setLoadFailed] = useState<Partial<Record<SourceList, boolean>>>({});
  const loadFailed: Partial<Record<SourceList, boolean>> = saleUnitsQ.isError ? { ...listFailed, saleUnits: true } : listFailed;

  useEffect(() => {
    if (sellUnitId === null && sellUnitCode && sellUnitCode !== memory?.sellUnitCode) {
      const match = saleUnitsQ.data?.find((su) => su.code === sellUnitCode);
      if (match) setSellUnitId(match.id);
    }
  }, [saleUnitsQ.data, sellUnitId, sellUnitCode, memory]);
  const [error, setError] = useState<string | null>(null);
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [predictedBarcode, setPredictedBarcode] = useState<string>(initial?.barcode ?? "");
  const [barcodeLoading, setBarcodeLoading] = useState(false);
  const [nameSuggestions, setNameSuggestions] = useState<Item[]>([]);
  const nameDebounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const [openingStock, setOpeningStock] = useState(memory?.openingStock ?? "0");

  useLayoutEffect(() => editor.commit(() => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!editor.dirty.current && !interruptedWrite && Object.keys(raw.current.current).length === 0) return null;
    return {
      name, brandId, category, sellUnitId, sellUnitCode, unitsPerPack, primaryLocationId, subLocationId,
      position, labelLine1, labelLine2, minStock, openingStock, interruptedWrite,
      prices: isOwner ? { retail: retailPricePaise, cost: costPaise, promo: promoPricePaise, raw: raw.current.current } : undefined,
    };
  }));

  function loadLists() {
    const lease = takeUiLease();
    const live = () => lease() && formRef.current !== null;
    // Independent catalogue fetches run in parallel; allSettled isolates
    // failures so one bad query doesn't blank the other dropdowns.
    const lists: SourceList[] = ["locations", "brands", "categories"];
    void saleUnitsQ.refetch();
    Promise.allSettled([
      listLocations(false).then((locs) => {
        if (!live()) return;
        setLocations(locs);
        if (!memory && locs.length > 0) {
          setPrimaryLocationId((id) => id === 0 ? locs[0].id : id);
        }
      }),
      listBrands().then((b) => { if (live()) setBrands(b); }),
      listCategories().then((c) => { if (live()) setCategories(c); }),
    ]).then((results) => {
      if (!live()) return;
      const failed: Partial<Record<SourceList, boolean>> = {};
      results.forEach((r, i) => {
        if (r.status === "rejected") {
          console.error(`[ItemForm] failed to load ${lists[i]}`, r.reason);
          failed[lists[i]] = true;
        }
      });
      setLoadFailed(failed);
    });
  }
  // Mount-only: the initial values seed the defaults once.
  useEffect(loadLists, []);

  useEffect(() => {
    const live = takeUiLease();
    let cancelled = false;
    if (primaryLocationId > 0) {
      listSubLocations(primaryLocationId)
        .then((d) => { if (!cancelled && live()) setSubLocations(d ?? []); })
        .catch((e) => {
          if (cancelled || !live()) return;
          console.error("[ItemForm] failed to load sub-locations", e);
          setSubLocations([]);
        });
    } else {
      setSubLocations([]);
    }
    return () => { cancelled = true; };
  }, [primaryLocationId]);

  // Predict barcode when brand or name changes (create mode only).
  useEffect(() => {
    if (mode !== "create" || !name.trim()) {
      setBarcodeLoading(false);
      return;
    }
    const live = takeUiLease();
    let cancelled = false;
    setBarcodeLoading(true);
    previewNextBarcode(brandId, name.trim())
      .then((bc) => { if (!cancelled && live()) setPredictedBarcode(bc); })
      .catch((e) => {
        if (cancelled || !live()) return;
        console.error("[ItemForm] failed to predict barcode", e);
        setPredictedBarcode("");
      })
      .finally(() => { if (!cancelled && live()) setBarcodeLoading(false); });
    return () => { cancelled = true; };
  }, [brandId, name, mode]);

  useEffect(() => {
    if (mode !== "create" || !name.trim() || name.trim().length < 2) {
      setNameSuggestions([]);
      return;
    }
    const live = takeUiLease();
    let cancelled = false;
    clearTimeout(nameDebounceRef.current);
    nameDebounceRef.current = setTimeout(() => {
      if (!live()) return;
      listItems({ query: name.trim(), limit: 5 })
        .then((items) => { if (!cancelled && live()) setNameSuggestions(items); })
        .catch(() => { if (!cancelled && live()) setNameSuggestions([]); });
    }, 300);
    return () => {
      cancelled = true;
      clearTimeout(nameDebounceRef.current);
    };
  }, [name, mode]);

  function validate(): boolean {
    const e: Record<string, string> = {};
    if (!name.trim()) e.name = "Required";
    if (primaryLocationId <= 0) e.primary_location_id = "Pick a location";
    if (retailPricePaise < 0) e.retail_price_paise = "Cannot be negative";
    if (costPaise < 0) e.cost_paise = "Cannot be negative";
    if (minStock !== "" && isNaN(Number(minStock))) e.min_stock = "Must be a number";
    else if (Number(minStock) < 0) e.min_stock = "Cannot be negative";
    if (unitsPerPack !== "" && !(Number(unitsPerPack) > 0)) e.units_per_pack = "Must be more than 0";
    setFieldErrors(e);
    return Object.keys(e).length === 0;
  }

  async function save(print = false) {
    if (busy || write.blocked) return;
    setError(null);
    // A rejected price was never written through: saving it would write the
    // previous price instead of the one on screen.
    if (hasRejectedMoneyEdit(formRef.current) || !validate()) return;
    const attempt = write.begin();
    if (!attempt) return;
    const live = () => attempt.live() && formRef.current !== null;
    setNameSuggestions([]);
    setBusy(true);
    try {
      const base = {
        name: name.trim(),
        brand_id: brandId,
        category: category || null,
        sell_unit: sellUnitCode,
        sell_unit_id: sellUnitId,
        units_per_pack: unitsPerPack === "" ? undefined : Number(unitsPerPack),
        // Prices are the owner's (the backend enforces it). A stocker's new item
        // is saved unpriced; an edit leaves the prices alone.
        retail_price_paise: isOwner ? retailPricePaise : initial ? undefined : 0,
        cost_paise: isOwner ? costPaise : initial ? undefined : 0,
        promo_price_paise: isOwner ? promoPricePaise : undefined,
        label_line1: labelLine1.trim() || null,
        label_line2: labelLine2.trim() || null,
        primary_location_id: primaryLocationId,
        sub_location_id: subLocationId,
        position: position.trim() || null,
        min_stock: Number(minStock),
      };
      let item: Item;
      let openingError: string | undefined;
      if (!initial) {
        item = await createItem({ ...base, barcode: null } as NewItem);
        if (!live()) return;
        setPref("itemForm:lastBrand", brandId);
        setPref("itemForm:lastCategory", category);
        setPref("itemForm:lastSaleUnit", sellUnitCode);
        setPref("itemForm:lastLocation", primaryLocationId);
        const openingQty = Number(openingStock) || 0;
        if (openingQty > 0 && item.primary_location_id) {
          try {
            const result = await opening.run("cmd_adjust_stock", item.id, {
              itemId: item.id,
              qty: openingQty,
              locationId: item.primary_location_id,
              notes: "Opening stock",
            }, adjustStock);
            if (!result) openingError = "not confirmed. Check stock before retrying.";
          } catch (err) {
            openingError = definitiveRejection(err)
              ? `not recorded: ${extractError(err)}`
              : "not confirmed. Check stock before retrying.";
          }
        }
      } else {
        item = await updateItem(initial.id, base);
      }
      if (!live()) return;
      if (openingError) toast.warning(`Item saved, opening stock ${openingError}`);
      else toast.success(`${initial ? "Updated" : "Added"} ${item.name}`);
      editor.dirty.current = false;
      onSaved(item, openingError);
      if (print && !openingError && attempt.live()) {
        await seedLabels([{ item_id: item.id, qty: labelCount }], `Item ${item.sku_code ?? item.name}`, attempt.live);
      }
    } catch (err) {
      if (live()) setError(extractError(err));
    } finally {
      attempt.finish();
      if (live()) {
        setBusy(false);
        void invalidateUnitViews(queryClient);
      }
    }
  }

  const labelCount = Math.floor(Number(openingStock) || 0);

  // The native <form onSubmit> handles Enter; F9 / Ctrl+S / Esc come from here.
  // The price fields write through on blur only: commit the pending one first.
  const requestSave = () => {
    if (write.active.current || write.blocked) return;
    commitPendingMoneyEdit(formRef.current);
    formRef.current?.requestSubmit();
  };
  useFormShortcuts({
    onSubmit: requestSave,
    onCancel: () => { if (!write.active.current) onCancel(); },
    submitOnEnter: false,
  });
  useGlobalShortcuts({ onSave: requestSave });

  const displayBarcode = mode === "edit" ? (initial?.barcode ?? "") : predictedBarcode;
  const loadMessage = (list: SourceList, what: string) =>
    loadFailed[list] ? `Couldn't load ${what}.` : undefined;
  const activeCategories = categories.filter((c) => c.is_active);
  const activeSaleUnits = saleUnits.filter((u) => u.is_active);

  return (
    <form
      ref={formRef}
      onChange={editor.markDirty}
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      className="w-full space-y-6"
    >
      {Object.keys(loadFailed).length > 0 ? (
        <LoadError compact error="A list failed to load" title="Some lists didn't load" onRetry={loadLists} />
      ) : null}
      {/* Two columns when there is room (the page), one in the narrow dialogs. */}
      <fieldset disabled={busy} className="min-w-0">
        <div className="grid grid-cols-[repeat(auto-fit,minmax(min(26rem,100%),1fr))] items-start gap-4">
          <div className="space-y-4">
            {/* Identity */}
            <Section title="Identity" className="rounded-md border border-border bg-muted/40 p-4">
              <Field label="Brand" error={loadMessage("brands", "brands")}>
                <Select
                  value={String(brandId ?? 0)}
                  onChange={(e) =>
                    setBrandId(e.target.value === "0" ? null : Number(e.target.value))
                  }
                  options={[
                    { value: "0", label: "— None —" },
                    ...brands.map((b) => ({
                      value: String(b.id),
                      label: `${b.name} (${b.prefix})`,
                    })),
                  ]}
                  size="md"
                />
              </Field>
              <Field label="Name" required error={fieldErrors.name}>
                <input
                  autoFocus
                  data-autofocus
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  className="input"
                />
                {nameSuggestions.length > 0 && (
                  <ul className="mt-1 space-y-1 text-xs text-muted-foreground" aria-label="Similar items">
                    {nameSuggestions.map((item) => (
                      <li key={item.id} className="flex items-center gap-2">
                        <span>Already exists:</span>
                        <span className="truncate font-medium text-foreground">{formatItemName(item, brands)}</span>
                        <Money paise={item.retail_price_paise} className="shrink-0" />
                        <a href={routes.item(item.id)} className="shrink-0 font-medium text-primary hover:underline">
                          Open
                        </a>
                      </li>
                    ))}
                  </ul>
                )}
              </Field>
              <Field label="Category" error={loadMessage("categories", "categories")}>
                <Select
                  value={category}
                  onChange={(e) => setCategory(e.target.value)}
                  options={[
                    { value: "", label: "— None —" },
                    ...activeCategories.map((c) => ({ value: c.name, label: c.name })),
                  ]}
                  size="md"
                />
                {!loadFailed.categories && activeCategories.length === 0 ? (
                  <span className="mt-1 block text-xs text-warning">
                    No categories configured — add categories in Settings.
                  </span>
                ) : null}
              </Field>
            </Section>

            {/* Barcode & label */}
            <Section title="Barcode & label" className="rounded-md border border-border bg-muted/40 p-4">
              <div className="flex items-end gap-4">
                <div className="flex-1">
                  <Field
                    label="Barcode"
                    hint={mode === "create" ? "Auto-generated on save" : "Assigned on creation — cannot be changed"}
                  >
                    <input
                      value={displayBarcode}
                      readOnly
                      placeholder={barcodeLoading ? "Loading…" : "Will be auto-generated"}
                      autoComplete="off"
                      className="input cursor-not-allowed font-mono text-muted-foreground"
                    />
                  </Field>
                </div>
                <div className="flex-shrink-0 pb-5">
                  <BarcodeThumb value={displayBarcode} containerWidth={140} containerHeight={48} />
                </div>
              </div>
              <div className="grid grid-cols-2 gap-4">
                <Field label="Label line 1" hint="Blank prints the shop name">
                  <input value={labelLine1} onChange={(e) => setLabelLine1(e.target.value)} autoComplete="off" className="input" />
                </Field>
                <Field label="Label line 2" hint="Blank prints the item name">
                  <input value={labelLine2} onChange={(e) => setLabelLine2(e.target.value)} autoComplete="off" className="input" />
                </Field>
              </div>
            </Section>
          </div>
          <div className="space-y-4">
            {/* Units & pricing */}
            <Section title="Units & pricing" className="rounded-md border border-border bg-muted/40 p-4">
              <div className="grid grid-cols-3 gap-4">
                <Field label="Sale Unit" error={loadMessage("saleUnits", "sale units")}>
                  <Select
                    value={sellUnitCode || ""}
                    onChange={(e) => {
                      const code = e.target.value;
                      setSellUnitCode(code);
                      const found = saleUnits.find((u) => u.code === code);
                      setSellUnitId(found?.id ?? null);
                    }}
                    options={[
                      { value: "", label: "— Select sale unit —" },
                      ...activeSaleUnits.map((u) => ({ value: u.code, label: u.label })),
                    ]}
                    size="md"
                  />
                  {!loadFailed.saleUnits && activeSaleUnits.length === 0 ? (
                    <span className="mt-1 block text-xs text-warning">
                      No sale units configured — add in Settings.
                    </span>
                  ) : null}
                </Field>
                <Field label="Units per pack" error={fieldErrors.units_per_pack} hint="Leave blank for 1">
                  <input
                    value={unitsPerPack}
                    type="number"
                    step="any"
                    min="0"
                    onChange={(e) => setUnitsPerPack(e.target.value)}
                    autoComplete="off"
                    className="input"
                  />
                </Field>
                <Field label="Min Stock" error={fieldErrors.min_stock} hint={sellUnitCode || undefined}>
                  <input
                    value={minStock}
                    type="number"
                    step={sellUnitCode === "pcs" ? "1" : "0.001"}
                    min="0"
                    onChange={(e) => setMinStock(e.target.value)}
                    autoComplete="off"
                    autoCorrect="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    className="input"
                  />
                </Field>
              </div>
              {role === "owner" ? (
                <div className="grid grid-cols-3 gap-4">
                  <Field label="Retail price (₹)" required error={fieldErrors.retail_price_paise}>
                    <MoneyInput value={retailPricePaise} min={0} onChange={setRetailPricePaise} raw={raw.slot("retail")} required />
                  </Field>
                  <Field label="Promo price (₹)">
                    <MoneyInput
                      value={promoPricePaise ?? 0}
                      min={0}
                      raw={raw.slot("promo")}
                      onChange={(paise) => setPromoPricePaise(paise === 0 ? null : paise)}
                    />
                  </Field>
                  <Field
                    label="Cost price (₹)"
                    error={fieldErrors.cost_paise}
                    hint={costPaise > 0 && retailPricePaise < costPaise ? "Retail is below cost — selling at a loss" : undefined}
                  >
                    <MoneyInput value={costPaise} min={0} onChange={setCostPaise} raw={raw.slot("cost")} />
                  </Field>
                </div>
              ) : (
                <p className="text-sm text-muted-foreground">
                  Retail {initial ? <Money paise={initial.retail_price_paise} className="font-medium text-foreground" /> : null}
                  {" "}· set by owner
                </p>
              )}
            </Section>

            {/* Location */}
            <Section title="Location" className="rounded-md border border-border bg-muted/40 p-4">
              <div className="grid grid-cols-3 gap-4">
              <Field
                  label="Primary location"
                  required
                  error={fieldErrors.primary_location_id ?? loadMessage("locations", "locations")}
                >
                  <Select
                    value={String(primaryLocationId)}
                    onChange={(e) => {
                      setPrimaryLocationId(Number(e.target.value));
                      setSubLocationId(null);
                    }}
                    options={[
                      { value: "0", label: "Select location…" },
                      ...locations.map((loc) => ({ value: String(loc.id), label: loc.name })),
                    ]}
                    size="md"
                  />
                </Field>
                {subLocations.length > 0 && (
                  <Field label="Sub-location">
                    <Select
                      value={String(subLocationId ?? 0)}
                      onChange={(e) => setSubLocationId(Number(e.target.value) || null)}
                      options={[
                        { value: "0", label: "— None —" },
                        ...subLocations.map((sub) => ({
                          value: String(sub.id),
                          label: `${sub.name}${sub.position ? ` (${sub.position})` : ""}`,
                        })),
                      ]}
                      size="md"
                    />
                  </Field>
                )}
                <Field label="Position">
                  <input
                    value={position}
                    onChange={(e) => setPosition(e.target.value)}
                    placeholder="e.g. Aisle 3, Bay 2"
                    autoComplete="off"
                    className="input"
                  />
                </Field>
              </div>
            </Section>

            {mode === "create" && (
              <Section title="Opening stock" className="rounded-md border border-border bg-muted/40 p-4">
                <Field label="Quantity" hint="Stock on the shelf now — recorded as an adjustment at the primary location">
                  <input
                    value={openingStock}
                    type="number"
                    min="0"
                    step="any"
                    onChange={(e) => setOpeningStock(e.target.value)}
                    autoComplete="off"
                    className="input"
                  />
                </Field>
              </Section>
            )}
          </div>
        </div>
      </fieldset>

      {error && <Alert variant="destructive">{error}</Alert>}
      {opening.dialog}
      {write.blocked && <InterruptedWriteNotice />}

      <div className="flex justify-end gap-2 border-t border-border pt-6">
        <Button type="button" variant="secondary" onClick={onCancel} disabled={busy} shortcut="Esc">
          Cancel
        </Button>
        {mode === "create" && labelCount > 0 && (
          <Button type="button" variant="secondary" icon={Printer} onClick={() => void save(true)} disabled={busy || write.blocked}>
            Save &amp; print {labelCount} labels
          </Button>
        )}
        <Button type="submit" loading={busy} disabled={busy || write.blocked} shortcut="F9">
          {busy ? "Saving…" : "Save"}
        </Button>
      </div>
    </form>
  );
}

/** #/items/new and #/items/:id/edit. A cashier can't edit items and lands on the item page. */
export function ItemFormPage({ id, role }: { id?: number; role: Role }) {
  const qc = useQueryClient();
  // Any edit arms the app's unsaved-changes guard; the guard's Discard
  // disarms it. No Save as Draft: nothing could restore an item draft.
  const { markDirty, resetDirty } = useDirtyForm();
  // ponytail: no dep array — resetDirty is stable, registration is idempotent.
  useEffect(() => {
    setNavGuardActions({
      discard: async () => {
        resetDirty();
      },
    });
    return () => setNavGuardActions(null);
  });
  const itemQ = useQuery({
    queryKey: ["item", id],
    queryFn: () => getItem(id!),
    enabled: id !== undefined,
  });
  const back =
    id === undefined
      ? { label: "Items", href: withLastQuery(routes.items) }
      : { label: "Item", href: routes.item(id) };

  useEffect(() => {
    if (role === "cashier") window.location.replace(back.href);
  }, [role, back.href]);
  if (role === "cashier") return null;

  const item = itemQ.data?.id === id ? itemQ.data : undefined;
  if (id !== undefined && !item) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Edit item" />
        {itemQ.isPending ? (
          <Skeleton variant="card" className="h-64" />
        ) : itemQ.error ? (
          <LoadError error={itemQ.error} title="Couldn't load this item" onRetry={() => void itemQ.refetch()} />
        ) : (
          <EmptyState
            icon={PackageX}
            title="Item not found"
            description="It may have been removed."
            primary={<Button variant="outline" onClick={() => setHash(withLastQuery(routes.items))}>Back to items</Button>}
          />
        )}
      </div>
    );
  }
  if (item && hasGroupedProjection(item)) {
    return (
      <div className="space-y-3">
        <PageHeader back={back} title="Edit stock record" />
        <EmptyState title="Edit this record from its product group"
          description="The group owns the shared structure and prices for its stock records."
          primary={<Button variant="outline" onClick={() => setHash(routes.itemGroup(item.group_id))}>Open product group</Button>} />
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader back={back} title={item ? `Edit ${item.name}` : "New item"} description={item?.sku_code} />
      <ItemForm
        key={id ?? "new"}
        initial={item ?? undefined}
        onDirty={markDirty}
        onCancel={() => setHash(back.href)}
        onSaved={(saved, openingError) => {
          resetDirty();
          void invalidateGroupedInventory(qc);
          const href = routes.item(saved.id);
          setHash(openingError ? `${href}?opening=${encodeURIComponent(openingError)}` : href);
        }}
      />
    </div>
  );
}
