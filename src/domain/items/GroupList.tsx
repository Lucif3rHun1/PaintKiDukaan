import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Package, Plus } from "lucide-react";
import {
  Badge, Button, DataTable, EmptyState, LoadError, PageHeader, SearchInput, Select, recordLinkClass,
} from "../../components/ui";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import type { Role } from "../../lib/security/state";
import { listCategories } from "../categories/api";
import { unitRegistryQuery } from "../units/api";
import { listBrands } from "./api";
import { basisLabel } from "./GroupFields";
import { GROUP_PAGE_SIZE, groupListKey, listGroups, listNeedsPrice, needsPriceKey, type ItemGroup } from "./groupedApi";

const nextPage = (rows: unknown[], pages: unknown[][]) => rows.length === GROUP_PAGE_SIZE ? pages.length * GROUP_PAGE_SIZE : undefined;

export function GroupList({ role }: { role: Role }) {
  const [filters, setFilters] = useHashQuery({ q: "", status: "", "needs-price": "" });
  const isOwner = role === "owner";
  const showNeedsPrice = isOwner && filters["needs-price"] === "1";
  const includeInactive = filters.status === "all";
  const groups = useInfiniteQuery({
    queryKey: [...groupListKey, includeInactive],
    queryFn: ({ pageParam }) => listGroups(includeInactive, pageParam),
    initialPageParam: 0,
    getNextPageParam: nextPage,
  });
  const units = useQuery(unitRegistryQuery);
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands });
  const categories = useQuery({ queryKey: ["categories"], queryFn: listCategories });
  const allRows = groups.data?.pages.flat() ?? [];
  const unitLabel = (id: number) => units.data?.find((unit) => unit.id === id)?.code ?? "—";
  const brandName = (id: number | null) => brands.data?.find((brand) => brand.id === id)?.name;
  const categoryName = (id: number | null) => categories.data?.find((category) => category.id === id)?.name;
  const search = filters.q.trim().toLowerCase();
  const rows = search ? allRows.filter((group) =>
    [group.name, brandName(group.brand_id), categoryName(group.category_id)].some((value) => value?.toLowerCase().includes(search))
  ) : allRows;
  const add = () => setHash(routes.newItemGroup);

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search-groups"]', description: "Focus group search" });
  useShortcut({ key: "F5", scope: "page", description: "Refresh product groups", onMatch: () => void groups.refetch() });
  useShortcut({ key: "F6", scope: "page", description: "New product group", onMatch: add });

  return (
    <div className="min-h-0 flex-1 overflow-auto">
      <PageHeader title="Inventory" description="Manage product groups, their variations, stock units and catalogue rates."
        actions={<>
          <Button type="button" variant="outline" onClick={() => setHash(routes.itemVariations)}>Variation tools</Button>
          <Button type="button" icon={Plus} shortcut="F6" onClick={add}>New product group</Button>
        </>} />
      <div className="space-y-4 p-4">
        {isOwner && <div className="space-y-2">
          <Button type="button" size="sm" variant="outline" aria-expanded={showNeedsPrice} onClick={() =>
            setFilters({ "needs-price": showNeedsPrice ? "" : "1" })}>Needs price</Button>
          {showNeedsPrice && <NeedsPrice />}
        </div>}
        <div className="flex flex-wrap items-center gap-2">
          <SearchInput data-shortcut="search-groups" placeholder="Search groups, brands or categories…" ariaLabel="Search product groups"
            value={filters.q} onChange={(q) => setFilters({ q })} />
          <Select aria-label="Group status" value={filters.status} options={[
            { value: "", label: "Active groups" }, { value: "all", label: "Include archived" },
          ]} onChange={(event) => setFilters({ status: event.target.value })} />
        </div>
        {groups.error && <LoadError title={groups.data ? "Couldn't load more groups" : "Couldn't load product groups"} error={groups.error}
          onRetry={() => void (groups.isFetchNextPageError ? groups.fetchNextPage() : groups.refetch())} />}
        {units.error && <LoadError compact title="Couldn't load unit labels" error={units.error} onRetry={() => void units.refetch()} />}
        {brands.error && <LoadError compact title="Couldn't load brands" error={brands.error} onRetry={() => void brands.refetch()} />}
        {categories.error && <LoadError compact title="Couldn't load categories" error={categories.error} onRetry={() => void categories.refetch()} />}
        {(!groups.error || groups.data) && (
          <div tabIndex={0} aria-label="Product group list">
            <DataTable<ItemGroup> caption="Product groups" loading={groups.isPending} data={rows} keyExtractor={(group) => group.id} tableClassName="w-full"
              columns={[
                { header: "Product group", className: "whitespace-normal", cell: (group) => <div className="min-w-32 break-words">
                  <a className={recordLinkClass} href={routes.itemGroup(group.id)}>{group.name}</a>
                  {(!group.is_active || group.brand_id != null || group.category_id != null) && <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                    {[brandName(group.brand_id), categoryName(group.category_id)].filter(Boolean).join(" · ")}
                    {!group.is_active && <Badge variant="muted" size="sm">Archived · sell-through</Badge>}
                  </div>}
                </div> },
                { header: "Stock unit", cell: (group) => unitLabel(group.stock_unit_id) },
                { header: "Sell unit", cell: (group) => unitLabel(group.sell_unit_id) },
                { header: "Price basis", cell: (group) => basisLabel(group.price_basis) },
              ]}
              emptyState={search ? <EmptyState title={groups.hasNextPage ? "No matches in loaded groups" : "No groups match"}
                primary={<Button type="button" variant="outline" onClick={() => setFilters({ q: "" })}>Clear search</Button>} />
                : <EmptyState icon={Package} title="No product groups yet"
                  primary={<Button type="button" variant="outline" onClick={add}>New product group</Button>} />} />
          </div>
        )}
        {groups.hasNextPage && (
          <div className="flex flex-wrap items-center gap-2">
            <p className="text-xs text-muted-foreground">Search covers {allRows.length} loaded groups.</p>
            <Button type="button" variant="outline" loading={groups.isFetchingNextPage} onClick={() => void groups.fetchNextPage()}>Load more groups</Button>
          </div>
        )}
      </div>
    </div>
  );
}

function NeedsPrice() {
  const list = useInfiniteQuery({
    queryKey: needsPriceKey,
    queryFn: ({ pageParam }) => listNeedsPrice(pageParam),
    initialPageParam: 0,
    getNextPageParam: nextPage,
    staleTime: 0,
  });
  const rows = list.data?.pages.flat() ?? [];
  return (
    <section aria-label="Needs price advisory" className="space-y-2 rounded-lg border border-border bg-surface-panel p-3">
      <p className="text-sm text-muted-foreground">These stock records can still be sold by entering a price at the counter.</p>
      {list.isPending && <p role="status" className="text-sm">Checking prices…</p>}
      {list.error && <LoadError error={list.error} title="Couldn't load the price advisory"
        onRetry={() => void (list.isFetchNextPageError ? list.fetchNextPage() : list.refetch())} />}
      {list.data && (rows.length > 0 ? (
        <ul className="grid gap-2 md:grid-cols-2">
          {rows.map((variation) => (
            <li key={variation.id} className="flex min-w-0 flex-wrap items-center gap-2 text-sm">
              <a className={`${recordLinkClass} break-words`} href={routes.itemGroup(variation.group_id)}>{variation.name}</a>
              <Badge variant="warning" size="sm">Price at sale</Badge>
            </li>
          ))}
        </ul>
      ) : <EmptyState title="No catalogue prices missing" />)}
      {list.hasNextPage && <Button type="button" size="sm" variant="outline" loading={list.isFetchingNextPage}
        onClick={() => void list.fetchNextPage()}>Load more price reminders</Button>}
    </section>
  );
}
