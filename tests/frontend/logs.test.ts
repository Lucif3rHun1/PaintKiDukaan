import { describe, expect, it } from "vitest";

import { groupProblems, logCommand } from "../../src/shell/lib/logs";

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
