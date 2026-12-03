# Collects post-install / post-uninstall evidence. Run from docs/windows-test-pack.
# Usage: powershell -ExecutionPolicy Bypass -File .\scripts\collect-evidence.ps1
$ErrorActionPreference = 'Continue'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$outDir = Join-Path $PSScriptRoot "evidence-$stamp"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$log = Join-Path $outDir 'evidence.txt'
function Emit([string]$t) { $t | Tee-Object -FilePath $log -Append }

Emit "=== PaintKiDukaan evidence $stamp ==="
Emit ("Version check: " + (Get-Date -Format o))
Emit ''
Emit '--- install dirs ---'
Get-ChildItem "$env:LOCALAPPDATA\Programs\PaintKiDukaan" -ErrorAction SilentlyContinue | Format-Table Name, Length | Out-String | Tee-Object -FilePath $log -Append
Get-ChildItem "${env:ProgramFiles}\PaintKiDukaan" -ErrorAction SilentlyContinue | Format-Table Name, Length | Out-String | Tee-Object -FilePath $log -Append
Emit '--- app data (roaming) ---'
Get-ChildItem "$env:APPDATA\in.paintkiduakan.master" -Force -ErrorAction SilentlyContinue | Format-Table Name, Length, LastWriteTime | Out-String | Tee-Object -FilePath $log -Append
if (Test-Path "$env:APPDATA\in.paintkiduakan.master\pkb-wipe-on-uninstall.marker") { Emit 'MARKER: PRESENT' } else { Emit 'MARKER: ABSENT' }
Emit '--- backups ---'
Get-ChildItem "$env:LOCALAPPDATA\paintkiduakan\backups" -ErrorAction SilentlyContinue | Format-Table Name, Length | Out-String | Tee-Object -FilePath $log -Append
Get-ChildItem "$env:APPDATA\paintkiduakan\backups" -ErrorAction SilentlyContinue | Format-Table Name, Length | Out-String | Tee-Object -FilePath $log -Append
Emit '--- registry ---'
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\in.paintkiduakan.master' -ErrorAction SilentlyContinue | Format-List | Out-String | Tee-Object -FilePath $log -Append
Emit '--- keystore magic (must NOT be SQLite) ---'
$ks = Get-ChildItem "$env:APPDATA\in.paintkiduakan.master\*.keystore" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($ks) {
  $b = [IO.File]::ReadAllBytes($ks.FullName)
  $magic = [Text.Encoding]::ASCII.GetString($b[0..14])
  Emit ("keystore: $($ks.Name) magic=[$magic]")
  if ($magic -eq 'SQLite format 3') { Emit 'FAIL: keystore is plaintext' } else { Emit 'OK: keystore encrypted' }
} else { Emit 'keystore: NOT FOUND' }
Emit '--- process ---'
Get-Process 'paintkiduakan-master' -ErrorAction SilentlyContinue | Format-Table Id, StartTime | Out-String | Tee-Object -FilePath $log -Append
Emit ''
Emit "Bundle written to $outDir — paste evidence.txt back."
