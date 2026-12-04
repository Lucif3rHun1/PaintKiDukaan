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
; What this file does NOT do: handle a running instance. Tauri already
; inserts `CheckIfAppIsRunning` in both the install and the uninstall
; section, and an `Abort` from a hook makes the *installer* treat the
; upgrade as failed (it runs the old uninstaller and aborts when that exits
; non-zero). So the hooks stay quiet and only take care of the data wipe.
;
; The wipe: the user can opt in (the app writes a marker file); when they
; then uninstall, the shop data goes with it. It runs only in the standalone
; uninstaller — an upgrade has to keep the data — and only for the app's
; own data dir (%LOCALAPPDATA%\in.paintkiduakan.master), which is where the
; DB, keystore, log and snapshots live.

!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
    Call un.pkbPreUninstall
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend

; Returns 1 in $0 if paintkiduakan-master.exe is running, 0 otherwise.
; Branches on `find`'s exit code (0=found, 1=not-found), not on `tasklist`'s
; exit code (always 0).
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

; Ask a running instance to quit so its files are unlocked before the wipe.
; Best effort: the uninstaller must not abort, because the installer runs
; the old uninstaller and treats a non-zero exit as a failed upgrade.
Function un.pkbQuitRunningApp
    Call un.pkbIsProcessRunning
    ${If} $0 == 0
        Return
    ${EndIf}

    ; The new invocation forwards `--graceful-quit` through
    ; tauri_plugin_single_instance; the running instance emits
    ; app://graceful-quit-requested, saves drafts and exits.
    ExecWait '"$INSTDIR\paintkiduakan-master.exe" --graceful-quit' $R1

    ; poll up to ~10s (20 × 500ms)
    ${For} $R2 1 20
        Sleep 500
        Call un.pkbIsProcessRunning
        ${If} $0 == 0
            Return
        ${EndIf}
    ${Next}
FunctionEnd

Function un.pkbPreUninstall
    Call un.pkbQuitRunningApp
    Call un.pkbWipeIfOptedIn
FunctionEnd

; Wipe the app data dir when the user opted in to "erase my data on
; uninstall". The marker lives in the app's own data dir, which is where the
; DB, keystore, log and snapshots are.
Function un.pkbWipeIfOptedIn
    ; The installer's own uninstall section runs here too — that is the
    ; upgrade path, where the shop data has to survive. Only the standalone
    ; uninstaller may remove it.
    ${GetFileName} "$EXEPATH" $0
    ${If} $0 != "uninstall.exe"
        Return
    ${EndIf}

    ${IfNot} ${FileExists} "$LOCALAPPDATA\in.paintkiduakan.master\pkb-wipe-on-uninstall.marker"
        Return
    ${EndIf}

    ; RMDir /r recursively removes the directory and its contents. We ignore
    ; the error code — this is best-effort, and a future reinstall will
    ; recreate the directory anyway.
    RMDir /r "$LOCALAPPDATA\in.paintkiduakan.master"
FunctionEnd
