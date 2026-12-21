<!-- Parent: /AGENTS.md -->
# src/domain — Domain Entities

Shared types and API wrappers for domain entities. Each entity has its own subdirectory.

## ⛔ CRITICAL RULES

1. **NEVER modify `types.ts` without checking ALL downstream consumers.** This file is imported by `src/pos/`, `src/shell/`, and `src/lib/security/`.
2. **NEVER add new fields to existing types without default values or optional markers.** Breaking changes cascade to all slices.
3. **NEVER duplicate UI patterns — import from `src/components/ui/`.** See root AGENTS.md shared components list.
4. **NEVER use `tauriInvoke` directly — always use `domain/ipc.ts` for typed errors.**
5. **NEVER create new UI components in this slice unless they are entity-specific (e.g., ItemForm).** Shared patterns go in `src/components/ui/`.
6. **NEVER use denormalized unit fields (`unit_code`, `unit_label`, `unit`, `sell_unit`) for mutations.** Always use `sell_unit_id` (canonical FK to `sale_units`). See Unit Model below.

## Unit Model

Items have exactly **two independent unit FKs** — no conversion system:

| Field | FK target | Purpose |
|-------|-----------|--------|
| `sell_unit_id` | `sale_units` table | What the item is sold as ("unit", "mtr", "kg") |
| `purchase_unit_id` | `purchase_units` table | What the item is purchased as (via `item_purchase_packaging`) |

The denormalized string fields (`unit_code`, `unit_label`, `unit`, `sell_unit`) are returned by the Rust backend for display. **Never use them for mutations** — always use `sell_unit_id`.

When adding item-related features, check `src/domain/types.ts` for the canonical field names.

## ⛔ NEVER Do These

- Add a new entity without updating `src-tauri/src/commands/` and `lib.rs` register
- Change `Item`, `Customer`, `Vendor` interfaces without updating POS (`src/pos/`) which depends on them
- Use `any` type for API responses — always type the invoke result
- Create inline loading spinners — use `Skeleton` or `SkeletonRow` from `src/components/ui/`
- Create inline empty states — use `EmptyState` from `src/components/ui/`

## Structure

```
├── types.ts            Shared types (Role, User, Item, Customer, Vendor, etc.)
├── ipc.ts              Typed Tauri invoke wrapper (AppError handling)
├── items/              Item CRUD
│   ├── ItemList.tsx      Search + brand/category grouping + low-stock toggle
│   └── api.ts            listItems, createItem, updateItem, lookupItem, etc.
├── customers/          Customer CRUD
│   ├── CustomerList.tsx  Customer list with search
│   └── api.ts            listCustomers, createCustomer, etc.
├── vendors/            Vendor CRUD
│   ├── VendorList.tsx    Vendor list
│   └── api.ts            listVendorsPaged, createVendor, etc.
├── customerTypes/      Customer type management
│   └── api.ts            listCustomerTypes
└── locations/          Location management
    └── api.ts            listLocations, listSubLocations, renameLocation
```

Customer type and location management screens live in `src/shell/routes/settings/CatalogSettings.tsx`.

## Cross-Slice Impact

| This Slice Changes | May Break |
|---------------------|-----------|
| `types.ts` interfaces | `src/pos/`, `src/shell/`, `tests/` |
| `ipc.ts` error handling | All frontend slices |
| Entity `api.ts` functions | `src/pos/` (if entity used in POS) |

**Before modifying `types.ts`**:
```bash
grep -r "import.*from.*domain/types" src/ --include="*.ts" --include="*.tsx"
```

## Patterns

### Types (`types.ts`)

- Mirrors Rust structs from `src-tauri/src/commands/`
- All money fields in **paise** (integer): `retail_price_paise`, `cost_paise`, `opening_balance`
- `formatINR(n)` utility for display formatting
- `isAppError(e)` type guard for error checking
- Role union: `"owner" | "cashier" | "stocker"`
- Item units: `"L" | "ml" | "kg" | "g" | "pc" | "box" | "bundle" | "roll" | "sqft" | "sqm"`
- Sell units: `"unit" | "box"`

### IPC (`ipc.ts`)

```typescript
// Always use this for domain commands
import { invoke } from "../domain/ipc";
const items = await invoke<Item[]>("list_items", { query: "paint" });
```

Wraps `tauriInvoke` with `AppError` typing. Errors have `code` and `message` fields.

### API Files

Each entity has an `api.ts` that exports typed invoke functions:

```typescript
// Example from items/api.ts
import { invoke } from "../ipc";
import type { Item, ItemFilter } from "../types";

export async function listItems(filter?: ItemFilter): Promise<Item[]> {
  return invoke<Item[]>("list_items", { filter });
}
```

### Components

- List components use `useState` + `useEffect` for data fetching
- Search/filter via controlled inputs
- `useMemo` for grouped/sorted data
- No React Query usage yet (available in deps)
- **Use shared components from `src/components/ui/`** — never rebuild buttons, badges, inputs, etc.

## Shared Components Checklist (MANDATORY)

Before creating ANY UI element in this slice:

- [ ] Check if `src/components/ui/` has a matching component
- [ ] Check if 2+ pages use the same pattern → extract to `src/components/ui/`
- [ ] Use `Button`, `Badge`, `Card`, `Section`, `Skeleton`, `EmptyState`, `SearchInput` from shared
- [ ] Use `Money`/`MoneyStatic`/`MoneyInput` for currency display
- [ ] Use `DataTable` for tabular data with sorting/pagination

## Entity Reference

| Entity         | Key Fields                                    | Roles See                    |
| -------------- | --------------------------------------------- | ---------------------------- |
| Item           | sku_code, barcode, name, brand, retail_price  | owner (all), cashier (limited), stocker (qty) |
| Customer       | name, phone, type_id, opening_balance         | owner, cashier               |
| Vendor         | name, phone, opening_balance                  | owner                        |
| CustomerType   | name, is_active                               | owner                        |
| Location       | name, rack, is_active                         | owner, stocker               |

## Adding a New Entity

1. Add types in `types.ts` (NewX, XUpdate, X interfaces)
2. Create `src/domain/{name}/api.ts` with invoke functions
3. Create `src/domain/{name}/{Name}List.tsx` component
4. Add Rust commands in `src-tauri/src/commands/{name}.rs`
5. Register commands in `src-tauri/src/lib.rs`
6. **Verify no breaking changes**: `pnpm exec tsc -b`

## Verification Checklist (Before Commit)

- [ ] `pnpm exec tsc -b` passes
- [ ] No changes to existing type signatures (or all consumers updated)
- [ ] All new UI uses shared components from `src/components/ui/`
- [ ] New entity has matching Rust commands
