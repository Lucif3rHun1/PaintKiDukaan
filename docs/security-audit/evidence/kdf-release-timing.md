# KDF release-mode timing (production `derive_pin_kek`)

Scope: timing only. No native or live attack. No PIN guessing. Fixed fake input, fixed test salt. Machine-readable copy: `kdf-release-timing.json`.

## Method
- Target: `paintkiduakan_lib::crypto::kdf::derive_pin_kek`, unmodified production code.
- Harness: temp crate outside repo, path dep on `src-tauri`, built with `cargo build --release` (`lto=fat`, `codegen-units=1`).
- Build needed `TAURI_UPDATER_PUBKEY` (bench-only dummy). No effect on KDF.
- Run: `./target/release/kdf-timing`. One warmup per param set, then timed calls. Compile excluded.
- Input: `bench-fixed-nonsecret-input`, salt = 32 × `0xA5`.

## Machine
- Apple M1 Pro, arm64, 8 logical CPUs, 16 GiB, macOS 27.2 (26B123).
- rustc / cargo 1.95.0.
- Load during run: 29.35 / 16.19 / 11.37 on 8 CPUs. Timings inflated; not a clean baseline.

## Results (inside `derive_pin_kek` only)

| Params | Samples | Times |
|---|---|---|
| PIN: 64 MiB, t=3, p=1 | 3 | 91.4 ms, 89.7 ms, 111.5 ms |
| RECOVERY: 256 MiB, t=3, p=1 | 1 | 435.1 ms |

Self-checks (corrected):
- Length 32 bytes: ASSERTED in the harness (`assert_eq!(k.len(), 32)` for every timed sample).
- Determinism (same input, same key): PRINTED as `true`, NOT asserted. The harness prints `self-check determinism_pin=true`. A printed value is not an assertion-backed test.
- Key bytes: not printed.

## Independent observation (same release binary, Verifier run)

Observed by the Verifier (`ses_dd6e51994ffedY3UkCiRxPX3pO`) with the same
release binary. Not re-run by the Docs writer. Recorded as a second observation.
Original record above is unchanged.

| Params | Samples | Times | Host load (avg) |
|---|---|---|---|
| PIN: 64 MiB, t=3, p=1 | 3 | 96.3 ms, 97.4 ms, 100.2 ms | 8.98 / 13.18 (8 CPUs) |
| RECOVERY: 256 MiB, t=3, p=1 | 1 | 440.7 ms | 8.98 / 13.18 (8 CPUs) |

Inputs were the same fixed fake string and salt. Compile time excluded. No
extrapolation to attacker cost, guess rate, or offline attack. Both runs were on
one loaded machine. Neither is a clean baseline.

## Caveats
- One machine, single thread, loaded host. Not certified attacker hardware. No concurrent-load run.
- PIN measured ~90–111 ms, under the ~0.5 s/row note in `kdf.rs` doc comment. That note is not verified here.
- Debug-profile figures in `verification-matrix.md` (~3.2–3.5 s) are not release-representative.
- No offline guess-rate extrapolation. Timing observation only. The two observations (about 90-111 ms and 96-100 ms for PIN) agree in order of magnitude; that is all they show.
- The number 6 in the debug-profile notes is a derivation count (2 per run times 3 runs), not a key or visual count.
- Existing-test route not run; temp harness used instead to avoid editing `tests/rust.rs` or production visibility.

## Reproduce
```bash
cd <temp>/kdf-timing
TAURI_UPDATER_PUBKEY=bench-dummy-not-a-key cargo build --release
./target/release/kdf-timing
```
