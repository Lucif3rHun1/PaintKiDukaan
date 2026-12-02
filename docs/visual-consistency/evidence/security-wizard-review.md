# Security wizard fixtures — review (24 captures)

Status: **Designer FINAL review persisted** (`ses_dd534ec72ffeGgleTTVgNzB8iT`). Capturer: General `ses_dd3649402ffeng03MZj2vClDJi`. Index: `security-wizard-verdicts/index.md`. Plans: `../pages/security-wizard-plans.md`.

## Scope and limits

- Surface: DEV `#/__security/first-launch` components in Obscura. Not native Tauri. No Tauri bridge (`__TAURI_INTERNALS__` undefined). Observed requests only to port 1420, none to 1422.
- Coverage is a pure widget view: layout, copy, stepper and action hierarchy. NOT live restore, NOT crypto, NOT first-launch transition, NOT PDE functionality.
- All values fake. No source, config or profile edits. Final inventory Submit, Restore Submit and PDE never executed. No Browse. Enter and F9 used in capture pass only.

## Counts

| Item | Value |
|---|---|
| Files | 24 PNG (12 TOP + 12 BOTTOM), all 1280x800 dark |
| Verdicts | 16 pass, 8 revise, 0 fail |
| Revise (score 88) | 4 `first-launch--step2-shop` (font, provisional); 4 `restore--step1-file` (spacing, provisional) |
| Sidecars (not scored) | `capture-run-log.json`, `restore-enter-safety-probe.json` |

Scope totals after this persistence: native 82 (59 pass, 23 revise) unchanged; old security-fixture 24 (8 pass, 16 revise) unchanged; canonical 106 unchanged. Do not sum these into one count of pages.

## Source correction (recorded)

- The shop-field class is in `src/lib/security/firstLaunch.tsx`, not `FirstLaunch.tsx`.
- Line 73 `inputClass` has no font-family and no `font-mono`.
- Textarea at lines 343–345 uses `inputClass` plus `min-h-[4.5rem] py-3`.
- `src/index.css` line 1 has `@tailwind base`; preflight was not read. The global font stack at `src/index.css` line 82 selects no specific element.
- Therefore the monospace appearance is NOT explained by source. No claim that production fonts are wrong.

## Functional cross-references (not visual scores; not re-scored)

- **F-32** (existing finding, `../../security-audit/findings.md#f-32-public-first-launch-restore-guard-checks-the-legacy-name-only-wipe-runs-before-decrypt`): restore guard checks legacy name only; wipe before decrypt. Visual wizard frames do not test this.
- **Tester** `tests/frontend/first-launch-restore-submit.audit.test.tsx`: three green pins (reported by Tester; not re-run by this writer). Normal Continue does not reach Restore before Confirm. Known bug: a synthetic form submit while passphrase is valid calls the mocked restore before Confirm. A short passphrase blocks it.
- **Enter probe** (single Enter under the capture-phase barrier): stopped all Submit RPC and emitted an untrusted Obscura event (`isTrusted` false). Native Enter behaviour: **UNVERIFIED**.
- F-33 (duress path only, no hostile purge), F-34 (operational), F-35 (unblurred F9 price, see `../../security-audit/evidence/formula-f9-commit-order.md`) are not visual findings here. No new finding ID is assigned.

## Checks run in this pass

- 24 JSON parsed: six keys exact; score ≥ 90 iff pass; all `category_match` true.
- 24 PNG dimensions and full SHA-256 from bytes; 12 TOP/BOTTOM pairs have different hashes.
- Markdown links in touched files checked by script (see final report).
- Test suite totals were NOT re-run. The prior baseline 587/68 is not restated as current; no new total is claimed.

## Remaining

- Native-only verification of computed font and spacing (plan group 1 and group 2).
- Live restore, crypto, first-launch transition and PDE functionality: UNVERIFIED.
- Final Verifier after Native Final and Docs.
