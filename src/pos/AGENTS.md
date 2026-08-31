<!-- Parent: /AGENTS.md -->
# src/pos — Point of Sale

POS slice: sales, purchases (inward), day close, reports, held bills. Light slate theme.

## ⛔ CRITICAL RULES

1. **NEVER rebuild shared components — import from `src/components/ui/`.** This is the #1 source of bugs.
2. **NEVER modify `src/domain/types.ts` — this slice depends on it.** If you need POS-specific types, add them to `src/pos/types.ts`.
3. **NEVER use native HTML inputs for currency — use `MoneyInput` from `src/components/ui/`.**
4. **NEVER create inline loading states — use `Skeleton` or `SkeletonRow` from `src/components/ui/`.**
5. **NEVER create inline empty states — use `EmptyState` from `src/components/ui/`.**
6. **NEVER duplicate table patterns — use `DataTable` from `src/components/ui/`.**

## ⛔ NEVER Do These

- Create a new button — use `Button` from `src/components/ui/`
- Create a new badge — use `Badge` from `src/components/ui/`
- Create a new card — use `Card` from `src/components/ui/`
- Create a new search input — use `SearchInput` from `src/components/ui/`
- Create a new select dropdown — use `Select` from `src/components/ui/`
- Create a new date picker — use `DatePicker` from `src/components/ui/`
- Create a new metric display — use `MetricCard` from `src/components/ui/`
- Create a new status badge — use `StockStatusBadge` from `src/components/ui/`
- Create a new pagination — use `PaginationControls` from `src/components/ui/`
- Create a new download/export menu — use `DownloadMenu` from `src/components/ui/`
- Use `window.alert()` — use `toast` from `src/lib/feedback/`
- Use `console.log()` in production — use `sessionLog` from `src/lib/security/`

## Structure

```
├── PosLayout.tsx        Sub-tab layout (sales | inward | held | dayclose | reports)
├── api.ts               POS-specific API calls
├── types.ts             POS-specific types (SaleLine, DayClose, etc.)
├── print.ts             Invoice/bill printing logic
├── sales/               Sales page (bill creation, quotation toggle)
├── purchases/           Inward/purchase page
├── heldBills/           Held (parked) bills management
├── dayClose/            End-of-day close workflow
└── reports/             Daily sales, stock, outstanding reports
```

## Cross-Slice Dependencies

| This Slice Depends On | Source |
|------------------------|--------|
| `Item`, `Customer`, `Vendor` types | `src/domain/types.ts` |
| `listItems`, `lookupItem` | `src/domain/items/api.ts` |
| `listCustomers` | `src/domain/customers/api.ts` |
| `invoke` wrapper | `src/domain/ipc.ts` |
| Auth state | `src/lib/security/state.ts` |
| Money formatting | `src/lib/money.ts` |
| Toast feedback | `src/lib/feedback/` |

**If `src/domain/types.ts` changes, this slice may break.** Always check after domain modifications.

## Tabs

| Tab        | Default? | Purpose                              |
| ---------- | -------- | ------------------------------------ |
| `sales`    | Yes      | Create bills, convert quotations     |
| `inward`   | No       | Record purchase/inward entries       |
| `held`     | No       | View/resume/delete held bills        |
| `dayclose` | No       | End-of-day cash reconciliation       |
| `reports`  | No       | Daily sales, stock, outstanding      |

## Patterns

### Layout

`PosLayout.tsx` manages sub-tab state. Each tab renders a page component.
User info passed as props: `{ id, name, role }`.

### Sales Flow

1. Customer lookup (phone/name)
2. Add items (barcode scan or search)
3. Quantity + unit selection (unit/box conversion)
4. Apply discounts/promo prices
5. Hold bill (park) or complete sale
6. Print invoice

### Quotation Mode

Same sales screen, different `kind` field. Quotations can be converted to sales later.

### Day Close

1. View cash sales for the day
2. Enter opening balance
3. Trigger backup (gate check)
4. Close day → generates day close record

### Held Bills

- Bills saved with `status: "held"`
- Can be resumed (loaded back into sales) or deleted
- Listed in `heldBills/` page

## Key Types

```typescript
// Sale line item
interface SaleLine {
  item_id: number;
  qty: number;
  unit_price_paise: number;
  discount_paise: number;
  sell_unit: "unit" | "box";
}

// Day close record
interface DayClose {
  id: number;
  date: string;
  opening_balance: number;
  cash_sales: number;
  closed_by: number;
}
```

## Shared Components Checklist (MANDATORY)

Before creating ANY UI element in this slice:

- [ ] Check `src/components/ui/` for existing component
- [ ] Use `MoneyInput` for currency inputs (paise-aware)
- [ ] Use `MoneyStatic` for read-only currency display
- [ ] Use `DataTable` for item lists with sorting/pagination
- [ ] Use `SearchInput` for search with debounce
- [ ] Use `Skeleton`/`SkeletonRow` for loading states
- [ ] Use `EmptyState` for no-data/no-results
- [ ] Use `Section` for page section wrappers
- [ ] Use `Badge`/`StockStatusBadge` for status indicators
- [ ] Use `Button` for all action buttons
- [ ] Use `Select` for dropdowns
- [ ] Use `Card` for card containers
- [ ] Use `Field` for form field wrappers

## Adding a New POS Tab

1. Create `src/pos/{name}/{Name}Page.tsx`
2. Add tab type to `Tab` union in `PosLayout.tsx`
3. Add to `LABELS` map and tab nav
4. Add Rust commands in `src-tauri/src/commands/{name}.rs`
5. Register in `lib.rs` invoke_handler
6. **Import shared components** — never rebuild UI patterns

## Verification Checklist (Before Commit)

- [ ] `pnpm exec tsc -b` passes
- [ ] All UI uses shared components from `src/components/ui/`
- [ ] No new inline button/badge/card/input patterns
- [ ] Currency uses `MoneyInput`/`MoneyStatic` (not native inputs)
- [ ] Loading uses `Skeleton`/`SkeletonRow` (not inline spinners)
- [ ] Empty states use `EmptyState` (not inline messages)
