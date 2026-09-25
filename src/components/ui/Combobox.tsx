import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { Search } from "lucide-react";
import { cn } from "./cn";

interface ListboxNavOptions<T> {
  /** Id of the input; the listbox and options derive theirs from it. */
  id: string;
  query: string;
  /** Rows in order. Reset to the first pickable row whenever `query` changes. */
  options: readonly T[];
  /** Whether the open list has anything to show (rows, "Searching…", "No X match"). */
  hasContent: boolean;
  onPick: (option: T) => void;
  isDisabled?: (option: T) => boolean;
  /**
   * Enter first asks for an exact match on the typed text (a scanned barcode or
   * SKU), so scan-and-Enter works before the search results arrive. No match
   * falls back to the highlighted row; a row the user arrowed to always wins.
   */
  resolveExact?: (query: string) => Promise<T | null | undefined>;
}

/**
 * The one keyboard model for a search input with a listbox: ArrowUp/Down,
 * Home/End move the highlight, Enter picks, Esc closes (and stops there, so the
 * page's Esc = back or a dialog's Esc = close doesn't also fire).
 */
export function useListboxNav<T>({ id, query, options, hasContent, onPick, isDisabled, resolveExact }: ListboxNavOptions<T>) {
  const [open, setOpen] = useState(false);
  // -1 = "the first pickable row", so a new result set highlights something usable.
  const [active, setActive] = useState(-1);
  const pendingRef = useRef(false);
  useEffect(() => setActive(-1), [query]);

  const firstPickable = Math.max(0, options.findIndex((o) => !isDisabled?.(o)));
  const activeIndex = options.length === 0 ? -1 : active < 0 ? firstPickable : Math.min(active, options.length - 1);
  const expanded = open && hasContent;
  const listboxId = `${id}-listbox`;
  const optionId = (i: number) => `${id}-option-${i}`;

  useEffect(() => {
    if (expanded && activeIndex >= 0) {
      document.getElementById(`${id}-option-${activeIndex}`)?.scrollIntoView?.({ block: "nearest" });
    }
  }, [expanded, activeIndex, id]);

  function pick(option: T) {
    if (isDisabled?.(option)) return;
    setOpen(false);
    onPick(option);
  }

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Escape") {
      if (!expanded) return;
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
      return;
    }
    if (e.key === "Enter") {
      const highlighted = expanded && activeIndex >= 0 ? options[activeIndex] : undefined;
      const code = query.trim();
      if (resolveExact && code && (active < 0 || !highlighted)) {
        e.preventDefault();
        if (pendingRef.current) return;
        pendingRef.current = true;
        void resolveExact(code)
          .catch(() => null)
          .then((exact) => {
            pendingRef.current = false;
            // An exact match wins even when disabled: a scanned out-of-stock item must not pick another row.
            const choice = exact ?? highlighted;
            if (choice) pick(choice);
          });
        return;
      }
      if (!highlighted || isDisabled?.(highlighted)) return;
      e.preventDefault();
      pick(highlighted);
      return;
    }
    if (options.length === 0) return;
    const last = options.length - 1;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (expanded) setActive(Math.min(activeIndex + 1, last));
      setOpen(true);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive(Math.max(activeIndex - 1, 0));
    } else if (expanded && e.key === "Home") {
      e.preventDefault();
      setActive(0);
    } else if (expanded && e.key === "End") {
      e.preventDefault();
      setActive(last);
    }
  }

  return { open, setOpen, setActive, activeIndex, expanded, listboxId, optionId, pick, onKeyDown };
}

export interface ComboboxProps<T> {
  /** Id of the input; the listbox and options derive theirs from it. */
  id: string;
  /** Accessible name of the input and listbox. */
  label: string;
  placeholder?: string;
  query: string;
  onQueryChange: (query: string) => void;
  /** Every pickable row, in order. "No X" / "+ Add …" rows are options too, so the keyboard reaches them. */
  options: readonly T[];
  optionKey: (option: T) => string | number;
  renderOption: (option: T) => ReactNode;
  onPick: (option: T) => void;
  /** Shown dimmed; the keyboard and clicks skip it. */
  isOptionDisabled?: (option: T) => boolean;
  resolveExact?: (query: string) => Promise<T | null | undefined>;
  /** Shown under the options: searching, "No X match", or an error with Retry. */
  status?: ReactNode;
}

/** A search input with a keyboard-driven listbox; the keys live in useListboxNav. */
export function Combobox<T>({
  id,
  label,
  placeholder,
  query,
  onQueryChange,
  options,
  optionKey,
  renderOption,
  onPick,
  isOptionDisabled,
  resolveExact,
  status,
}: ComboboxProps<T>) {
  const nav = useListboxNav({
    id,
    query,
    options,
    hasContent: options.length > 0 || status != null,
    onPick,
    isDisabled: isOptionDisabled,
    resolveExact,
  });

  return (
    <div className="relative">
      <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
      <input
        id={id}
        type="text"
        role="combobox"
        aria-label={label}
        aria-autocomplete="list"
        aria-expanded={nav.expanded}
        aria-controls={nav.listboxId}
        aria-activedescendant={nav.expanded && nav.activeIndex >= 0 ? nav.optionId(nav.activeIndex) : undefined}
        placeholder={placeholder}
        value={query}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => {
          onQueryChange(e.target.value);
          nav.setOpen(true);
        }}
        onFocus={() => nav.setOpen(true)}
        onBlur={() => nav.setOpen(false)}
        onKeyDown={nav.onKeyDown}
        className="input h-10 w-full pl-9 pr-3"
      />
      {nav.expanded ? (
        // mousedown would blur the input (closing the list) before the click lands.
        <div
          onMouseDown={(e) => e.preventDefault()}
          className="surface-overlay absolute z-50 mt-1 max-h-72 w-full overflow-auto rounded-lg border border-border shadow-overlay"
        >
          {options.length > 0 ? (
            <ul id={nav.listboxId} role="listbox" aria-label={label}>
              {options.map((option, i) => {
                const disabled = isOptionDisabled?.(option) ?? false;
                return (
                  <li
                    key={optionKey(option)}
                    id={nav.optionId(i)}
                    role="option"
                    aria-selected={i === nav.activeIndex}
                    aria-disabled={disabled || undefined}
                    onClick={() => nav.pick(option)}
                    onMouseEnter={() => nav.setActive(i)}
                    className={cn(
                      "px-3 py-2 text-sm",
                      disabled ? "cursor-not-allowed opacity-60" : "cursor-pointer",
                      i === nav.activeIndex && "bg-muted",
                    )}
                  >
                    {renderOption(option)}
                  </li>
                );
              })}
            </ul>
          ) : null}
          {status}
        </div>
      ) : null}
    </div>
  );
}
