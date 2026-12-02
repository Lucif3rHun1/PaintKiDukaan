# RUNTIME-CLEANUP receipt (end-of-audit housekeeping, 2026-11-30)

Root: /Users/lucif3rhun1/Windows/Files/Scripts/PaintKiDukaan
Scope: task-owned dev runtime shutdown + removal of four probe-scratch files in this
evidence directory. No source, config, test, key, history or commit changes.

## 1. Runtime identity proof (verified before signalling)

| PID | Command | Executable | cwd | Listener | Start time | PPID |
|-----|---------|-----------|-----|----------|-----------|------|
| 78182 | `target/debug/paintkiduakan-master` | `src-tauri/target/debug/paintkiduakan-master` (absolute path under project root) | project root | `127.0.0.1:1422` | Mon Nov 30 02:36:41 2026 | 1 |
| 76282 | `node <root>/node_modules/.bin/../vite/bin/vite.js` | `/Users/lucif3rhun1/.nvm/versions/node/v22.22.2/bin/node` | project root | `127.0.0.1:1420` and `[::1]:1421` (HMR) | Mon Nov 30 02:27:06 2026 | 76257 |

Port provenance (project sources, not assumed):
- 1422 is this project's Rust dev bridge port — `src-tauri/src/dev_bridge.rs:21` (`const PORT: u16 = 1422;`).
- 1420 is this project's Vite dev URL — `src-tauri/tauri.conf.json:8` (`"devUrl": "http://localhost:1420"`); 1421 is the Vite HMR port.
- Cross-check: the capture metadata recorded for these probes names owner process `78182`
  (window 10323), matching the PID terminated below.

Process scan showed no other process running this project's runtime
(no other `paintkiduakan-master`, `bin/vite` or `pnpm dev` instance).

## 2. Shutdown

- Signal: `SIGTERM` (graceful) sent to PID 78182 first, then PID 76282. No `SIGKILL`.
- Post-signal verification after 3 s each:
  - PID 78182: no longer present; `lsof -nP -iTCP:1422 -sTCP:LISTEN` → no listener.
  - PID 76282: no longer present; `lsof -nP -iTCP:1420 -sTCP:LISTEN` → no listener;
    port 1421 → no listener.
- Side effect, not a separate action: wrapper `pnpm dev` (PID 76257, parent of the Vite
  process) exited on its own when its child exited. It was not signalled directly.
- Not touched: Obscura MCP and Peekaboo MCP server processes, all other applications,
  no app restart, no GUI interaction, no Keychain or profile/DB wipe.

## 3. Probe-scratch files removed (exact paths, no recursive removal)

Classification source: `NATIVE-FINAL-MANIFEST.md` ("Tool errors" section) records these
four files as stray artifacts of the initial capture-path probe and a write probe, and the
canonical 14-frame list of that manifest contains none of them. A repo-wide reference
search (`contact.png`, `keep-0001`, `metadata.json`, `t.txt`) matched only that manifest
line and the probe metadata file itself; no verdict, manifest or doc referenced them as
evidence. Hashes were taken before removal.

| File (in this directory) | Bytes | SHA-256 (pre-removal) | Note |
|---|---|---|---|
| `contact.png` | 24840 | `1577bff0bba95054b185210c3a2a55924c5548faf7534941230dd4e53987ac6d` | Probe contact sheet, PNG 1200x200 RGBA, 1 sampled frame |
| `keep-0001.png` | 217191 | `4b0a9e297434c1265c46880e5975af109fc4212679dbddd67147dc9bc65e543e` | Probe frame, PNG 1280x800 RGBA; byte-identical to canonical `native-final-01-reports-stock-dark-1280.png` (same hash), so no evidence content was lost |
| `metadata.json` | 1995 | `ceec1e91ed3e1dbdbd89e503b37dba305b11e7a482cf6248322522f26a48c3b2` | Probe capture metadata; references only `keep-0001.png` and `contact.png` |
| `t.txt` | 5 | `f2ca1bb6c7e907d06dafe4687e579fce76b37e4e93b7605022da52e6ccc26fd2` | Write-probe text file |

Removal used one non-recursive `rm -f` on the four exact paths (exit status 0); post-check
confirmed all four absent. No directory was removed, and no other file in the directory
was written or renamed.

## 4. Retained (deliberately preserved)

- 14 canonical `native-final-*.png` frames (native-final-01 … native-final-14) — intact.
- 6 `native-batch3d-*.png` orphan 3D frames — preserved, unmodified.
- All 11 `*.md` manifests/receipts in this directory — untouched.
- Directory total after the 4 scratch removals and before this receipt was created: 155 entries (159 before, minus the 4 removed). Current total including this receipt: 156 entries (verified at the 2026-11-30 check; 0 subdirectories). 142 PNGs remain.

## 5. Explicitly not done

No canonical PNG, manifest, doc, database, credential or raw log deleted or edited.
No database, profile or Keychain wipe. No GUI or browser interaction. No restart.
No git operation (no add/commit/reset/clean). No signal sent to any process other than
PIDs 78182 and 76282.
