#!/usr/bin/env node
// Local pre-push gate: executes gates.json (the same manifest CI mirrors)
// so failures flag locally before push.
//   pnpm pre-push            run all gates, collect every failure, exit 1 at end
//   node scripts/pre-push.cjs --list      print gate names without running
//   node scripts/pre-push.cjs --dry-run   print commands without running
// Blocking steps fail the push; report-only steps (pnpm/cargo audit) warn,
// mirroring the CI audit job (continue-on-error).

const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const GATES_FILE = path.join(ROOT, "gates.json");
const CARGO_ENV = { ...process.env, TAURI_UPDATER_PUBKEY: "dGVzdA==" };

const gates = JSON.parse(fs.readFileSync(GATES_FILE, "utf8"));
const failures = [];

function runStep(step) {
  const cwd = step.workdir ? path.join(ROOT, step.workdir) : ROOT;
  process.stdout.write(`\n### ${step.name}\n`);
  process.stdout.write(`$ ${step.cmd} ${(step.args || []).join(" ")}\n`);
  const env =
    step.workdir === "src-tauri" || step.cmd === "cargo" ? { ...CARGO_ENV } : undefined;
  let opts = { cwd, stdio: "inherit", shell: process.platform === "win32" };
  if (env) opts.env = env;
  if (step.timeoutMinutes) opts.timeout = step.timeoutMinutes * 60 * 1000;
  if (step.isolatedHome) {
    const isoHome = fs.mkdtempSync(path.join(os.tmpdir(), "pkb-prepush-home."));
    console.log(`isolated HOME: ${isoHome}`);
    opts.env = {
      ...(opts.env ?? process.env),
      HOME: isoHome,
      RUSTUP_HOME: process.env.RUSTUP_HOME ?? path.join(process.env.HOME ?? os.homedir(), ".rustup"),
      CARGO_HOME: process.env.CARGO_HOME ?? path.join(process.env.HOME ?? os.homedir(), ".cargo"),
      XDG_DATA_HOME: path.join(isoHome, ".local", "share"),
    };
  }
  const res = spawnSync(step.cmd, step.args || [], opts);
  if (res.error || res.status !== 0) {
    failures.push(step.name);
    console.error(`\nFAIL: ${step.name} (exit ${res.status ?? res.error}) — recorded, continuing.`);
  } else {
    console.log(`ok: ${step.name}`);
  }
}

function reportOnly(step) {
  const cwd = step.workdir ? path.join(ROOT, step.workdir) : ROOT;
  process.stdout.write(`\n### ${step.name} (reporting only)\n`);
  process.stdout.write(`$ ${step.cmd} ${(step.args || []).join(" ")}\n`);
  const res = spawnSync(step.cmd, step.args || [], {
    cwd,
    stdio: "inherit",
    shell: process.platform === "win32",
    ...(step.cmd === "cargo" ? { env: CARGO_ENV } : {}),
    ...(step.timeoutMinutes ? { timeout: step.timeoutMinutes * 60 * 1000 } : {}),
  });
  if (res.status !== 0) {
    console.warn(`WARN: ${step.name} reported findings (exit ${res.status}) — not gating, CI audit job is continue-on-error.`);
  } else {
    console.log(`ok: ${step.name}`);
  }
}

const argv = process.argv.slice(2);
if (argv.includes("--list")) {
  for (const s of [...gates.blocking, ...gates.reportOnly]) console.log(s.name);
  process.exit(0);
}
if (argv.includes("--dry-run") || argv.includes("--dry")) {
  for (const s of [...gates.blocking, ...gates.reportOnly]) {
    console.log(`### ${s.name}\n$ ${s.cmd} ${(s.args || []).join(" ")}`);
  }
  process.exit(0);
}

// Fast frontend gates first (same order as CI typecheck job).
for (const step of gates.blocking) {
  if (step.unixOnly && process.platform === "win32") {
    console.warn(`\nSKIP: ${step.name} (Unix-only; CI covers it).`);
    continue;
  }
  if (step.windowsOnly && process.platform !== "win32") {
    console.warn(`\nSKIP: ${step.name} (Windows-only; CI's windows-ship-target job covers it).`);
    continue;
  }
  runStep(step);
}

// Audits report only — mirrors CI (audit job is continue-on-error).
for (const step of gates.reportOnly || []) reportOnly(step);

if (failures.length > 0) {
  console.error(`\n${failures.length} GATE(S) FAILED:`);
  for (const name of failures) console.error(` - ${name}`);
  console.error("Fix before pushing.");
  process.exit(1);
}

console.log("\nALL PRE-PUSH GATES PASSED");
