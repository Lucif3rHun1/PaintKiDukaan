#!/usr/bin/env node
// Validates schema_final.sql compiles against sqlite3 in-memory.
// Cross-platform (was bash — broke on Windows since `bash` isn't always available).
// Exits non-zero on syntax error so build/dev server stops early.
// Fails closed: a missing schema file or missing sqlite3 CLI is an error,
// not a skip. FTS5 DDL is validated as-is (no stripping) — the app depends
// on items_fts, so a host sqlite3 without FTS5 must fail here, not in prod.

const { spawnSync } = require("node:child_process");
const path = require("node:path");
const fs = require("node:fs");

const SCHEMA_FILE = path.join(
  __dirname,
  "..",
  "src-tauri",
  "src",
  "db",
  "schema_final.sql",
);

if (!fs.existsSync(SCHEMA_FILE)) {
  console.error(`FAIL: ${SCHEMA_FILE} not found.`);
  process.exit(1);
}

// Probe sqlite3. Windows resolves `sqlite3.exe` via PATHEXT automatically.
const probe = spawnSync("sqlite3", ["--version"], { stdio: "ignore" });
if (probe.error || probe.status !== 0) {
  console.error("FAIL: sqlite3 CLI not found — cannot validate schema.");
  console.error("Install for full validation:");
  console.error("  Windows: winget install SQLite.SQLite");
  console.error("  macOS:   brew install sqlite3");
  console.error("  Linux:   apt install sqlite3");
  process.exit(1);
}

process.stdout.write(`Checking ${path.basename(SCHEMA_FILE)}... `);

const sql = fs.readFileSync(SCHEMA_FILE, "utf8");

const result = spawnSync("sqlite3", [":memory:"], {
  input: "PRAGMA foreign_keys = OFF;\n" + sql,
  encoding: "utf8",
});

const realErrors = (result.stderr || "")
  .split("\n")
  .filter((l) => l && !/cannot commit - no transaction is active/.test(l));

if (result.status === 0 && realErrors.length === 0) {
  console.log("OK");
  console.log("All SQL schemas valid.");
} else {
  console.error("FAIL");
  console.error("SQL schema validation failed.");
  for (const line of realErrors) console.error(`  ${line}`);
  process.exit(1);
}
