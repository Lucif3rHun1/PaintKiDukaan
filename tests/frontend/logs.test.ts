import { describe, expect, it } from "vitest";

import {
  DEFAULT_LOG_FILTER,
  filterLogEntries,
  groupProblems,
  isTxRoutine,
  logCommand,
} from "../../src/shell/lib/logs";

const line = (level: string, message: string, timestamp = "2026-09-24 18:31:58") => ({ level, message, timestamp });

describe("groupProblems", () => {
  it("groups ERROR lines by command, most repeated first, keeping the latest line", () => {
    const problems = groupProblems([
      line("ERROR", "[cid:a] [IPC:ERR] cmd=get_setting cid=a unauthorized", "t1"),
      line("WARN", "[DB] ROLLBACK cid=b tables=4"),
      line("ERROR", "[IPC:ERR] cmd=master_health cid=c boom", "t2"),
      line("ERROR", "[IPC:ERR] cmd=get_setting cid=d denied", "t3"),
      line("ERROR", "panicked at src/db.rs", "t4"),
    ]);
    expect(problems.map((p) => [p.command, p.count, p.last.timestamp])).toEqual([
      ["get_setting", 2, "t3"],
      ["master_health", 1, "t2"],
      [null, 1, "t4"],
    ]);
  });

  it("reads the command only from cmd=", () => {
    expect(logCommand("[IPC:ERR] cmd=cmd_stock_health_summary cid=x {}")).toBe("cmd_stock_health_summary");
    expect(logCommand("[DB] ROLLBACK cid=0b97")).toBeNull();
  });
});

describe("filterLogEntries", () => {
  const begin = line("INFO", "[DB] BEGIN cid=abc tables=42");
  const commit = line("INFO", "[DB] COMMIT cid=abc tables=42");
  const beginImmediate = line("INFO", "[DB] BEGIN IMMEDIATE cid=def tables=42");
  const info = line("INFO", "=== PKB session started ===");
  const err = line("ERROR", "[IPC:ERR] cmd=get_setting cid=xyz denied");

  it("default filter matches everything, including routine BEGIN/COMMIT lines", () => {
    const entries = [begin, commit, beginImmediate, info, err];
    expect(filterLogEntries(entries, DEFAULT_LOG_FILTER)).toEqual(entries);
  });

  it("hiding routine lines keeps ROLLBACK and failed COMMIT visible", () => {
    const rollback = line("WARN", "[DB] ROLLBACK cid=abc tables=42");
    const failed = line("INFO", "[DB] COMMIT failed cid=abc: busy");
    const filtered = filterLogEntries([begin, commit, rollback, failed, info], {
      ...DEFAULT_LOG_FILTER,
      showTxRoutine: false,
    });
    expect(filtered).toEqual([rollback, failed, info]);
  });

  it("empty or blank search matches all messages", () => {
    const entries = [info, err];
    expect(filterLogEntries(entries, { ...DEFAULT_LOG_FILTER, search: "" })).toEqual(entries);
    expect(filterLogEntries(entries, { ...DEFAULT_LOG_FILTER, search: "   " })).toEqual(entries);
  });

  it("search is case-insensitive and level still applies", () => {
    const entries = [info, err];
    expect(filterLogEntries(entries, { ...DEFAULT_LOG_FILTER, search: "pkb SESSION" })).toEqual([info]);
    expect(filterLogEntries(entries, { ...DEFAULT_LOG_FILTER, level: "ERROR" })).toEqual([err]);
    expect(filterLogEntries(entries, { ...DEFAULT_LOG_FILTER, level: "ERROR", search: "session" })).toEqual([]);
  });

  it("isTxRoutine only flags successful INFO BEGIN/COMMIT lines", () => {
    expect(isTxRoutine(begin)).toBe(true);
    expect(isTxRoutine(commit)).toBe(true);
    expect(isTxRoutine(beginImmediate)).toBe(true);
    expect(isTxRoutine(line("WARN", "[DB] ROLLBACK cid=abc tables=42"))).toBe(false);
    expect(isTxRoutine(line("INFO", "[DB] COMMIT failed cid=abc: busy"))).toBe(false);
    expect(isTxRoutine(line("DEBUG", "[DB] BEGIN cid=abc tables=42"))).toBe(false);
  });
});
