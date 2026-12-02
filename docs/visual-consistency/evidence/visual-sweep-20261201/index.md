# Visual sweep 2026-12-01 (Peekaboo via Brave, dark, 1280x819)

Method: Peekaboo browser tool (distinct from Obscura) driving Brave (remote-debugging 50875) against Vite dev `http://127.0.0.1:1420/`.
Connection receipt expired per-call; reconnected before every route. No source edits, no DB writes (plain Brave has no
Tauri IPC bridge; only GETs to the dev server). No test state created.

- 44 PNG + 44 verdict JSON in this folder (`<name>--1280-dark.png/json`).
- 6 scored (90+ bar): lock 90 pass; showcase 94 pass (Tier A viewport only); sec-firstlaunch 92; sec-locked 93; sec-restore 91; sec-keystore 92. All provisional, first viewport, Brave engine, baseline DESIGN.md 90.
- 38 app routes UNVERIFIED: fresh browser profile has no keychain session, so every app route renders the lock gate.
  No PIN was available to this lane; guessing refused. Re-run needs the owner to unlock the live Tauri WebView window first.

Remaining (plans): (1) unlocked Tauri-WebView sweep incl. light theme + all catalog tabs + Settings sections + Sales/Returns/Inward/Items/Customers/Vendors/Formulas/Reports/DayClose/Barcodes/Health/Logs, owned by Final Verifier after unlock;
(2) Tier B/C below-fold showcase capture; (3) light-theme pass (Peekaboo browser has no JS eval; use Tauri window theme toggle or OS appearance).
Tauri WebView note: no `paintkiduakan-master` process/window existed at this pass; only `vite` + `tauri cli` were running.
