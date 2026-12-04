; PKB installerHooks for Tauri v2 — bundled by NSIS via
; `bundle.windows.nsis.installerHooks` in tauri.conf.json.
;
; The macro names are the ones the Tauri NSIS template inserts:
; NSIS_HOOK_PREINSTALL / NSIS_HOOK_POSTINSTALL / NSIS_HOOK_PREUNINSTALL /
; NSIS_HOOK_POSTUNINSTALL (plus NSIS_HOOK_PREFINISHPAGE). A hook file that
; defines other names is silently ignored — the template guards every
; insertion with `!ifmacrodef`, so a typo costs nothing but the behaviour.
;
; NSIS rule that bites next: anything called from the uninstall section has
; to be named `un.*`. The uninstaller functions are therefore separate copies
; of the installer-side helpers (NSIS keeps the two scripts apart).
;
; Purpose: before NSIS copies the binary, detect if a running instance of
; paintkiduakan-master.exe holds the file locked. If so, ask it to gracefully
; quit via `--graceful-quit` (forwards through tauri_plugin_single_instance,
; emits 'app://graceful-quit-requested' to the React tree, processes drafts
; via cmd_save_draft, then std::process::exits). Poll up to ~10s. If still
; running, show a single clear MessageBox and Abort (no generic NSIS dialog).
;
; Replaces the "Error opening file for writing: paintkiduakan-master.exe"
; Abort/Retry/Ignore dialog that users hit when they double-click setup.exe
; while the app is running.

!macro NSIS_HOOK_PREINSTALL
    Call pkbPreInstall
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
    Call un.pkbPreUninstall
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
    Call un.pkbPostUninstall
!macroend

; TEMP DIAGNOSTIC REMOVED

; Helper: returns 1 in $0 if paintkiduakan-master.exe is running, 0 otherwise.
; Branches on `find`'s exit code (0=found, 1=not-found), not on `tasklist`'s
; exit code (always 0).
Function pkbIsProcessRunning
    nsExec::ExecToStack 'cmd /c "tasklist /FI "IMAGENAME eq paintkiduakan-master.exe" /NH 2>NUL | find /I "paintkiduakan-master.exe""'
    Pop $0
    Pop $1
    ${If} $0 == 0
        Push 1
    ${Else}
        Push 0
    ${EndIf}
FunctionEnd

Function un.pkbIsProcessRunning
    nsExec::ExecToStack 'cmd /c "tasklist /FI "IMAGENAME eq paintkiduakan-master.exe" /NH 2>NUL | find /I "paintkiduakan-master.exe""'
    Pop $0
    Pop $1
    ${If} $0 == 0
        Push 1
    ${Else}
        Push 0
    ${EndIf}
FunctionEnd

Function pkbPreInstall
    ; bail early if we don't have a $INSTDIR yet (first install mode)
    ${IfNot} ${FileExists} "$INSTDIR\paintkiduakan-master.exe"
        Return
    ${EndIf}

    Call pkbIsProcessRunning
    ${If} $0 == 0
        ; not running — proceed silently
        Return
    ${EndIf}

    ; running — ask it to gracefully quit. The new invocation forwards
    ; `--graceful-quit` via tauri_plugin_single_instance; the existing
    ; instance (if any) handles the ack loop. If there's no instance, the
    ; new process becomes primary and exits(0) at the top of setup() in
    ; lib.rs, and ExecWait returns 0.
    ExecWait '"$INSTDIR\paintkiduakan-master.exe" --graceful-quit' $R1

    ; poll up to ~10s (20 × 500ms). Bail as soon as it's gone.
    ${For} $R2 1 20
        Sleep 500
        Call pkbIsProcessRunning
        ${If} $0 == 0
            Return
        ${EndIf}
    ${Next}

    ; still running after the timeout — single clear message + Abort
    MessageBox MB_OK|MB_ICONEXCLAMATION "PaintKiDukaan is still running and could not be closed automatically. Please close it manually and re-run Setup." /SD IDOK
    Abort
FunctionEnd

; audit(F11): uninstaller hooks — same Single-Instance handshake as install,
; but with the data-protection guard. The pre-uninstall hook mirrors the
; pre-install pattern: ask the running instance to gracefully quit via
; --graceful-quit, poll up to ~10s, then Abort with a single clear MessageBox
; if it still hasn't gone. The post-uninstall hook is best-effort cleanup of
; the per-user app-data directory if the user opted in via the data-wipe flow.
Function un.pkbPreUninstall
    ; Same running-process check as pkbPreInstall.
    Call un.pkbIsProcessRunning
    ${If} $0 == 0
        ; not running — proceed silently
        Goto un.pkbWipe
    ${EndIf}

    ; running — forward --graceful-quit through single_instance. The existing
    ; instance will emit app://graceful-quit-requested, wait 3s, then exit.
    ExecWait '"$INSTDIR\paintkiduakan-master.exe" --graceful-quit' $R1

    ; poll up to ~10s (20 × 500ms). Bail as soon as it's gone.
    ${For} $R2 1 20
        Sleep 500
        Call un.pkbIsProcessRunning
        ${If} $0 == 0
            Return
        ${EndIf}
    ${Next}

    ; still running after the timeout — single clear message + Abort
    MessageBox MB_OK|MB_ICONEXCLAMATION "PaintKiDukaan is still running and could not be closed automatically. Please close it manually and re-run the uninstaller." /SD IDOK
    Abort

un.pkbWipe:
    ; The uninstall section of the *installer* runs here too — that is the
    ; upgrade path, where the shop data must survive. So the wipe only runs
    ; when this is the standalone uninstaller (uninstall.exe), not setup.exe.
    ${GetFileName} "$EXEPATH" $0
    ${If} $0 != "uninstall.exe"
        Return
    ${EndIf}

    ; audit(F11): uninstall cleanup. If the user opted in via the in-app
    ; data-wipe flow (the app writes a marker file), wipe the app-data
    ; directory on the way out. Otherwise leave user data alone — Windows
    ; installer convention is "don't destroy user data on uninstall".
    ; The directory is %LOCALAPPDATA%\in.paintkiduakan.master: that is where
    ; the DB, keystore, log and snapshots live. $APPDATA is the roaming dir
    ; and holds none of it, so wiping that one left the shop data behind.
    ${IfNot} ${FileExists} "$LOCALAPPDATA\in.paintkiduakan.master\pkb-wipe-on-uninstall.marker"
        Return
    ${EndIf}

    ; RMDir /r recursively removes the directory and its contents. We ignore
    ; the error code — this is best-effort, and a future reinstall will
    ; recreate the directory anyway.
    RMDir /r "$LOCALAPPDATA\in.paintkiduakan.master"
FunctionEnd

Function un.pkbPostUninstall
    ; The template inserts this one in the *installer's* uninstall section —
    ; the upgrade path. The shop data has to survive an upgrade, so there is
    ; nothing to do here; the wipe lives in un.pkbPreUninstall, which the
    ; standalone uninstaller also runs.
FunctionEnd
