# PaintKiDukaan Design System

Implementation contract for the Tauri desktop application. Runtime values live in `src/index.css` and are exposed through `tailwind.config.js`.

## 1. Direction

The product is a disciplined trade-counter instrument: stable dark navigation chrome around light, dense work surfaces. Its signature is **counter-depth**. Depth communicates workflow hierarchy, never decoration.

The three allowed depth levels are:

| Level | Purpose | Runtime treatment |
|---|---|---|
| `flat` | Dense tables, forms, inline sections | tonal or border separation, no shadow |
| `raised` | Totals, summaries, selected focal work | `surface-raised`, restrained inset highlight and 1px shadow |
| `overlay` | Menus, popovers, dialogs | `surface-overlay`, isolated shadow and scrim |

Do not add nested cards, automatic card entrance animation, or hover elevation to non-interactive surfaces.

## 2. Tokens

All colors are HSL channels and must be consumed through semantic utilities.

- Core: `background`, `foreground`, `card`, `popover`, `primary`, `secondary`, `muted`, `accent`, `border`, `input`, `ring`.
- Status: `success`, `warning`, `info`, `destructive`. Status always includes text or an accessible icon label; color is never the only signal.
- Domain identity: `page-blue`, `page-green`, `page-amber`, `page-purple`, `page-red`, `page-slate`.
- Surfaces: `surface-canvas`, `surface-panel`, `surface-sunken`, `surface-raised`, `surface-overlay`, `surface-selected`, `surface-risk`.
- Sidebar is dark in both themes to preserve stable chrome around the work area.

Raw palette classes in page code are debt. New code must use semantic tokens.

### Radius

- `xs` 4px: compact indicators.
- `sm` 6px: dense controls.
- `md` 8px: inputs and buttons.
- `lg` 12px: cards, sections, dialogs.
- `xl` 16px: exceptional large overlays only.
- Full radius is for badges and pills only.

### Spacing and dimensions

- Four-pixel base; use 4/6/8/12/16/20/24/32px.
- Page section gap: 12px.
- Standard control: 40px. Primary mobile actions: at least 44px.
- Compact table row: 36px. Interactive/touch row: 44px.
- Standard content max: 1280px; transaction/report surfaces may use 1536px.

## 3. Typography

- UI: native system stack defined in `src/index.css` and Tailwind.
- Data: native monospace stack with tabular figures.
- Page title: 24/30px semibold.
- Section title: 18/24px semibold.
- Body: 14/20px regular; emphasized body medium.
- Compact label/data: 12/16px. No UI text below 12px.
- Metric/total: 24/28px bold and `tabular-nums`.

Money, quantities, counters, dates in columns, and changing metrics use tabular figures.

## 4. Motion

- Durations: instant 80ms, fast 120ms, normal 180ms, slow 240ms.
- Easing: standard, enter, and exit tokens only. No bounce or elastic easing.
- Animate only transform, opacity, and filter.
- Press feedback may use `scale(.98)` for 80–120ms.
- Menus/popovers use opacity plus at most 2px translation.
- Dialog entry may use opacity plus `.98 → 1`; exit is faster.
- No page reveal choreography or non-interactive card motion.
- Reduced motion converts movement to instant state changes or brief opacity-only feedback.
- Input remains available throughout transitions.

## 5. Responsive behavior

- 375–767: one readable column, 44px primary targets, no viewport horizontal scroll.
- 768–1023: compact navigation chrome; two-column forms only when labels and controls remain readable.
- 1024–1279: navigation rail; transaction summary stays beside work where practical.
- 1280+: expanded navigation; POS may use a 2:1 work/summary split.

Tables preserve identity and action columns. Secondary data moves to row detail instead of shrinking below 12px. Dialogs own their internal scroll and keep actions visible. POS keeps search/cart first and totals/completion visible.

## 6. Primitive contract

Use `src/components/ui` before creating page-local UI. Existing public aliases remain compatible during this program.

- Interactive primitives expose applicable default, hover, focus-visible, active, filled, invalid, disabled, loading, and keyboard states.
- Overlays prove Escape, focus containment/restoration, collision handling, and reduced motion.
- Data surfaces prove loading, populated, empty, error/retry, selection, sorting/grouping/pagination where supported, long content, and role-hidden fields.
- Feedback surfaces pair semantic color with text or accessible iconography.
- Skeleton geometry matches loaded content.

## 7. Workflow hierarchy

- Security: fastest possible successful access. Decoration and motion never add a step or delay.
- POS: keyboard/scanner first; totals and next actions dominate; costly actions keep guardrails adjacent.
- Catalog and parties: dense, restrained work areas; depth marks summary, selection, edit focus, and overlays.
- Operations: initial viewport answers current state, material risk, and next action.
- Dashboard: follows final primitives and backend ACLs; it does not define a separate visual language.

## 8. Accessibility

- Visible semantic focus indicator on every interactive element.
- Primary mobile actions are at least 44×44px.
- Text and controls meet WCAG AA contrast.
- Status is never color-only.
- Labels, descriptions, errors, live regions, heading order, and landmarks remain programmatic.
- Keyboard/scanner workflows retain DOM order, refs, shortcut scope, and focus restoration.

## 9. Anti-slop constraints

No colored side stripes, decorative grids, general glassmorphism, gradient text, emoji icons, identical metric walls, nested cards, oversized empty-state art, tiny uppercase eyebrows, arbitrary z-indexes, `transition-all`, layout animation, or motion that delays work.

## 10. Verification and accepted debt

`docs/VISUAL_QA_MATRIX.md` defines applicable browser and Tauri evidence per surface. Shared primitives must pass their showcase gate before page waves begin.

Accepted temporary debt:

- Legacy `.btn` and `.btn-primary` remain only for existing consumers; they are semantic and must not be used by new code.
- Existing raw palette classes outside a touched wave are migrated when that surface is redesigned, not through a blind global replacement.
- Data lists use 36px rows at 768px and wider (the DataList default), although a row opens its record and §2 asks 44px for interactive rows: dense lists are the work surface and every row is a full-width target reachable by keyboard. Below 768px rows are 44px.

Loading: `boneyard-js` is removed. A lazy route chunk shows the shell's `RouteFallback` skeleton; inside a page, the shared skeleton primitives own each region's loading state. No skeleton gates a whole page on one query (such as the KPI summary).

Any new divergence requires a documented reason here.
