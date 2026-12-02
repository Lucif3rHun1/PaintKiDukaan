# Locked phase (`locked`) — below-90 plan

Status: **PROVISIONAL.** One capture, `locked-1280.png`, score 70 (Designer, internal `DESIGN.md` consistency). Not a full phase score: PIN entry, invalid/lockout, switch-user, and wiped states were not captured.

Phase definition: `src/App.tsx` security phases (`loading → first-launch | locked | restore-recovery | user-management → unlocked`) and `docs/VISUAL_QA_MATRIX.md` "Unlock / switch user". Browser owner plus Tauri owner for real PIN and lockout.

## Observed issues

| # | Observation | Status |
|---|---|---|
| L1 | Label and icon look misaligned | Unverified. Designer thinks it may be an engine artifact (Obscura vs Tauri WebView). |
| L2 | Raw bootstrap error text visible | Expected when the isolated dev bridge is not running. The bridge listens on `1422` (`src-tauri/src/dev_bridge.rs:21`, confirmed by General). Vite on `1420` and HMR on `1421` (`AGENTS.md`) are a separate server; no contradiction. |

## Plan

1. Record whether the dev bridge on `1422` was running at capture time.
2. Capture `locked` again with the backend running and with it stopped, same viewport and theme.
3. Measure the label and icon boxes (computed `top`, `height`, `line-height`) in the capture. Decide engine artifact versus layout bug before any patch.
4. Capture the same screen in the Tauri WebView (Tauri owner) before scoring. Browser-only evidence cannot pass native security phases (`VISUAL_QA_MATRIX.md` "Native acceptance ownership").
5. Add the remaining locked states from `VISUAL_QA_MATRIX.md`: invalid PIN, lockout, user switch.

## Acceptance

- Two captures (backend up and down) at 1280 and 375, light and dark, with the backend state recorded.
- Label and icon alignment measured, not estimated.
- Raw error text either removed for the backend-up capture or explicitly marked as backend-down evidence.
- Tauri WebView capture reviewed for the same states.

## Unverified

- Engine artifact claim for L1.
- Theme of the capture (not recorded).
- Full locked phase (only one capture exists).

Full audit: not complete. Local non-production backend data is authorized and active; the locked phase has the original capture (70) and a supported-lock recapture (70). The security phases `first-launch`, `keystore-error`, `restore-recovery` are not captured (deferred; recovery coverage not complete).

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `recapture--locked-after-supported-lock--1280-light.png` | 70 | revise | Lock card renders correctly with PIN field, helper text and recovery link.; Unlock button label sits at the top of the button rather than centered.; Key icon sits below the PIN dots instead of inline. | Confirm Unlock label centering in WebView; if it is off there, fix the button flex alignment.; Confirm key icon position in WebView before any change. | Recapture session |

## Evidence-backed notes (fixtures; PROPOSAL ONLY)

Normalized fixture verdicts and the full per-phase plans are in `pages/security-fixtures.md` (16 under-90 fixtures; 8 pass; `evidence/security-fixture-verdicts/`).

- Fixture role chip "owner" 4.132 FAIL and "cashier" 4.344 FAIL (light); keystore reason text on `surface-risk` 4.321 FAIL (light). Fixture evidence, not live (C7).
- Destructive button "Erase & Start Fresh" passes (light 5.797, dark 5.569) (inert in fixture).
- PIN focus ring: **UNMEASURED** in Obscura (C6). Fixture banner 4.087 is DEV-only and excluded (C8).
- Security phases are fixtures in DEV (`#/__security/*`). No live recovery flow or real keystore change was run. Designer review of the fixture PNG is pending.
