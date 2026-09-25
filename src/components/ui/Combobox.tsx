import { type KeyboardEvent, type ReactNode, useEffect, useState } from "react";
import { Search } from "lucide-react";
import { cn } from "./cn";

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
  /** Shown under the options: searching, "No X match", or an error with Retry. */
  status?: ReactNode;
}

/**
 * A search input with a keyboard-driven listbox (ArrowUp/Down, Home/End,
 * Enter picks, Esc closes). Same keys and roles as ItemSearchInput.
 */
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
  status,
}: ComboboxProps<T>) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const activeIndex = Math.min(active, options.length - 1);
  const listboxId = `${id}-listbox`;
  const optionId = (i: number) => `${id}-option-${i}`;
  const showList = open && (options.length > 0 || status != null);

  useEffect(() => {
    if (showList && activeIndex >= 0) {
      document.getElementById(`${id}-option-${activeIndex}`)?.scrollIntoView?.({ block: "nearest" });
    }
  }, [showList, activeIndex, id]);

  function pick(option: T) {
    setOpen(false);
    onPick(option);
  }

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Escape") {
      if (!open) return;
      e.preventDefault();
      // Esc closes the list only; it must not also reach the page's Esc = back.
      e.stopPropagation();
      setOpen(false);
      return;
    }
    if (options.length === 0) return;
    const last = options.length - 1;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (open) setActive(Math.min(activeIndex + 1, last));
      setOpen(true);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive(Math.max(activeIndex - 1, 0));
    } else if (open && e.key === "Home") {
      e.preventDefault();
      setActive(0);
    } else if (open && e.key === "End") {
      e.preventDefault();
      setActive(last);
    } else if (open && e.key === "Enter") {
      e.preventDefault();
      pick(options[activeIndex]);
    }
  }

  return (
    <div className="relative">
      <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
      <input
        id={id}
        type="text"
        role="combobox"
        aria-label={label}
        aria-autocomplete="list"
        aria-expanded={showList}
        aria-controls={listboxId}
        aria-activedescendant={showList && activeIndex >= 0 ? optionId(activeIndex) : undefined}
        placeholder={placeholder}
        value={query}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => {
          onQueryChange(e.target.value);
          setActive(0);
          setOpen(true);
        }}
        onFocus={() => setOpen(true)}
        onBlur={() => setOpen(false)}
        onKeyDown={onKeyDown}
        className="input h-10 w-full pl-9 pr-3"
      />
      {showList ? (
        // mousedown would blur the input (closing the list) before the click lands.
        <div
          onMouseDown={(e) => e.preventDefault()}
          className="surface-overlay absolute z-50 mt-1 max-h-72 w-full overflow-auto rounded-lg border border-border shadow-overlay"
        >
          {options.length > 0 ? (
            <ul id={listboxId} role="listbox" aria-label={label}>
              {options.map((option, i) => (
                <li
                  key={optionKey(option)}
                  id={optionId(i)}
                  role="option"
                  aria-selected={i === activeIndex}
                  onClick={() => pick(option)}
                  onMouseEnter={() => setActive(i)}
                  className={cn("cursor-pointer px-3 py-2 text-sm", i === activeIndex && "bg-muted")}
                >
                  {renderOption(option)}
                </li>
              ))}
            </ul>
          ) : null}
          {status}
        </div>
      ) : null}
    </div>
  );
}
