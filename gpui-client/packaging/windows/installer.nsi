; Installer for the native client's beta on Windows.
;
; Built by the release workflow from a staged folder:
;
;   makensis /DVERSION=1.1.0 /DFILE_VERSION=1.1.0.0 /DSTAGE=<folder>
;            /DICON=<icon.ico> /DOUTFILE=<installer.exe> installer.nsi
;
; The folder holds `faf-gpui.exe` and the `natives` folder, laid out as the
; client expects in a release build: helpers beside the executable.
;
; It installs per user, next to the web client rather than over it, under its
; own name and uninstall entry. Settings stay where both clients keep them,
; so they are shared and an uninstall leaves them alone.
;
; The client starts an update with `/P /UPDATE /R` (see
; crates/faf-app/src/infra/client_update/installer.rs): `/P` installs without
; questions, `/UPDATE` keeps the shortcuts as they are, and `/R` starts the
; client again when done.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION | FILE_VERSION | STAGE | ICON | OUTFILE
  !error "VERSION, FILE_VERSION, STAGE, ICON and OUTFILE must be defined"
!endif

!define PRODUCT "FAForever Client Beta"
!define EXE "faforever-client-beta.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\com.faforever.rustclient.native"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"

VIProductVersion "${FILE_VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${PRODUCT} installer"
VIAddVersionKey "CompanyName" "FAForever"
VIAddVersionKey "LegalCopyright" "FAForever"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${PRODUCT}"

!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckInstallFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Update
Var Relaunch

; A folder with a `natives` folder but not this executable belongs to another
; program, most likely the web client, which keeps its helpers there too.
; Installing would replace them, and uninstalling would delete them.
Function CheckInstallFolder
  ${If} ${FileExists} "$INSTDIR\natives\*.*"
  ${AndIfNot} ${FileExists} "$INSTDIR\${EXE}"
    MessageBox MB_OK|MB_ICONEXCLAMATION "This folder holds another program's files. Choose an empty folder for ${PRODUCT}." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/P" $R1
  ${IfNot} ${Errors}
    SetSilent silent
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/R" $R1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
FunctionEnd

Section "Install"
  ; Again for a silent install, which shows no folder page.
  Call CheckInstallFolder
  SetOutPath "$INSTDIR"

  ; The client starts the update and then quits, so its executable can stay
  ; locked for a moment. Wait for it rather than fail the update.
  StrCpy $R2 0
  ${While} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    Delete "$INSTDIR\${EXE}"
    ${IfNot} ${Errors}
      ${Break}
    ${EndIf}
    IntOp $R2 $R2 + 1
    ${If} $R2 > 60
      MessageBox MB_OK|MB_ICONSTOP "${PRODUCT} is still running. Close it and run the installer again." /SD IDOK
      Abort
    ${EndIf}
    Sleep 500
  ${EndWhile}

  File "/oname=${EXE}" "${STAGE}\faf-gpui.exe"
  ; A helper a new version no longer ships must not linger.
  RMDir /r "$INSTDIR\natives"
  SetOutPath "$INSTDIR\natives"
  File /r "${STAGE}\natives\*.*"
  SetOutPath "$INSTDIR"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "FAForever"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"

  ; An update keeps the shortcuts the player kept or removed.
  ${If} $Update != 1
    CreateShortCut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\natives"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
