#!/usr/bin/env node
// Local pre-push gate: replicates the CI blocking jobs (.github/workflows/ci.yml)
// in one command so failures flag locally before push.
//   pnpm pre-push
// Blocking (fail fast, same as CI): typecheck, lint, check:sql, vite build,
// vitest, cargo check, cargo test (antitamper lib, lib+tests, isolated-HOME
// destructive suite), cargo clippy -D warnings.
// Reporting only (warn, never fail — CI audit job is continue-on-error):
// pnpm audit, cargo audit.
// The CI build job does a full per-OS Tauri bundle; locally `pnpm build`
// (tsc -b + vite build) is the proxy — the native bundle is CI's job.

const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const CARGO_ENV = { ...process.env, TAURI_UPDATER_PUBKEY: "dGVzdA==" };

let failed = null;

function step(name, cmd, args, opts = {}) {
  process.stdout.write(`\n### ${name}\n`);
  process.stdout.write(`$ ${cmd} ${args.join(" ")}\n`);
  const res = spawnSync(cmd, args, {
    cwd: ROOT,
    stdio: "inherit",
    shell: process.platform === "win32",
    ...opts,
  });
  if (res.status !== 0) {
    console.error(`\nFAIL: ${name} (exit ${res.status}) — fix before pushing.`);
    process.exit(res.status ?? 1);
  }
  console.log(`ok: ${name}`);
}

function reportOnly(name, cmd, args, opts = {}) {
  process.stdout.write(`\n### ${name} (reporting only)\n`);
  process.stdout.write(`$ ${cmd} ${args.join(" ")}\n`);
  const res = spawnSync(cmd, args, {
    cwd: ROOT,
    stdio: "inherit",
    shell: process.platform === "win32",
    ...opts,
  });
  if (res.status !== 0) {
    console.warn(`WARN: ${name} reported findings (exit ${res.status}) — not gating, CI audit job is continue-on-error.`);
  } else {
    console.log(`ok: ${name}`);
  }
}

// Fast frontend gates first (same order as CI typecheck job).
step("pnpm typecheck", "pnpm", ["typecheck"]);
step("pnpm lint", "pnpm", ["lint"]);
step("pnpm check:sql", "pnpm", ["check:sql"]);

// Frontend unit tests, then the production bundle (proxy for CI's Tauri build).
step("pnpm test", "pnpm", ["test"]);
step("pnpm build", "pnpm", ["build"]);

// Rust gates (same order as CI rust-check job).
step("cargo check", "cargo", ["check"], { env: CARGO_ENV });
step("cargo test (antitamper lib)", "cargo", ["test", "--features", "antitamper", "--lib"], { env: CARGO_ENV });
step("cargo test (lib + tests)", "cargo", ["test", "--lib", "--tests"], { env: CARGO_ENV });

// Destructive-policy suite: #[ignore]d on purpose, refuses to run unless HOME
// points inside the system temp dir. Unix-only (mktemp/HOME); CI runs it on
// ubuntu, Windows dev machines skip with a warning.
if (process.platform === "win32") {
  console.warn("\nSKIP: isolated-HOME destructive suite (Unix-only; CI covers it).");
} else {
  const isoHome = fs.mkdtempSync(path.join(os.tmpdir(), "pkb-prepush-home."));
  console.log(`\nisolated HOME: ${isoHome}`);
  step(
    "cargo test (isolated HOME - destructive suite)",
    "cargo",
    ["test", "--lib", "--test", "rust", "--", "--ignored", "--test-threads=1"],
    {
      env: {
        ...CARGO_ENV,
        HOME: isoHome,
        RUSTUP_HOME: process.env.RUSTUP_HOME ?? path.join(process.env.HOME ?? os.homedir(), ".rustup"),
        CARGO_HOME: process.env.CARGO_HOME ?? path.join(process.env.HOME ?? os.homedir(), ".cargo"),
        XDG_DATA_HOME: path.join(isoHome, ".local", "share"),
      },
    },
  );
}

step("cargo clippy", "cargo", ["clippy", "--all-targets", "--", "-D", "warnings"], { env: CARGO_ENV });

// Audits report only — mirrors CI (audit job is continue-on-error).
reportOnly("pnpm audit", "pnpm", ["audit", "--audit-level=high"]);
reportOnly("cargo audit", "cargo", ["audit"], { env: CARGO_ENV });

console.log("\nALL PRE-PUSH GATES PASSED");
