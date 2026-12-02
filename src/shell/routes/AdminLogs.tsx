import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import {
  Badge,
  Button,
  DataTable,
  EmptyState,
  LoadError,
  PageHeader,
  SearchInput,
  Select,
  SkeletonRow,
  TabsLegacy,
  type LegacyColumnDef,
} from "../../components/ui";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { ipc, type LogEntry } from "../lib/ipc";
import { CID_PATTERN, DEFAULT_LOG_FILTER, filterLogEntries, groupProblems, type LogProblem } from "../lib/logs";

const LINES = 500;

const LEVEL_OPTIONS = [
  { value: "all", label: "All levels" },
  { value: "ERROR", label: "Error" },
  { value: "WARN", label: "Warn" },
  { value: "INFO", label: "Info" },
  { value: "DEBUG", label: "Debug" },
  { value: "TRACE", label: "Trace" },
];

type LogsTab = "problems" | "all";

export function AdminLogs() {
  // null until the owner picks a tab: Problems first whenever there are any.
  const [tab, setTab] = useState<LogsTab | null>(null);
  const [level, setLevel] = useState("all");
  const [search, setSearch] = useState("");
  const [showTxRoutine, setShowTxRoutine] = useState(DEFAULT_LOG_FILTER.showTxRoutine);

  const logs = useQuery({
    queryKey: ["adminLogs"],
    queryFn: () => ipc.readSessionLogs(LINES),
  });

  useShortcut({ key: "F5", scope: "page", description: "Refresh logs", onMatch: () => void logs.refetch() });
  useFocusShortcut({ key: "/", selector: "#logs-search", description: "Search logs" });

  const entries = logs.data ?? [];
  const problems = groupProblems(entries);
  const levelCount = (lvl: string) => entries.filter((entry) => entry.level === lvl).length;
  const activeTab = tab ?? (problems.length > 0 ? "problems" : "all");
  const filtered = filterLogEntries(entries, { showTxRoutine, level, search });

  function showAll(query: string, nextLevel = "all") {
    setSearch(query);
    setLevel(nextLevel);
    setTab("all");
  }

  const problemColumns: LegacyColumnDef<LogProblem>[] = [
    {
      header: "Command",
      id: "command",
      cell: (problem) => (
        <Button
          type="button"
          variant="link"
          size="xs"
          className="h-auto px-0 font-mono"
          onClick={() => (problem.command ? showAll(problem.command) : showAll("", "ERROR"))}
        >
          {problem.command ?? "Other errors"}
        </Button>
      ),
    },
    { header: "Count", id: "count", align: "right", width: "80px", cell: (problem) => problem.count },
    {
      header: "Last seen",
      id: "last-seen",
      width: "180px",
      cell: (problem) => <span className="font-mono text-xs text-muted-foreground">{problem.last.timestamp}</span>,
    },
    {
      header: "Last message",
      id: "message",
      cell: (problem) => <span className="line-clamp-2 break-all text-xs">{problem.last.message}</span>,
    },
  ];

  const entryColumns: LegacyColumnDef<LogEntry>[] = [
    {
      header: "Time",
      id: "timestamp",
      width: "180px",
      cell: (row) => <span className="font-mono text-xs text-muted-foreground">{row.timestamp}</span>,
    },
    { header: "Level", id: "level", width: "80px", cell: (row) => <LevelBadge level={row.level} /> },
    {
      header: "Message",
      id: "message",
      cell: (row) => <LogMessage message={row.message} onCid={(cid) => showAll(cid)} />,
    },
  ];

  return (
    <div className="space-y-3">
      <PageHeader
        title="Logs"
        description={
          logs.data
            ? `Last ${LINES} lines of today's log · ${levelCount("ERROR")} errors · ${levelCount("WARN")} warnings`
            : `Last ${LINES} lines of today's log`
        }
        actions={
          <Button type="button" variant="secondary" icon={RefreshCw} shortcut="F5" loading={logs.isFetching} onClick={() => void logs.refetch()}>
            Refresh
          </Button>
        }
      />

      {logs.error ? (
        <LoadError error={logs.error} title="Couldn't load logs" onRetry={() => void logs.refetch()} />
      ) : logs.isPending ? (
        <SkeletonRow count={8} />
      ) : (
        <>
          <TabsLegacy
            ariaLabel="Log views"
            value={activeTab}
            onChange={setTab}
            items={[
              { id: "problems", label: "Problems", badge: problems.length },
              { id: "all", label: "All entries", badge: entries.length },
            ]}
          />
          {activeTab === "problems" ? (
            <DataTable
              data={problems}
              columns={problemColumns}
              keyExtractor={(problem) => problem.command ?? ""}
              stickyHeader
              emptyState={<EmptyState title="No errors" description={`None of the last ${LINES} log lines is an error.`} />}
            />
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <SearchInput
                  id="logs-search"
                  value={search}
                  onChange={setSearch}
                  placeholder="Search text, cid or cmd  ( / )"
                  ariaLabel="Search logs"
                  className="min-w-64 flex-1"
                />
                <Select
                  options={LEVEL_OPTIONS}
                  value={level}
                  onChange={(e) => setLevel(e.target.value)}
                  size="sm"
                  className="w-36"
                  aria-label="Filter by log level"
                />
                <label className="flex items-center gap-2 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={showTxRoutine}
                    onChange={(e) => setShowTxRoutine(e.target.checked)}
                    className="size-4 accent-primary focus-visible:ring-2 focus-visible:ring-ring/40"
                  />
                  Show BEGIN/COMMIT lines
                </label>
              </div>
              <DataTable
                data={filtered}
                columns={entryColumns}
                keyExtractor={(row, i) => `${row.timestamp}-${i}`}
                stickyHeader
                emptyState={<EmptyState title="No matching entries" description="Clear the search or pick another level." />}
              />
            </>
          )}
        </>
      )}
    </div>
  );
}

/** The message with its cid as a button that filters to every line of that operation. */
function LogMessage({ message, onCid }: { message: string; onCid: (cid: string) => void }) {
  const match = CID_PATTERN.exec(message);
  if (!match) return <span className="whitespace-pre-wrap break-all text-xs">{message}</span>;
  return (
    <span className="whitespace-pre-wrap break-all text-xs">
      {message.slice(0, match.index)}
      <button type="button" className="font-mono text-primary hover:underline" onClick={() => onCid(match[1])} title="Show every line of this operation">
        {match[0]}
      </button>
      {message.slice(match.index + match[0].length)}
    </span>
  );
}

function LevelBadge({ level }: { level: string }) {
  const variant = level === "ERROR" ? "danger" : level === "WARN" ? "warning" : level === "DEBUG" || level === "TRACE" ? "muted" : "info";
  return <Badge variant={variant}>{level}</Badge>;
}
