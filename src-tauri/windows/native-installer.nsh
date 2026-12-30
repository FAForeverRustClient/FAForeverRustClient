; Additions to Tauri's installer for the native client
; (tauri.native-installer.conf.json, scripts/bundle-native-client.mjs).
;
; The native client is installed under the classic client's executable name, so
; the shortcuts, taskbar pins, links and replay associations of an earlier
; version keep working. Versions 1.2.0 and 1.2.1 installed it a second time as
; faforever-client-native.exe; that copy is removed here.

!define FAF_OLD_NATIVE "faforever-client-native.exe"

; An update is started by the client it replaces, which is still closing.
; Windows keeps a running executable locked, so wait for both names. The old
; copy is deleted, the main one is only probed: Tauri's own check follows and
; ends it when it does not close by itself. The old copy gets the same check
; after ten seconds: 1.2.0 and 1.2.1 start the installer and never close (#949).
; That check ends it in an update and asks first when a person runs the
; installer. It uses $R0 to $R3, so the count starts again after it.
!macro FAF_WAIT_FOR_CLIENTS
  StrCpy $R2 0
  StrCpy $R7 0
  ${While} ${FileExists} "$INSTDIR\${FAF_OLD_NATIVE}"
    ClearErrors
    Delete "$INSTDIR\${FAF_OLD_NATIVE}"
    ${IfNot} ${Errors}
      ${Break}
    ${EndIf}
    IntOp $R2 $R2 + 1
    ${If} $R7 = 0
    ${AndIf} $R2 > 20
      !insertmacro CheckIfAppIsRunning "${FAF_OLD_NATIVE}" "${PRODUCTNAME}"
      StrCpy $R7 1
      StrCpy $R2 0
    ${EndIf}
    ${If} $R2 > 60
      MessageBox MB_OK|MB_ICONSTOP "FAForever Client is still running. Close it and try again." /SD IDOK
      Abort
    ${EndIf}
    Sleep 500
  ${EndWhile}

  ${If} $UpdateMode = 1
    StrCpy $R2 0
    ${While} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ClearErrors
      FileOpen $R3 "$INSTDIR\${MAINBINARYNAME}.exe" a
      ${IfNot} ${Errors}
        FileClose $R3
        ${Break}
      ${EndIf}
      IntOp $R2 $R2 + 1
      ${If} $R2 > 60
        ${Break}
      ${EndIf}
      Sleep 500
    ${EndWhile}
  ${EndIf}
  ClearErrors
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro FAF_WAIT_FOR_CLIENTS
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro FAF_WAIT_FOR_CLIENTS
!macroend

; A taskbar pin made from the running native client names the removed copy.
; The Go ICE adapter was bundled up to 1.2.1 and is downloaded by the client
; now. The uninstaller only knows this version's files, so an old one left here
; would also keep the folder from being removed.
!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\natives\faf-pioneer.exe"
  StrCpy $R4 "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
  FindFirst $R5 $R6 "$R4\*.lnk"
  ${While} $R6 != ""
    !insertmacro IsShortcutTarget "$R4\$R6" "$INSTDIR\${FAF_OLD_NATIVE}"
    Pop $0
    ${If} $0 = 1
      !insertmacro SetShortcutTarget "$R4\$R6" "$INSTDIR\${MAINBINARYNAME}.exe"
    ${EndIf}
    FindNext $R5 $R6
  ${EndWhile}
  FindClose $R5
  ClearErrors
!macroend
