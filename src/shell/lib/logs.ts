import type { LogEntry } from "./ipc";

/** `cid=…` (IPC error lines, DB lines) or `[cid:…]` (log_frontend prefix). */
export const CID_PATTERN = /\bcid[=:]([\w-]+)/;

/** Routine transaction lines (`[DB] BEGIN …`, `[DB] COMMIT …`); ROLLBACK and failed COMMIT stay visible. */
export function isTxRoutine(entry: Pick<LogEntry, "level" | "message">): boolean {
  return (
    entry.level === "INFO" &&
    /^\[DB\] (BEGIN|COMMIT) /.test(entry.message) &&
    !/\bfailed\b/.test(entry.message)
  );
}

export interface LogFilter {
  showTxRoutine: boolean;
  level: string;
  search: string;
}

/** Defaults match everything: routine lines visible, all levels, empty search. */
export const DEFAULT_LOG_FILTER: LogFilter = { showTxRoutine: true, level: "all", search: "" };

/** The All-entries predicate used by AdminLogs: empty search matches all. */
export function filterLogEntries(entries: readonly LogEntry[], filter: LogFilter): LogEntry[] {
  const needle = filter.search.trim().toLowerCase();
  return entries.filter(
    (entry) =>
      (filter.showTxRoutine || !isTxRoutine(entry)) &&
      (filter.level === "all" || entry.level === filter.level) &&
      (!needle || entry.message.toLowerCase().includes(needle)),
  );
}

/** The command an `[IPC:ERR] cmd=… cid=…` line failed in; null for other lines. */
export function logCommand(message: string): string | null {
  return /\bcmd=([\w:.-]+)/.exec(message)?.[1] ?? null;
}

export interface LogProblem {
  /** null groups the ERROR lines that name no command. */
  command: string | null;
  count: number;
  last: LogEntry;
}

/** ERROR lines grouped by command, most repeated first; `last` is the latest line of each group. */
export function groupProblems(entries: readonly LogEntry[]): LogProblem[] {
  const groups = new Map<string | null, LogProblem>();
  for (const entry of entries) {
    if (entry.level !== "ERROR") continue;
    const command = logCommand(entry.message);
    const group = groups.get(command);
    if (group) {
      group.count += 1;
      group.last = entry;
    } else {
      groups.set(command, { command, count: 1, last: entry });
    }
  }
  return [...groups.values()].sort((a, b) => b.count - a.count);
}
