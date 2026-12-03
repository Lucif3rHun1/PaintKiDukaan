# Windows RDP Test Pack — PaintKiDukaan v0.5.0

Target: fresh Windows 10/11 RDP host. Run top to bottom. Stop on first FAIL, paste evidence, do not skip.
App ID: `in.paintkiduakan.master` · exe `paintkiduakan-master.exe` · installer `PaintKiDukaan_*_setup.exe`.

> Update is **mandatory, no skip branch** (`src-tauri/src/commands/updater.rs`: `UpdateAvailable` blocks until `cmd_update_apply` succeeds). Downgrade is refused by plugin version comparator.

## 0. Pre-flight (RDP host)

```powershell
winver
[Environment]::OSVersion.VersionString
Get-ComputerInfo -Property WindowsProductName, WindowsVersion | Format-List
$null -ne (Get-Command Get-Printer -ErrorAction SilentlyContinue) # True = PrintManagement present
Test-NetConnection github.com -Port 443 | Select-Object TcpTestSucceeded, RemoteAddress
$env:USERPROFILE; $env:APPDATA; $env:LOCALAPPDATA
```

Expected: Windows 10 22H2+ / 11, `TcpTestSucceeded: True`. Paste output into §Evidence E0.

## 1. Fresh NSIS install

1. Download `PaintKiDukaan_0.5.0_x64-setup.exe` from GitHub Releases to `~\Desktop`.
2. If SmartScreen appears: **More info → Run anyway** (unsigned NSIS, one-time friction — expected).
3. Install with app **not running**. Accept defaults (currentUser, Start Menu `PaintKiDukaan`).

```powershell
Get-Item "$env:LOCALAPPDATA\..\Local\PaintKiDukaan" -ErrorAction SilentlyContinue
Get-ChildItem "${env:ProgramFiles}\PaintKiDukaan" -ErrorAction SilentlyContinue
Get-ChildItem "$env:LOCALAPPDATA\Programs\PaintKiDukaan" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 5 FullName
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\in.paintkiduakan.master'
```

Expected: single ARP entry `in.paintkiduakan.master` with `UninstallString` + `InstallLocation`; install dir holds `paintkiduakan-master.exe` + `uninstall.exe`. Evidence E1.

4. Negative — installer while running: launch app first, then re-run setup. Expect graceful-quit handshake (app exits itself, install proceeds) or single MessageBox:
`PaintKiDukaan is still running and could not be closed automatically…` then Abort (`src-tauri/installer/hooks.nsh:pkbPreInstall`).

## 2. First launch + first-launch setup

1. Launch from Start Menu. Expect first-launch setup screen (no login yet).
2. Set owner PIN `123456` (6 digits, spec decision 0.4), shop name, **write down recovery passphrase** shown.
3. Confirm unlock lands on dashboard.

```powershell
dir "$env:APPDATA\in.paintkiduakan.master"
```

Expected: opaque files only — `*.db` (e.g. `a7f3c291d2e4.db`, never `paintkiduakan.db`), `<db>.keystore`, `*.log`. No plaintext names (`src-tauri/src/security/app_paths.rs`). Evidence E2: full `dir` listing.

## 3. Update check / apply / restart

Prereq: a newer GitHub Release with `latest.json` must exist, else expect `UpToDate`.

In-app path (unlock as owner first — `cmd_update_check` ACL = stocker+, `cmd_update_apply` = stocker+):

1. Trigger update check from app (post-unlock check runs automatically; apply via in-app prompt).
2. On `UpdateAvailable { version, notes }`: click apply / Restart now. Expect NSIS passive install (`/P /UPDATE`, progress window, no prompts), app exits via `graceful_shutdown`, installer relaunches new version.
3. Confirm version string bumped in app (Settings/About) and:

```powershell
(Get-Item 'C:\Program Files\PaintKiDukaan\paintkiduakan-master.exe').VersionInfo.ProductVersion
# or per-user path if currentUser install:
(Get-Item "$env:LOCALAPPDATA\Programs\PaintKiDukaan\paintkiduakan-master.exe").VersionInfo.ProductVersion
```

Expected: version = release version; relaunch automatic on Windows (no manual start). Evidence E3: before/after version + screenshot of prompt.
Failure signatures (`docs/SELF_UPDATE.md`): `signature verification failed` = pubkey rotation mismatch; `no update found` = comparator says not newer; `checksum mismatch / extracting failed` = corrupt NSIS bundle.

## 4. Downgrade refusal

1. Run an **older** `PaintKiDukaan_<older>_x64-setup.exe` over the newer install (or publish older `latest.json`).
2. Expect: updater reports `UpToDate` / `no update found` — plugin never downgrades. Manual old-installer run is outside updater policy; do not use old installer as "rollback".

Evidence E4: `latest.json` version field + app version after check.

## 5. Lockout / PIN behavior

Policy (`src-tauri/src/commands/auth/lockout.rs`): PIN = exactly 6 ASCII digits; max 5 fails; backoff 15→30→60→240→1440 min; **deception_mode flips at 3 cumulative wrong owner-PINs**; legacy `wipe` action is **refused** (fail-closed, deletes nothing); idle auto-lock 30 min drops DB+session+phrases.

1. Lock app (or log out). Enter wrong PIN 1× → expect `incorrect owner PIN`, still usable.
2. Wrong PIN 3× cumulative → owner approvals (`verify_owner_pin`, `backup_now`) refuse until a successful unlock clears the flag; `unlock` itself is NOT short-circuited.
3. Wrong PIN 5× → expect `LockedOut { until }` with backoff (≈15 min first window). Counter survives restart (sidecar keystore).
4. Correct PIN during lockout → still refused until `locked_until` passes. Correct PIN after expiry → unlocks, clears flag.
5. Idle 30+ min → session auto-locks (locked state, DB handle dropped).

Evidence E5: exact error strings + lockout timestamps. Security check: at no point may a wrong PIN delete DB/keystore/snapshot dir (regression tests `wipe_lockout_action_deletes_nothing`).

## 6. Backup / restore roundtrip (owner only)

Contract (`src-tauri/src/commands/backup.rs`): `backup_now { passphrase, owner_pin }` — passphrase ≥12 chars required (portable `.pkb2`), owner session + correct PIN required; v1 `PKB1` archives refused with `pick a v2 backup`.

1. Unlock as owner. Create one item + one sale (so counts > 0).
2. Back up now with phrase `correct horse battery staple extra words here` (≥12 chars) + owner PIN.
3. Note envelope path from result toast/status.

```powershell
dir "$env:LOCALAPPDATA\paintkiduakan\backups"  # dirs::data_local_dir join paintkiduakan/backups
# if empty there, check roaming-profile fallback:
dir "$env:APPDATA\paintkiduakan\backups"
```

Expected: one new `*.pkb2` file, 0600-equivalent ACL, name = canonical UUID form. Evidence E6a: filename + size + sha256 (`Get-FileHash -Algorithm SHA256`).

4. Test-restore into scratch (in-app test-restore, never touches live DB) → expect counts match.
5. Restore roundtrip: add a second item AFTER backup, then restore the `.pkb2` with its phrase → second item must be GONE (byte-restore), first item present.
6. Wrong phrase restore → `restore failed: incorrect passphrase or corrupt archive`, live DB untouched.
7. v1 file (if any `PKB1*`) → refused: `v1 backup not supported here — pick a v2 backup`.

Evidence E6b: backup_status before/after (`last_backup_unix_ms` advances), test-restore result, post-restore item list.

## 7. Uninstall + leftovers

Default (no wipe marker): uninstall MUST preserve user data.

1. Close app. Run `uninstall.exe` (or Apps → Uninstall). If app running: expect graceful-quit handshake or single `pkbPreUninstall` MessageBox + Abort.
2. After uninstall:

```powershell
.\scripts\collect-evidence.ps1   # from this folder; writes evidence bundle
```

Expected WITHOUT marker: `%APPDATA%\in.paintkiduakan.master` **still exists** (DB + keystore + logs intact); install dir gone; ARP entry gone; `%LOCALAPPDATA%\paintkiduakan\backups` intact.
Expected WITH wipe opt-in (`cmd_request_data_wipe` writes `pkb-wipe-on-uninstall.marker`, then uninstall): `%APPDATA%\in.paintkiduakan.master` **gone** (`hooks.nsh:pkbPostUninstall` `RMDir /r`).

Evidence E7: script output + answers: marker present? Y/N; data dir present? Y/N; registry key present? Y/N.

## 8. Keystore / DPAPI files

```powershell
dir "$env:APPDATA\in.paintkiduakan.master"
# hexdump first bytes of the keystore sidecar:
powershell -NoProfile -Command "$b=[IO.File]::ReadAllBytes((Get-ChildItem \"$env:APPDATA\in.paintkiduakan.master\*.keystore\" | Select-Object -First 1).FullName); [Text.Encoding]::ASCII.GetString($b[0..14])"
```

Expected: sidecar does NOT start with `SQLite format 3` (DPAPI-encrypted; `APP_DPAPI_ENTROPY = paintkiduakan-master.keystore.v1`). Plaintext magic = FAIL (legacy unencrypted keystore — report immediately). Keystore bound to user+machine: copying dir to another machine/user must NOT decrypt (DPAPI scope). Evidence E8.

---

## Evidence to paste back (one block per item)

- E0 pre-flight output · E1 ARP + install-dir listing · E2 app-data `dir` · E3 before/after version + prompt screenshot · E4 latest.json version + app version · E5 error strings + lockout until · E6 envelope name/size/sha256 + backup_status + restore checks · E7 `collect-evidence.ps1` output + marker/data/registry answers · E8 keystore magic string.

## Paths reference (Windows)

| What | Path |
|---|---|
| Install (per-user) | `%LOCALAPPDATA%\Programs\PaintKiDukaan\paintkiduakan-master.exe` |
| App data (DB/keystore/log/marker) | `%APPDATA%\in.paintkiduakan.master\` (`*.db`, `*.keystore`, `*.log`, `pkb-wipe-on-uninstall.marker`) |
| Backups (`.pkb2`) | `%LOCALAPPDATA%\paintkiduakan\backups\` (via `dirs::data_local_dir`; check `%APPDATA%\paintkiduakan\backups` fallback) |
| WebView2 profile (not app data) | `%LOCALAPPDATA%\<identifier>\EBWebView\` |
| Registry | `HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\in.paintkiduakan.master` (`UninstallString`, `InstallLocation`) |
| Updater feed | `https://github.com/Lucif3rHun1/PaintKiDukaan/releases/latest/download/latest.json` (minisign-signed) |
