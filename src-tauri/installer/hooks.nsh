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
; Standalone uninstall can remove the two current-user app-ID directories.
; The app's headless helper verifies consent and confines deletion to those
; roots. Default encrypted backups and exports outside the roots stay put.

!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
    ; Tauri reads the checkbox before this hook and otherwise uses raw
    ; recursion later. Capture and disable that path before any branch.
    Push $UpdateMode
    Push $DeleteAppDataCheckboxState
    StrCpy $DeleteAppDataCheckboxState 0
    Call un.pkbWipeMode
    ${If} $0 != 0
        StrCpy $R5 $0
        ; This macro expands after Tauri adds the pinned plugin directory.
        nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
        Pop $0
        ${If} $0 == 0
            ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --graceful-quit'
            ${For} $R2 1 20
                Sleep 500
                nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
                Pop $0
                ${If} $0 != 0
                    ${Break}
                ${EndIf}
            ${Next}
        ${EndIf}
        StrCpy $R6 2
        ${If} $0 == 1
            ClearErrors
            ${If} $R5 == 2
                ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --pkb-uninstall-data --checked' $R6
            ${Else}
                ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --pkb-uninstall-data' $R6
            ${EndIf}
            ${If} ${Errors}
                StrCpy $R6 2
            ${EndIf}
        ${EndIf}
        ${If} $R6 != 0
            DetailPrint "App data removal could not be completed. Some app data may remain."
            MessageBox MB_OK|MB_ICONEXCLAMATION "App data removal could not be completed. Some app data may remain." /SD IDOK
            ClearErrors
        ${ElseIf} $R5 == 2
            ; Preserve only Tauri's app-owned registry cleanup after checkbox success.
            DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
            DeleteRegKey /ifempty SHCTX "${MANUKEY}"
            DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
            DeleteRegKey /ifempty HKCU "${MANUKEY}"
        ${EndIf}
    ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend

; Returns 0 for skip, 1 for stored consent, or 2 for checkbox consent.
Function un.pkbWipeMode
    Pop $R3 ; checkbox
    Pop $R4 ; update mode
    StrCpy $0 0
    ${If} $R4 == 1
        Return
    ${EndIf}

    ; NSIS 3.11 launches standalone uninstall as $TEMP\~nsu*.tmp\Un.exe.
    ; Tauri launches the installed uninstaller directly with _?= on reinstall.
    ${GetFileName} "$EXEPATH" $1
    ${GetFileName} "$EXEDIR" $2
    StrCpy $3 "$2" 4
    StrCpy $4 "$2" 4 -4
    ${GetParent} "$EXEDIR" $5
    StrCpy $6 "$TEMP"
    StrCpy $7 "$6" 1 -1
    ${If} $7 == "\"
        StrCpy $6 "$6" -1
    ${EndIf}
    ${If} $1 != "Un.exe"
    ${OrIf} $3 != "~nsu"
    ${OrIf} $4 != ".tmp"
    ${OrIf} $5 != $6
        Return
    ${EndIf}

    ${If} $R3 != 1
    ${AndIfNot} ${FileExists} "$APPDATA\in.paintkiduakan.master\pkb-wipe-on-uninstall.marker"
    ${AndIfNot} ${FileExists} "$LOCALAPPDATA\in.paintkiduakan.master\pkb-wipe-on-uninstall.marker"
        Return
    ${EndIf}
    StrCpy $0 1
    ${If} $R3 == 1
        StrCpy $0 2
    ${EndIf}
FunctionEnd
