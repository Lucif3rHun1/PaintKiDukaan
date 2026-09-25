import { useCallback, useEffect, useState } from "react";

/** Last query each page wrote, so an in-app Back link can return to it filtered. */
const lastQuery = new Map<string, string>();

const hashPath = () => window.location.hash.split("?")[0];

function readQuery<T extends Record<string, string>>(defaults: T): T {
  const params = new URLSearchParams(window.location.hash.split("?")[1] ?? "");
  const out: Record<string, string> = { ...defaults };
  for (const key of Object.keys(defaults)) out[key] = params.get(key) ?? defaults[key];
  return out as T;
}

/**
 * Page filters kept in the hash query (`#/sales?kind=final`), so Back from a
 * detail page lands on the same filtered list. Only non-default values are
 * written, with replaceState, so filtering never adds history entries.
 */
export function useHashQuery<T extends Record<string, string>>(defaults: T): [T, (patch: Partial<T>) => void] {
  const [path] = useState(hashPath);
  const [initial] = useState(defaults);
  const [query, setQuery] = useState(() => readQuery(initial));

  useEffect(() => {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(query)) if (value !== initial[key]) params.set(key, value);
    const qs = params.toString();
    lastQuery.set(path, qs);
    const write = () => {
      const next = qs ? `${path}?${qs}` : path;
      if (hashPath() === path && window.location.hash !== next) window.history.replaceState(null, "", next);
    };
    write();
    // Re-opening the same page from the nav drops the query; the filters stay, so put it back.
    window.addEventListener("hashchange", write);
    return () => window.removeEventListener("hashchange", write);
  }, [path, initial, query]);

  const update = useCallback((patch: Partial<T>) => {
    setQuery((current) => {
      const next = { ...current, ...patch };
      return Object.keys(next).some((key) => next[key] !== current[key]) ? next : current;
    });
  }, []);

  return [query, update];
}

/** `path` plus the query its list page last wrote, e.g. `#/sales?unpaid=1`. */
export function withLastQuery(path: string): string {
  const qs = lastQuery.get(path);
  return qs ? `${path}?${qs}` : path;
}
