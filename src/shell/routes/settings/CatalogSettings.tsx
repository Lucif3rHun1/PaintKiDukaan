import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invalidateUnitViews } from "../../../lib/query/invalidateList";

import { toast } from "../../../lib/feedback/toast";
import { Alert, Badge, Button, Card, DataTable, EmptyState, InlineDialog, LoadError, Section, TabsLegacy } from "../../../components/ui";
import type { ColumnDef } from "../../../components/ui";
import { SkeletonRow } from "../../../components/ui/SkeletonRow";
import { ipc } from "../../lib/ipc";
import { BrandAdmin } from "../../../domain/items/BrandAdmin";
import { CategoryAdmin } from "../../../domain/items/CategoryAdmin";
import { listBrands } from "../../../domain/items/api";
import { listCategories } from "../../../domain/categories/api";
import { listCustomerTypes } from "../../../domain/customerTypes/api";
import { listLocations, listSubLocations } from "../../../domain/locations/api";
import type { Location, SaleUnit, PurchaseUnit } from "../../../domain/types";
import {
  listSaleUnits,
  createSaleUnit,
  updateSaleUnit,
  deactivateSaleUnit,
  listPurchaseUnits,
  createPurchaseUnit,
  updatePurchaseUnit,
} from "../../../domain/units/api";
import { useHashQuery } from "../../../lib/hooks/useHashQuery";
import { useFocusShortcut } from "../../../lib/shortcuts/useFocusShortcut";

import { extractError } from "../../../lib/extractError";
import { ConfirmDialog } from "../../components/ConfirmDialog";

// The same keys and calls as the item, inward and customer screens, so a refetch here refreshes theirs.
const useLocations = () =>
  useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false) });
const useCustomerTypes = () =>
  useQuery({
    queryKey: ["customer-types"],
    queryFn: () => listCustomerTypes(),
    select: (types) => types.map((t) => t.name),
  });
// Counts for the tab pills. Units reuse the same include-inactive scope as the
// tables below, so each pill matches the rows its tab shows.
const useBrandsCount = () => useQuery({ queryKey: ["brands"], queryFn: () => listBrands() });
const useCategoriesCount = () => useQuery({ queryKey: ["categories"], queryFn: () => listCategories() });
const useSaleUnitsCount = () => useQuery({ queryKey: ["sale-units", "all"], queryFn: () => listSaleUnits(true) });
const usePurchaseUnitsCount = () =>
  useQuery({ queryKey: ["purchase-units", "all"], queryFn: () => listPurchaseUnits(true) });

const CATALOG_TABS = ["brands", "categories", "units", "locations", "customer-types"] as const;
type CatalogTab = (typeof CATALOG_TABS)[number];

/** Settings › Catalog lists: one page, the open list in the hash (`?tab=units`). */
export function CatalogSettings() {
  const [query, setQuery] = useHashQuery({ tab: "brands" });
  const tab: CatalogTab = (CATALOG_TABS as readonly string[]).includes(query.tab) ? (query.tab as CatalogTab) : "brands";
  const locations = useLocations();
  const customerTypes = useCustomerTypes();
  const brands = useBrandsCount();
  const categories = useCategoriesCount();
  const saleUnits = useSaleUnitsCount();
  const purchaseUnits = usePurchaseUnitsCount();
  const unitsBadge =
    saleUnits.data !== undefined && purchaseUnits.data !== undefined
      ? saleUnits.data.length + purchaseUnits.data.length
      : undefined;
  // Only the open tab is mounted, so F6 reaches that tab's add field and no other.
  useFocusShortcut({ key: "F6", selector: "#catalog-panel input[type=text]", description: "Add to this list" });

  return (
    <div className="space-y-4">
      <TabsLegacy
        ariaLabel="Catalog lists"
        value={tab}
        onChange={(next) => setQuery({ tab: next })}
        items={[
          { id: "brands", label: "Brands", badge: brands.data?.length },
          { id: "categories", label: "Categories", badge: categories.data?.length },
          { id: "units", label: "Units", badge: unitsBadge },
          { id: "locations", label: "Locations", badge: locations.data?.length },
          { id: "customer-types", label: "Customer types", badge: customerTypes.data?.length },
        ]}
      />
      <div id="catalog-panel">
        {tab === "brands" && <BrandAdmin role="owner" />}
        {tab === "categories" && <CategoryAdmin role="owner" />}
        {tab === "units" && <CatalogUnitsSettings />}
        {tab === "locations" && <LocationsSettings />}
        {tab === "customer-types" && <CustomerTypesSettings />}
      </div>
    </div>
  );
}

function SettingsList({ items, emptyText, onRemove }: { items: string[]; emptyText: string; onRemove: (item: string) => void }) {
  if (items.length === 0) {
    return <EmptyState title={emptyText} description="Add one above to make it available across billing and catalog workflows." className="rounded-md border border-border py-8" />;
  }

  return (
    <ul className="divide-y divide-border rounded-md border border-border">
      {items.map((item) => (
        <li key={item} className="flex items-center justify-between gap-3 px-3 py-2">
          <span>{item}</span>
          <Button type="button" size="sm" variant="ghost" onClick={() => onRemove(item)} className="text-destructive hover:bg-destructive/10">
            Remove
          </Button>
        </li>
      ))}
    </ul>
  );
}

/** A location's sub-locations; a load error stays inside that location. `onError` is for add/remove. */
function SubLocationList({ locationId, onError }: { locationId: number; onError: (msg: string) => void }) {
  const subs = useQuery({ queryKey: ["sub-locations", locationId], queryFn: () => listSubLocations(locationId) });
  const [newName, setNewName] = useState("");
  const refresh = () => void subs.refetch();

  const add = async () => {
    const trimmed = newName.trim();
    if (!trimmed) return;
    try {
      await ipc.createSubLocation(locationId, trimmed);
      setNewName("");
      refresh();
      toast.success("Sub-location added");
    } catch (e) {
      onError(extractError(e));
    }
  };

  const remove = async (id: number) => {
    try {
      await ipc.deactivateSubLocation(id);
      refresh();
      toast.success("Sub-location removed");
    } catch (e) {
      onError(extractError(e));
    }
  };

  return (
    <div className="ml-6 mt-2 space-y-2">
      {subs.error ? (
        <LoadError error={subs.error} title="Couldn't load sub-locations" onRetry={refresh} />
      ) : subs.isPending ? (
        <SkeletonRow count={2} />
      ) : subs.data.length > 0 && (
        <ul className="divide-y divide-border rounded border border-border text-xs">
          {subs.data.map((s) => (
            <li key={s.id} className="flex items-center justify-between gap-2 px-2 py-1">
              <span>{s.name}{s.position ? ` (${s.position})` : ""}</span>
              <Button type="button" size="sm" variant="ghost" onClick={() => void remove(s.id)} className="text-destructive hover:bg-destructive/10">
                Remove
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex gap-1">
        <input
          type="text"
          value={newName}
          onChange={(e) => setNewName(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") void add(); }}
          placeholder="New sub-location"
          aria-label="New sub-location"
          className="input text-xs"
        />
        <Button type="button" size="sm" onClick={() => void add()} disabled={!newName.trim()}>
          Add
        </Button>
      </div>
    </div>
  );
}

export function LocationsSettings() {
  const locations = useLocations();
  const [newLocation, setNewLocation] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [expandedLocations, setExpandedLocations] = useState<Set<number>>(new Set());
  const [confirmRemoveLocation, setConfirmRemoveLocation] = useState<Location | null>(null);

  const add = async () => {
    const trimmed = newLocation.trim();
    if (!trimmed) return;
    setError(null);
    try {
      await ipc.addLocation(trimmed);
      setNewLocation("");
      void locations.refetch();
      toast.success("Location added");
    } catch (e) {
      const message = extractError(e);
      setError(message);
      toast.error("Failed to add location", message);
    }
  };

  const confirmRemoveLocationAction = async () => {
    if (!confirmRemoveLocation) return;
    setError(null);
    try {
      await ipc.removeLocation(confirmRemoveLocation.name);
      void locations.refetch();
      toast.success("Location removed");
    } catch (e) {
      const message = extractError(e);
      setError(message);
      toast.error("Failed to remove location", message);
    } finally {
      setConfirmRemoveLocation(null);
    }
  };

  const toggleExpanded = (id: number) => {
    setExpandedLocations((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  return (
    <Card depth="flat">
      <Card.Body>
      <Section title="Stock locations" description="Locations group stock and make inventory movement easier to audit. Sub-locations add another layer of precision (e.g. Rack → Shelf).">
        <div className="space-y-4 text-sm">
          <div className="flex gap-2">
            <input
              type="text"
              value={newLocation}
              onChange={(e) => setNewLocation(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void add();
              }}
              placeholder="New location name"
              aria-label="New location name"
              className="input"
            />
            <Button type="button" onClick={() => void add()} disabled={!newLocation.trim()}>
              Add
            </Button>
          </div>
          {error ? <Alert>{error}</Alert> : null}
          {locations.error ? (
            <LoadError error={locations.error} title="Couldn't load locations" onRetry={() => void locations.refetch()} />
          ) : locations.isPending ? (
            <SkeletonRow count={3} />
          ) : locations.data.length === 0 ? (
            <EmptyState title="No locations configured" description="Add one above to make it available across billing and catalog workflows." className="rounded-md border border-border py-8" />
          ) : (
            <ul className="divide-y divide-border rounded-md border border-border">
              {locations.data.map((loc) => {
                const isExpanded = expandedLocations.has(loc.id);
                return (
                  <li key={loc.id} className="px-3 py-2">
                    <div className="flex items-center justify-between gap-3">
                      <button
                        type="button"
                        onClick={() => toggleExpanded(loc.id)}
                        aria-expanded={isExpanded}
                        aria-controls={`sub-locations-${loc.id}`}
                        className="flex min-h-10 items-center gap-2 rounded px-1 font-medium hover:bg-muted hover:text-primary"
                      >
                        <span className="select-none text-muted-foreground" aria-hidden="true">
                          {isExpanded ? "▼" : "▶"}
                        </span>
                        {loc.name}
                      </button>
                      <Button type="button" size="sm" variant="ghost" aria-label={`Remove ${loc.name}`} onClick={() => setConfirmRemoveLocation(loc)} className="text-destructive hover:bg-destructive/10">
                        Remove
                      </Button>
                    </div>
                    {isExpanded && (
                      <div id={`sub-locations-${loc.id}`}>
                        <SubLocationList locationId={loc.id} onError={(msg) => setError(msg)} />
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </Section>
      <InlineDialog
        open={confirmRemoveLocation !== null}
        onClose={() => setConfirmRemoveLocation(null)}
        title="Remove location"
        description={`Remove location "${confirmRemoveLocation?.name}"? This cannot be undone.`}
        size="sm"
      >
        <div className="flex justify-end gap-3">
          <Button variant="secondary" onClick={() => setConfirmRemoveLocation(null)}>Cancel</Button>
          <Button variant="danger" onClick={confirmRemoveLocationAction}>Remove</Button>
        </div>
      </InlineDialog>
      </Card.Body>
    </Card>
  );
}

export function CustomerTypesSettings() {
  const customerTypes = useCustomerTypes();
  const [newType, setNewType] = useState("");
  const [error, setError] = useState<string | null>(null);

  const change = async (run: () => Promise<unknown>, done: string, failed: string) => {
    setError(null);
    try {
      await run();
      void customerTypes.refetch();
      toast.success(done);
      return true;
    } catch (e) {
      const message = extractError(e);
      setError(message);
      toast.error(failed, message);
      return false;
    }
  };

  const add = async () => {
    const trimmed = newType.trim();
    if (!trimmed) return;
    if (await change(() => ipc.addCustomerType(trimmed), "Customer type added", "Failed to add customer type")) setNewType("");
  };

  const remove = (customerType: string) =>
    void change(() => ipc.removeCustomerType(customerType), "Customer type removed", "Failed to remove customer type");

  return (
    <Card depth="flat">
      <Card.Body>
      <Section title="Customer types" description="Reusable customer groups for pricing, reporting, and segmentation.">
        <div className="space-y-4 text-sm">
          <div className="flex gap-2">
            <input
              type="text"
              value={newType}
              onChange={(e) => setNewType(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void add();
              }}
              placeholder="New customer type"
              aria-label="New customer type"
              className="input"
            />
            <Button type="button" onClick={() => void add()} disabled={!newType.trim()}>
              Add
            </Button>
          </div>
          {error ? <Alert>{error}</Alert> : null}
          {customerTypes.error ? (
            <LoadError error={customerTypes.error} title="Couldn't load customer types" onRetry={() => void customerTypes.refetch()} />
          ) : customerTypes.isPending ? (
            <SkeletonRow count={3} />
          ) : (
            <SettingsList items={customerTypes.data} emptyText="No customer types configured" onRemove={remove} />
          )}
        </div>
      </Section>
      </Card.Body>
    </Card>
  );
}

export function CatalogUnitsSettings() {
  return (
    <div className="space-y-6">
      <SaleUnitsSettings />
      <PurchaseUnitsSettings />
    </div>
  );
}

function SaleUnitsSettings() {
  const queryClient = useQueryClient();
  const [units, setUnits] = useState<SaleUnit[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editLabel, setEditLabel] = useState("");
  const [editPrecision, setEditPrecision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [newCode, setNewCode] = useState("");
  const [newLabel, setNewLabel] = useState("");
  const [newPrecision, setNewPrecision] = useState(0);

  const refresh = () => {
    setLoading(true);
    setLoadError(null);
    listSaleUnits(true)
      .then((data) => setUnits(data ?? []))
      .catch((e: unknown) => setLoadError(extractError(e)))
      .finally(() => setLoading(false));
  };

  useEffect(refresh, []);

  const add = async () => {
    const code = newCode.trim().toLowerCase();
    const label = newLabel.trim();
    if (!code || !label) return;
    setBusy(true);
    setError(null);
    setLoadError(null);
    try {
      await createSaleUnit({ code, label, quantity_precision: newPrecision });
      setNewCode("");
      setNewLabel("");
      setNewPrecision(0);
      refresh();
      void invalidateUnitViews(queryClient);
      toast.success("Sale unit created");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  };

  const startEdit = (u: SaleUnit) => {
    setEditingId(u.id);
    setEditLabel(u.label);
    setEditPrecision(u.quantity_precision);
    setError(null);
  };

  const cancelEdit = () => {
    setEditingId(null);
    setEditLabel("");
    setEditPrecision(0);
  };

  const saveEdit = async () => {
    if (editingId === null) return;
    setBusy(true);
    setError(null);
    try {
      await updateSaleUnit(editingId, {
        label: editLabel.trim(),
        quantity_precision: editPrecision,
      });
      setEditingId(null);
      refresh();
      void invalidateUnitViews(queryClient);
      toast.success("Sale unit updated");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  };

  const toggleActive = async (u: SaleUnit) => {
    setBusy(true);
    setError(null);
    try {
      if (u.is_active) {
        await deactivateSaleUnit(u.id);
      } else {
        await updateSaleUnit(u.id, { is_active: true });
      }
      refresh();
      toast.success(u.is_active ? "Deactivated" : "Activated");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  };

  const columns: ColumnDef<SaleUnit>[] = [
    {
      id: "code",
      header: "Code",
      width: "7rem",
      cell: (u) => <span className="font-mono font-medium text-foreground">{u.code}</span>,
    },
    {
      id: "label",
      header: "Label",
      flex: true,
      minWidth: "10rem",
      cell: (u) =>
        editingId === u.id ? (
          <input
            type="text"
            value={editLabel}
            onChange={(e) => setEditLabel(e.target.value)}
            className="input h-8 w-32 bg-surface-sunken"
          />
        ) : (
          <span className="truncate text-foreground">{u.label}</span>
        ),
    },
    {
      id: "precision",
      header: "Precision",
      width: "10rem",
      cell: (u) =>
        editingId === u.id ? (
          <div className="flex gap-3 text-xs">
            <label className="flex min-h-10 cursor-pointer items-center gap-1">
              <input type="radio" name={`prec-${u.id}`} checked={editPrecision === 0} onChange={() => setEditPrecision(0)} className="h-4 w-4" />
              Whole
            </label>
            <label className="flex min-h-10 cursor-pointer items-center gap-1">
              <input type="radio" name={`prec-${u.id}`} checked={editPrecision === 3} onChange={() => setEditPrecision(3)} className="h-4 w-4" />
              Decimal
            </label>
          </div>
        ) : (
          <span className="text-muted-foreground">{u.quantity_precision === 0 ? "Whole" : "Decimal"}</span>
        ),
    },
    {
      id: "active",
      header: "Active",
      width: "5rem",
      align: "center",
      cell: (u) => (
        <button
          type="button"
          role="switch"
          aria-checked={u.is_active}
          aria-label={`${u.is_active ? "Deactivate" : "Activate"} ${u.label}`}
          onClick={() => void toggleActive(u)}
          disabled={busy}
          className="inline-flex h-10 w-11 items-center justify-center rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/30"
        >
          <span className={`inline-flex h-6 w-10 items-center rounded-full transition-colors duration-fast ${u.is_active ? "bg-primary" : "bg-muted"}`}>
            <span className={`inline-block h-4 w-4 rounded-full bg-background transition-transform duration-fast ${u.is_active ? "translate-x-5" : "translate-x-1"}`} />
          </span>
        </button>
      ),
    },
    {
      id: "actions",
      header: "Actions",
      align: "right",
      width: "7rem",
      cell: (u) =>
        editingId === u.id ? (
          <div className="flex justify-end gap-2">
            <Button type="button" size="sm" onClick={() => void saveEdit()} disabled={busy}>Save</Button>
            <Button type="button" size="sm" variant="secondary" onClick={cancelEdit} disabled={busy}>Cancel</Button>
          </div>
        ) : (
          <Button type="button" size="sm" variant="secondary" onClick={() => startEdit(u)} disabled={busy}>Edit</Button>
        ),
    },
  ];

  return (
    <Card depth="flat">
      <Card.Body>
      <Section title="Sale Units" description="The units items are sold in. Each controls quantity precision (whole numbers or decimals)." action={<Badge variant={units.length > 0 ? "success" : "warning"}>{units.length} units</Badge>}>
        <div className="space-y-4 text-sm">
          <div className="flex flex-wrap items-end gap-2">
            <div className="flex flex-col">
              <label className="mb-1 text-xs font-medium text-muted-foreground">Code</label>
              <input
                type="text"
                value={newCode}
                onChange={(e) => setNewCode(e.target.value)}
                onKeyDown={(e) => { if (e.key === "Enter") void add(); }}
                placeholder="e.g. ltr"
                className="input w-24"
                disabled={busy}
              />
            </div>
            <div className="flex flex-col">
              <label className="mb-1 text-xs font-medium text-muted-foreground">Label</label>
              <input
                type="text"
                value={newLabel}
                onChange={(e) => setNewLabel(e.target.value)}
                onKeyDown={(e) => { if (e.key === "Enter") void add(); }}
                placeholder="e.g. Litre"
                className="input w-32"
                disabled={busy}
              />
            </div>
            <div className="flex flex-col">
              <label className="mb-1 text-xs font-medium text-muted-foreground">Precision</label>
              <div className="flex gap-3 rounded border border-border px-2 py-1.5 text-xs">
                <label className="flex min-h-10 cursor-pointer items-center gap-1">
                  <input type="radio" name="new-prec" checked={newPrecision === 0} onChange={() => setNewPrecision(0)} className="h-4 w-4" />
                  Whole
                </label>
                <label className="flex min-h-10 cursor-pointer items-center gap-1">
                  <input type="radio" name="new-prec" checked={newPrecision === 3} onChange={() => setNewPrecision(3)} className="h-4 w-4" />
                  Decimal
                </label>
              </div>
            </div>
            <Button type="button" onClick={() => void add()} disabled={!newCode.trim() || !newLabel.trim() || busy}>
              Add sale unit
            </Button>
          </div>
          {error && <Alert>{error}</Alert>}
          <DataTable
            data={units}
            columns={columns}
            keyExtractor={(u) => u.id}
            loading={loading}
            error={loadError}
            onRetry={refresh}
            emptyState={<EmptyState title="No sale units" description="Add sale units above (e.g. pcs, mtr, kg)." className="rounded-md border border-border py-8" />}
          />
        </div>
      </Section>
      </Card.Body>
    </Card>
  );
}

function PurchaseUnitsSettings() {
  const [units, setUnits] = useState<PurchaseUnit[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [newLabel, setNewLabel] = useState("");
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editLabel, setEditLabel] = useState("");
  const [busy, setBusy] = useState(false);

  const refresh = () => {
    setLoading(true);
    setLoadError(null);
    listPurchaseUnits(true)
      .then((data) => setUnits(data ?? []))
      .catch((e: unknown) => setLoadError(extractError(e)))
      .finally(() => setLoading(false));
  };

  useEffect(refresh, []);

  const add = async () => {
    const label = newLabel.trim();
    if (!label) return;
    setBusy(true);
    setError(null);
    try {
      await createPurchaseUnit(label);
      setNewLabel("");
      refresh();
      toast.success("Purchase unit added");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  };

  const startEdit = (u: PurchaseUnit) => {
    setEditingId(u.id);
    setEditLabel(u.label);
    setError(null);
  };

  const saveEdit = async () => {
    if (editingId === null) return;
    const label = editLabel.trim();
    if (!label) return;
    setBusy(true);
    setError(null);
    try {
      await updatePurchaseUnit(editingId, { label });
      setEditingId(null);
      refresh();
      toast.success("Label updated");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  };

  const toggleActive = async (u: PurchaseUnit) => {
    setBusy(true);
    setError(null);
    try {
      await updatePurchaseUnit(u.id, { is_active: !u.is_active });
      refresh();
      toast.success(u.is_active ? "Deactivated" : "Activated");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  };

  const columns: ColumnDef<PurchaseUnit>[] = [
    {
      id: "label",
      header: "Label",
      flex: true,
      minWidth: "10rem",
      cell: (u) =>
        editingId === u.id ? (
          <input
            type="text"
            value={editLabel}
            onChange={(e) => setEditLabel(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter") void saveEdit(); if (e.key === "Escape") setEditingId(null); }}
            className="input h-8 w-40 bg-surface-sunken"
            autoFocus
          />
        ) : (
          <span className="truncate text-foreground">{u.label}</span>
        ),
    },
    {
      id: "active",
      header: "Active",
      width: "5rem",
      align: "center",
      cell: (u) => (
        <button
          type="button"
          role="switch"
          aria-checked={u.is_active}
          aria-label={`${u.is_active ? "Deactivate" : "Activate"} ${u.label}`}
          onClick={() => void toggleActive(u)}
          disabled={busy}
          className="inline-flex h-10 w-11 items-center justify-center rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/30"
        >
          <span className={`inline-flex h-6 w-10 items-center rounded-full transition-colors duration-fast ${u.is_active ? "bg-primary" : "bg-muted"}`}>
            <span className={`inline-block h-4 w-4 rounded-full bg-background transition-transform duration-fast ${u.is_active ? "translate-x-5" : "translate-x-1"}`} />
          </span>
        </button>
      ),
    },
    {
      id: "actions",
      header: "Actions",
      align: "right",
      width: "7rem",
      cell: (u) =>
        editingId === u.id ? (
          <div className="flex justify-end gap-2">
            <Button type="button" size="sm" onClick={() => void saveEdit()} disabled={busy}>Save</Button>
            <Button type="button" size="sm" variant="secondary" onClick={() => setEditingId(null)} disabled={busy}>Cancel</Button>
          </div>
        ) : (
          <Button type="button" size="sm" variant="secondary" onClick={() => startEdit(u)} disabled={busy}>Edit</Button>
        ),
    },
  ];

  return (
    <Card depth="flat">
      <Card.Body>
      <Section title="Purchase Units" description="Packaging labels used when receiving stock (e.g. Carton, Roll, Sack). Per-item remembered." action={<Badge variant={units.length > 0 ? "success" : "warning"}>{units.length} units</Badge>}>
        <div className="space-y-4 text-sm">
          <div className="flex gap-2">
            <input
              type="text"
              value={newLabel}
              onChange={(e) => setNewLabel(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter") void add(); }}
              placeholder="e.g. Carton, Roll, Sack"
              className="input"
            />
            <Button type="button" onClick={() => void add()} disabled={!newLabel.trim() || busy}>
              Add purchase unit
            </Button>
          </div>
          {error && <Alert>{error}</Alert>}
          <DataTable
            data={units}
            columns={columns}
            keyExtractor={(u) => u.id}
            loading={loading}
            error={loadError}
            onRetry={refresh}
            emptyState={<EmptyState title="No purchase units" description="Add packaging labels used for inward stock." className="rounded-md border border-border py-8" />}
          />
        </div>
      </Section>
      </Card.Body>
    </Card>
  );
}
