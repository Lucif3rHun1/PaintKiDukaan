import { useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invalidateUnitViews } from "../../../lib/query/invalidateList";

import { toast } from "../../../lib/feedback/toast";
import { Alert, Badge, Button, Card, DataTable, EmptyState, Field, InlineDialog, LoadError, Section, Select, TabsLegacy } from "../../../components/ui";
import type { ColumnDef } from "../../../components/ui";
import { SkeletonRow } from "../../../components/ui/SkeletonRow";
import { ipc } from "../../lib/ipc";
import { BrandAdmin } from "../../../domain/items/BrandAdmin";
import { CategoryAdmin } from "../../../domain/items/CategoryAdmin";
import { listBrands } from "../../../domain/items/api";
import { listCategories } from "../../../domain/categories/api";
import { listCustomerTypes } from "../../../domain/customerTypes/api";
import { listLocations, listSubLocations } from "../../../domain/locations/api";
import type { Location } from "../../../domain/types";
import {
  createUnit,
  deactivateUnit,
  unitRegistryQuery,
  updateUnit,
  type DimensionClass,
  type Unit,
  type UnitData,
} from "../../../domain/units/api";
import { useHashQuery } from "../../../lib/hooks/useHashQuery";
import { useSecurity } from "../../../lib/security/state";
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
  const units = useQuery(unitRegistryQuery);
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
          { id: "units", label: "Units", badge: units.data?.length },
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

const DIMENSION_LABELS: Record<DimensionClass, string> = {
  count: "Count",
  length: "Length",
  area: "Area",
  volume: "Volume",
  mass: "Mass",
};

function unitData(unit: Unit): UnitData {
  return {
    code: unit.code,
    label: unit.label,
    dimension_class: unit.dimension_class,
    base_code: unit.base_code,
    factor_to_base: unit.factor_to_base,
    quantity_precision: unit.quantity_precision,
    is_sellable: unit.is_sellable,
    is_purchase_packaging: unit.is_purchase_packaging,
    is_active: unit.is_active,
  };
}

const NEW_UNIT = {
  code: "",
  label: "",
  dimension_class: "count",
  quantity_precision: 0,
  is_sellable: true,
  is_purchase_packaging: false,
  factor: "",
} satisfies Omit<UnitData, "base_code" | "factor_to_base"> & { factor: string };

export function CatalogUnitsSettings() {
  const registry = useQuery(unitRegistryQuery);
  const queryClient = useQueryClient();
  const owner = useSecurity((s) => !s.session.locked && s.session.user?.role === "owner");
  const [editing, setEditing] = useState<Unit | null>(null);
  const [draft, setDraft] = useState<Omit<UnitData, "base_code" | "factor_to_base"> & { factor: string }>(NEW_UNIT);
  const codeInput = useRef<HTMLInputElement>(null);
  const change = useMutation({
    mutationFn: (run: () => Promise<unknown>) => run(),
    onSuccess: () => invalidateUnitViews(queryClient),
  });
  const resetEditor = () => {
    setEditing(null);
    setDraft(NEW_UNIT);
  };

  const units = registry.data ?? [];
  const packaging = draft.is_purchase_packaging === true;
  const base = units.find((unit) =>
    unit.dimension_class === draft.dimension_class &&
    unit.base_code === unit.code &&
    (unit.is_active || unit.code === editing?.base_code),
  );
  const factor = Number(draft.factor);
  const locked = change.isPending || registry.isError;
  const valid = draft.code.trim() && draft.label.trim() &&
    (packaging || (base && Number.isFinite(factor) && factor > 0));

  const save = () => {
    if (!owner || locked || !valid) return;
    const data: UnitData = {
      code: draft.code.trim(),
      label: draft.label.trim(),
      dimension_class: packaging ? "count" : draft.dimension_class,
      base_code: packaging ? null : base?.code ?? null,
      factor_to_base: packaging ? null : factor,
      quantity_precision: packaging ? 0 : draft.quantity_precision,
      is_sellable: !packaging && draft.is_sellable,
      is_purchase_packaging: packaging,
    };
    change.mutate(() => editing ? updateUnit(editing.id, data) : createUnit(data), {
      onSuccess: () => {
        toast.success(editing ? "Unit updated" : "Unit added");
        resetEditor();
      },
    });
  };

  const columns: ColumnDef<Unit>[] = [
    { header: "Code", cell: (unit) => <span className="break-all font-mono">{unit.code}</span> },
    { header: "Label", className: "min-w-28 break-words", cell: (unit) => unit.label },
    {
      header: "Use",
      cell: (unit) => unit.is_purchase_packaging ? "Purchase packaging" : unit.is_sellable ? "Sellable" : "Non-sellable",
    },
    { header: "Dimension", cell: (unit) => DIMENSION_LABELS[unit.dimension_class] },
    {
      header: "Conversion",
      cell: (unit) => unit.is_purchase_packaging ? "Per item" : `${unit.factor_to_base} ${unit.base_code}`,
    },
    { header: "Precision", cell: (unit) => unit.quantity_precision === 0 ? "Whole" : "3 decimals" },
    {
      header: "Status",
      cell: (unit) => (
        <div className="flex flex-wrap gap-1">
          <Badge variant={unit.is_active ? "success" : "muted"}>{unit.is_active ? "Active" : "Inactive"}</Badge>
          {unit.is_preset && <Badge variant="outline">Preset</Badge>}
        </div>
      ),
    },
  ];
  if (owner) {
    columns.push({
      header: "Actions",
      align: "right",
      cell: (unit) => (
        <div className="flex justify-end gap-2">
          {!unit.is_preset && (
            <Button type="button" size="sm" variant="secondary" disabled={locked} aria-label={`Edit ${unit.label}`} onClick={() => {
              change.reset();
              setEditing(unit);
              setDraft({ ...unitData(unit), factor: unit.factor_to_base?.toString() ?? "" });
              codeInput.current?.focus();
            }}>
              Edit
            </Button>
          )}
          <Button type="button" size="sm" variant="secondary" disabled={locked || editing !== null}
            aria-label={`${unit.is_active ? "Deactivate" : "Reactivate"} ${unit.label}`}
            onClick={() => change.mutate(
              () => unit.is_active ? deactivateUnit(unit.id) : updateUnit(unit.id, { ...unitData(unit), is_active: true }),
              { onSuccess: () => toast.success(unit.is_active ? "Unit deactivated" : "Unit reactivated") },
            )}
          >
            {unit.is_active ? "Deactivate" : "Reactivate"}
          </Button>
        </div>
      ),
    });
  }

  return (
    <Card depth="flat">
      <Card.Body>
        <Section title="Unit registry" description="Manage units of measure and purchase packaging. Pack sizes are set per item, not in this registry.">
          {registry.isError && <LoadError error={registry.error} title="Couldn't load units" onRetry={() => void registry.refetch()} />}
          {owner && registry.data && (
            <form className="space-y-3 rounded-lg border border-border bg-surface-panel p-4" onSubmit={(event) => {
              event.preventDefault();
              save();
            }}>
              <h3 className="text-sm font-semibold">{editing ? `Edit ${editing.label}` : "Add a unit"}</h3>
              <fieldset disabled={locked} className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                <Field label="Code" required>
                  <input ref={codeInput} type="text" className="input w-full" value={draft.code} required onChange={(e) => setDraft({ ...draft, code: e.target.value })} />
                </Field>
                <Field label="Label" required>
                  <input type="text" className="input w-full" value={draft.label} required onChange={(e) => setDraft({ ...draft, label: e.target.value })} />
                </Field>
                <Field label="Unit type">
                  <Select value={packaging ? "packaging" : "measure"} onChange={(e) => setDraft({ ...draft, is_purchase_packaging: e.target.value === "packaging" })}
                    options={[{ value: "measure", label: "Unit of measure" }, { value: "packaging", label: "Purchase packaging" }]} />
                </Field>
                {!packaging && (
                  <>
                    <Field label="Dimension">
                      <Select value={draft.dimension_class} onChange={(e) => setDraft({ ...draft, dimension_class: e.target.value as DimensionClass, factor: "" })}
                        options={Object.entries(DIMENSION_LABELS).map(([value, label]) => ({ value, label }))} />
                    </Field>
                    <Field label="Base unit" hint={base ? undefined : "No active base unit for this dimension."}>
                      <input type="text" className="input w-full" value={base?.code ?? ""} readOnly />
                    </Field>
                    <Field label="Conversion factor" required hint={base ? `Number of ${base.code} in one of this unit.` : undefined}>
                      <input type="number" step="any" className="input w-full" value={draft.factor} required onChange={(e) => setDraft({ ...draft, factor: e.target.value })} />
                    </Field>
                    <Field label="Quantity precision">
                      <Select value={draft.quantity_precision.toString()} onChange={(e) => setDraft({ ...draft, quantity_precision: e.target.value === "3" ? 3 : 0 })}
                        options={[{ value: "0", label: "Whole numbers" }, { value: "3", label: "3 decimal places" }]} />
                    </Field>
                    <label className="flex items-center gap-2 self-end py-2 text-sm">
                      <input type="checkbox" checked={draft.is_sellable} onChange={(e) => setDraft({ ...draft, is_sellable: e.target.checked })} />
                      Sellable
                    </label>
                  </>
                )}
              </fieldset>
              <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={locked || !valid}>{editing ? "Save unit" : "Add unit"}</Button>
                {editing && <Button type="button" variant="secondary" disabled={change.isPending} onClick={() => {
                  change.reset();
                  resetEditor();
                }}>Cancel</Button>}
              </div>
            </form>
          )}
          {change.error && <Alert variant="destructive">{extractError(change.error)}</Alert>}
          {(!registry.isError || registry.data) && (
            <DataTable
              caption="Units"
              data={units}
              columns={columns}
              keyExtractor={(unit) => unit.id}
              loading={registry.isPending}
              emptyState={<EmptyState title="No units configured" />}
            />
          )}
        </Section>
      </Card.Body>
    </Card>
  );
}
