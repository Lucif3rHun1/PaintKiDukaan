# Dependency advisory evidence (2026-11-30)

Status: scanner evidence collected by the Security dependency lane
(`ses_dd6fa629dffe3urPDwxwj5YzFp`). Independent Verifier rerun
(`ses_dd6e51994ffedY3UkCiRxPX3pO`) ACCEPTED the counts, hashes, DB commit, and
advisory IDs. Reachability is a separate classification from scanner flags and
remains partly unknown (see section 8). Reachability is not a scanner result.

Scope: advisory data for `Cargo.lock` (workspace root) and the pnpm lockfile
(`pnpm-lock.yaml`). No package, source, config, lockfile, or key was changed.
No upgrades, no installs, no active app database, keychain, or Windows use.

Read with `../findings.md` (F-17, F-30, F-31) and `../verification-matrix.md`.

## 1. Scanner metadata

| Item | Cargo | pnpm |
|---|---|---|
| Tool and version | `cargo-audit` 0.22.2 (cargo 1.95.0) | pnpm 11.9.0 (`pnpm --version`, verified) |
| Command (as reported) | `cargo audit --json` at workspace root | `pnpm audit --json` |
| Exit code (as reported) | 1 (findings present; not a tool failure) | 1 (findings present; registry reachable) |
| Dependencies scanned | 617 (`lockfile.dependency-count`, verified) | 474 total (`metadata.totalDependencies`, verified: 76 prod, 382 dev, 79 optional) |
| Stderr | empty (`pkd-cargo-audit.err`, 0 bytes) | one WARN line, see section 6 |
| Output copy | `evidence/cargo-audit-2026-11-30.json` | `evidence/pnpm-audit-2026-11-30.json` |
| Output size | 70,603 bytes | 48,077 bytes |
| SHA-256 (copied file) | `09da502d1457f3da40bd631f64449f324e14e209288d2d1d6549fea377f5e71c` | `92a972447c86b2b0365efc4a5d4f4bbbc0453a6011a42834045a3a0e18566c91` |
| Secret scan of copy | No `Authorization`, bearer, token, password, or key header. Keyword hits are advisory prose only ("TLS secrets", "token" as algorithm name). No `/Users/` paths | Same. Keyword hit is advisory prose only |
| Redaction | None needed. Copies are unmodified scanner output | None needed |

Both copies parse as JSON (verified with `json.load`).

## 2. Advisory database and hash discrepancy (resolved)

| Source | advisory-count | last-commit | last-updated |
|---|---|---|---|
| `pkd-cargo-audit.json` (08:19 run, copied) | 1590 | `05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc` | 2026-11-29T23:07:58+01:00 |
| `pkd-audit.json` (02:11 earlier run, NOT copied) | 1589 | `ea5dfbd1213db9152043a034f2838f9cbf7a2585` | 2026-11-29T19:32:32+01:00 |
| `git -C ~/.cargo/advisory-db rev-parse HEAD` (verified during this package) | — | `05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc` | commit date 2026-11-29T23:07:58+01:00 |

Resolution: the lane's reported "unresolved" mismatch (`ea5dfbd…` versus
`05e4504a…`) came from comparing two different runs. The 02:11 run used the
older database state (1589 advisories). The 08:19 run and the current local
database HEAD both report `05e4504a…` (1590 advisories). The advisory database
was updated between runs. No mismatch remains for the copied run.

Verifier rerun (2026-11-30, `cargo audit --no-fetch --json`, local DB, no
network): exit 1, stderr 0 bytes, 16 vulnerabilities, the same sorted advisory
IDs, 617 dependencies, 1,590 advisories, warnings 10/5/1. Its JSON has NO
`database.last-commit` field. The DB commit `05e4504a…` is therefore proven by
`git -C ~/.cargo/advisory-db rev-parse HEAD` only. This is a missing-field
observation, not a fabricated value. The copied JSON is unchanged.

Prior-run reference: `pkd-audit.json` SHA-256
`b3840157b786292ecfedf70f64f1117575b6e1b017bdedf647c63b9b9580ed65`. Kept
outside the repo as a hashed reference only. It is the older advisory state.

## 3. Counts (verified from the copied JSON)

### Cargo

| Measure | Count | Source |
|---|---|---|
| Vulnerabilities | 16 | `vulnerabilities.found` / `list` length |
| Warnings | 16 | unmaintained 10, unsound 5, yanked 1 |
| Advisories with CVSS vector | 10 | IDs in table 4 with a vector |
| Advisories without CVSS vector | 6 | RUSTSEC-2026-0235, -0382, -0592, -0383, -0548, -0368 |

No CVSS base score was computed. No severity band is assigned here.

### pnpm (metadata, verified)

| Severity | All | Prod-flagged | Dev-flagged |
|---|---|---|---|
| critical | 2 | 0 | 2 |
| high | 19 | 1 | 18 |
| moderate | 26 | 1 | 25 |
| low | 9 | 5 | 4 |
| info | 0 | 0 | 0 |
| **Total** | **56** | **7** | **49** |

Prod-flagged means `dev = false` in at least one finding path. It is a
package-graph flag. It is NOT a reachability proof.

## 4. Cargo advisories (16)

Patched versions and primary URLs are from the JSON. "No URL" means the JSON
gave none. Aliases are as reported by the JSON.

| # | Advisory | Crate @ version | Aliases (JSON) | Patched | Primary URL (JSON) | Reachability classification |
|---|---|---|---|---|---|---|
| 1 | RUSTSEC-2026-0594 | cookie 0.18.1 | GHSA-8wcq-xq25-7fhm | >=0.18.3 | github.com/rwf2/cookie-rs commit 98de6032… | Runtime graph via tauri (6 paths). No `fork()` in `src-tauri/src` (grep verified, empty). Tauri/wry fork use NOT inspected. Not confirmed reachable |
| 2 | RUSTSEC-2026-0459 | libsqlite3-sys 0.38.1 | CVE-2026-119375, GHSA-72w2-rjgg-q729 | >=0.39.0 | nvd.nist.gov CVE-2026-119375 | Runtime. `rusqlite v0.40.1` → app. `Cargo.toml:51` enables `bundled-sqlcipher` (verified). Lane: local precondition, a sibling `-wal` with a different page size in the same-user-writable data directory. Exploit NOT verified |
| 3 | RUSTSEC-2026-0235 | rkyv 0.7.46 | none | >=0.8.17 | github.com/rkyv/rkyv issues 670 | Lock-only. Lane: no active build edge; `rust_decimal` rkyv feature not active. `Cargo.toml` shows no direct rkyv or rust_decimal feature (grep verified) |
| 4 | RUSTSEC-2026-0346 | rustls 0.23.41 | CVE-2026-123609, GHSA-c8m5-c952-6cm4 | >=0.23.46 | github.com/rustls/rustls PR 3299 | Runtime, updater network path only (`tauri-plugin-updater` → reqwest → rustls). Lane: Debug impl can expose session secrets; app does not Debug-print rustls types (not exhaustively grepped). Not confirmed reachable |
| 5 | RUSTSEC-2026-0285 | rustls 0.23.41 | CVE-2026-123613, GHSA-2mjx-qc3c-rqvc | >=0.23.45 | rustls PR 3265 | Runtime, updater path. Lane: network, low complexity, no privileges (AV:N/AC:L/PR:N), confidentiality low. Medium confidence |
| 6 | RUSTSEC-2026-0348 | rustls 0.23.41 | CVE-2026-123610, GHSA-h2v8-394m-p7vv | >=0.23.46 | rustls PR 3297 | Not active in build. Requires non-default `brotli` feature; lane found no brotli edge (`cargo tree -e features`). Inferred, not a listing |
| 7 | RUSTSEC-2026-0349 | rustls 0.23.41 | CVE-2026-123611, GHSA-w44r-93j7-qv28 | >=0.23.46 | rustls PR 3355 | Runtime, updater path. Lane: AV:N/AC:H |
| 8 | RUSTSEC-2026-0382 | rustls-webpki 0.103.13 | CVE-2026-111943 | >=0.103.16 and <0.104.0-alpha.1, or >=0.104.0-alpha.8 | github.com/rustls/webpki PR 546 | Runtime, updater HTTPS path (`rustls-platform-verifier` → reqwest → updater). Lane: attacker needs a chain through distrusted intermediates for the update host. Medium |
| 9 | RUSTSEC-2026-0592 | url 2.5.8 | GHSA-hrj5-67jp-wqp9 | >=2.5.9 | github.com/servo/rust-url PR 1186 | Runtime graph (reqwest, tauri, updater; build edges too). Lane: no app `url::` calls; the precondition is an untrusted `blob:` URL reaching `Url::origin()` inside Tauri internals (not inspected). Effect per lane: abort (DoS) |
| 10 | RUSTSEC-2026-0383 | webpki-root-certs 1.0.8 | CVE-2026-111943 | >=1.0.10 | github.com/rustls/webpki-roots PR 133 | Runtime, updater path. Whether bundled roots are used on each platform not verified |
| 11 | RUSTSEC-2026-0548 | zip 4.6.1 | CVE-2026-115905, GHSA-m665-v7pm-7grj | >=9.0.5 | github.com/zip-rs/zip2 commit 8068ab48… | Target-specific (table 5). Behind `tauri-plugin-updater` signature check |
| 12 | RUSTSEC-2026-0429 | zip 4.6.1 | CVE-2026-115909, GHSA-q7v9-x93c-xqv3 | >=9.0.0 | No URL | Same as 11 |
| 13 | RUSTSEC-2026-0367 | zip 4.6.1 | GHSA-vv5m-jxxh-4627 | >=9.0.0 | No URL | Same as 11 |
| 14 | RUSTSEC-2026-0368 | zip 4.6.1 | GHSA-4v9h-p7m9-rh26 | >=9.0.0 | No URL | Same as 11 |
| 15 | RUSTSEC-2026-0369 | zip 4.6.1 | GHSA-4684-h2q9-2vcp | >=9.0.0 | No URL | Same as 11 |
| 16 | RUSTSEC-2026-0545 | zip 4.6.1 | CVE-2026-115906, GHSA-8hxf-qr8p-62x4 | >=9.0.0 | github.com/zip-rs/zip2 commit ec265db0… | Same as 11 |

Local advisory records (lane): `~/.cargo/advisory-db/crates/<crate>/RUSTSEC-*.md`,
all 16 present.

### Cargo chain checks (lane, with verified greps where noted)

| Check | Result | Verified here |
|---|---|---|
| `cargo tree -i libsqlite3-sys@0.38.1 -e normal,build,dev` | `rusqlite v0.40.1` → app | Not re-run |
| `cargo tree -i rustls@0.23.41 -e normal,build,dev` | `tauri-plugin-updater` → reqwest → app | Not re-run |
| `cargo tree -i zip@4.6.1 -e normal,build,dev` (macOS host) | Nothing to print | Not re-run |
| zip target check (lane) | `x86_64-pc-windows-msvc` → zip ← tauri-plugin-updater ← app. `aarch64-apple-darwin` and `x86_64-unknown-linux-gnu` empty | Not re-run |
| `tauri-plugin-updater` declaration | `src-tauri/Cargo.toml:42` = `"2"` | Verified |
| zip use in app source | `grep 'zip::' src-tauri/src` empty | Verified |
| `fork()` in app source | `grep 'fork()' src-tauri/src` empty | Verified |

### zip is not on every host

- Windows MSVC builds include zip through the updater (lane).
- macOS and Linux hosts checked by lane have no zip edge.
- Mitigation, not immunity: `tauri-plugin-updater-2.10.1/src/updater.rs:712`
  calls `verify_signature` in `download()` before `install()` (`:718`), which
  reaches `extract_zip` (`:899`, `#[cfg(feature="zip")]`). Advisories still
  matter for a validly signed archive or a compromised signing key. The Windows
  install cfg was not inspected.

## 5. pnpm prod-flagged advisories (7)

Installed versions verified from `node_modules`. Package declarations from
`package.json` (verified).

| # | Module | Severity | Advisory | Vulnerable | Patched | Path | Use in app source |
|---|---|---|---|---|---|---|---|
| 1 | zod 3.25.76 (installed, verified) | high | GHSA-mrhx-c7xc-m3w5 (memory exhaustion validating oversized constrained collections) | <4.6.6 | >=4.6.6 (major bump) | `.>zod` (`dependencies` `^3.24.0`) | Non-test imports: `src/App.tsx`, `src/lib/security/pin.ts` (grep verified). Reachability depends on input size from user or IPC data; NOT verified |
| 2 | dompurify 3.4.11 | moderate | GHSA-55q2-fjhq-7xh7 | <=3.4.12 | >=3.4.13 | `.>jspdf>dompurify` | See note below |
| 3 | dompurify 3.4.11 | low | GHSA-c2j3-45gr-mqc4 | <=3.4.11 | >=3.4.12 | same | same |
| 4 | dompurify 3.4.11 | low | GHSA-6688-9rhm-gjv2 | <=3.4.15 | >=3.4.16 | same | same |
| 5 | dompurify 3.4.11 | low | GHSA-c6gr-qvv4-5v3f | <=3.4.16 | >=3.4.17 | same | same |
| 6 | dompurify 3.4.11 | low | GHSA-cg2g-xh64-v4q7 | >=3.4.4 <=3.4.16 | >=3.4.17 | same | same |
| 7 | dompurify 3.4.11 | low | GHSA-mrv2-3pqr-j5jr | <=3.4.16 | >=3.4.17 | same | same |

DOMPurify note. `jspdf` is declared at `^4.2.1` (verified) and imported from
`src/pos/print.ts` and `src/lib/pdf.ts` (verified). A grep of `src/` for
`.html(` (non-test) returned no matches (verified). The DOMPurify sanitization
path is therefore not invoked by app source. This does not prove that no code path
reaches it through library internals. Do not describe it as unreachable for all code.

Zod note. The fix is a major version (4.x). Upgrade is an owner decision with
compatibility work. No upgrade was made.

## 6. pnpm configuration (verified)

- Installed pnpm: 11.9.0 (verified). This is the installed version. It is not
  assumed from an older master AGENTS note. Verifier pnpm rerun: exit 1, stderr
  only the known `pnpm.overrides` WARN, same 56 advisory keys, same totals and
  the same 7-entry prod-flagged set.
- Every pnpm invocation prints: `[WARN] The "pnpm" field in package.json is no
  longer read by pnpm. The following keys were ignored: "pnpm.overrides".`
- `package.json` (tracked) has a `pnpm` block with one key:
  `overrides: { "xlsx": "npm:@e965/xlsx@^0.20.3" }`. pnpm 11.9.0 ignores this block.
- `pnpm-workspace.yaml` (tracked, verified) has an `overrides:` block:
  `xlsx: npm:@e965/xlsx@^0.20.3`, `vite: ^6.4.3`, `vitest: ^3.2.6`. This is the
  location pnpm 11 reads.
- `pnpm-lock.yaml` line 8 records the xlsx override, so the xlsx override is in
  effect in the lockfile. Installed `vite` is 6.4.3, `vitest` is 3.2.7, and `zod` is 3.25.76 (verified in `node_modules` by the Docs pass and the Verifier)
  (verified in `node_modules`).

Correction to the lane report. The lane said the overrides were not applied.
That is only partly right. The `package.json` copy is ignored. The workspace
copy is effective and already covers xlsx, vite, and vitest. The stale
`package.json` block is redundant and misleading.

Remediation plan (NOT applied; no config change in this pass):
1. Owner or Docs confirms `pnpm-workspace.yaml` as the single override location.
2. Remove the `pnpm.overrides` block from `package.json` in the config owner's change.
3. Re-run `pnpm audit --json` after the change and record the new output.
4. Do not treat the `package.json` block as a control.

## 7. Dev-flagged advisories (49), reachability not established

Dev-flagged means the package is reached only from dev dependencies. It is NOT
a reachability proof for the release bundle.

- Critical (2): `tinypool`, GHSA-5gmw-xhrv-c9v3 and GHSA-85c8-ppgw-ccpr. `tinypool`
  is not at top-level `node_modules` (nested through the test runner; verified).
  Dev-only per the flag. Not in the release bundle per lane; release bundle not
  inspected.
- High (18) and moderate (25) and low (4) span `vite` 6.4.3 (dev server, verified
  `node_modules`), `vitest` 3.2.7, `undici`, `nanoid`, `postcss`, `browserslist`,
  `brace-expansion`, `minimatch`, `source-map-js`, `postcss-selector-parser`,
  `@vitest/mocker`, `baseline-browser-mapping`. Full per-ID list is in
  `pnpm-audit-2026-11-30.json`.

## 8. Limitations

- Scanners were run by the Security lane (2026-11-30). This package verified the
  copied JSON counts and hashes. It did not re-run `cargo audit` or `pnpm audit`.
  Verifier reran both (see the Status line).
- Advisory data is a point-in-time snapshot of the local advisory database
  (`05e4504a…`). Results change as the database changes.
- No CVSS base scores computed. No severity band invented for Cargo.
- Tauri and wry internals (cookie fork, url origin, rustls Debug) were not inspected.
- Windows install cfg for zip not inspected. No Windows runtime.
- The release bundle contents were not inspected. Dev-flagged advisories are not
  shown absent from the bundle.
- CI signing key status and the production updater public key are unknown. The
  signature mitigation in section 4 depends on them.
- Latest-version comparison was not performed (no bumps requested).
- Prior-run file `pkd-audit.json` (02:11) is referenced by hash only.
- Another writer's file `evidence/kdf-release-timing.json` is present in this
  directory. It is not covered by this document and was not modified.

## 9. Files

| File | Role | SHA-256 |
|---|---|---|
| `cargo-audit-2026-11-30.json` | Copied scanner output (Cargo) | `09da502d1457f3da40bd631f64449f324e14e209288d2d1d6549fea377f5e71c` |
| `pnpm-audit-2026-11-30.json` | Copied scanner output (pnpm) | `92a972447c86b2b0365efc4a5d4f4bbbc0453a6011a42834045a3a0e18566c91` |
| `dependency-audit.md` | This document | n/a |

Temp source paths (outside the repo, restricted): `$TMPDIR/pkd-cargo-audit.json`,
`$TMPDIR/pkd-pnpm-audit.json`, and per-crate `pkd-tree-*.txt` outputs.
