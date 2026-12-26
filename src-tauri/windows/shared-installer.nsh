; Additions to Tauri's installer for the build that carries both clients
; (tauri.shared-installer.conf.json).
;
; Tauri waits for its own executable only. An update started by the native
; client finds that one still closing, and Windows keeps a running executable
; locked, so wait for it here before the files are replaced.

!macro NSIS_HOOK_PREINSTALL
  StrCpy $R2 0
  ${While} ${FileExists} "$INSTDIR\faforever-client-native.exe"
    ClearErrors
    Delete "$INSTDIR\faforever-client-native.exe"
    ${IfNot} ${Errors}
      ${Break}
    ${EndIf}
    IntOp $R2 $R2 + 1
    ${If} $R2 > 60
      MessageBox MB_OK|MB_ICONSTOP "FAForever Client is still running. Close it and run the installer again." /SD IDOK
      Abort
    ${EndIf}
    Sleep 500
  ${EndWhile}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; An update may run the old uninstaller while the native client closes.
  StrCpy $R2 0
  ${While} ${FileExists} "$INSTDIR\faforever-client-native.exe"
    ClearErrors
    Delete "$INSTDIR\faforever-client-native.exe"
    ${IfNot} ${Errors}
      ${Break}
    ${EndIf}
    IntOp $R2 $R2 + 1
    ${If} $R2 > 60
      MessageBox MB_OK|MB_ICONSTOP "FAForever Client is still running. Close it and run the uninstaller again." /SD IDOK
      Abort
    ${EndIf}
    Sleep 500
  ${EndWhile}
!macroend
