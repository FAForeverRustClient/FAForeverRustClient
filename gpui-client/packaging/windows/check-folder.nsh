; Only a registered beta may replace an existing installation. A generic
; uninstall.exe or natives directory could belong to any other application.
; $0 is the registered InstallLocation.
Function ValidateFolder
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
  ${AndIf} ${FileExists} "$INSTDIR\uninstall.exe"
    GetFullPathName $0 "$0"
    GetFullPathName $1 "$INSTDIR"
    StrCmp $0 $1 accepted
  ${EndIf}

  ; A new or empty directory is fine. Skip the two directory entries.
  ; Treat only file/path not found as a new location. Lack of permission
  ; to list a directory does not prove that the directory is empty.
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i .r1 ?e'
  Pop $2
  StrCmp $1 -1 0 existing
  StrCmp $2 2 accepted
  StrCmp $2 3 accepted refused
existing:
  ClearErrors
  FindFirst $0 $1 "$INSTDIR\*.*"
  IfErrors refused
  ${While} $1 != ""
    ${If} $1 != "."
    ${AndIf} $1 != ".."
      FindClose $0
      Goto refused
    ${EndIf}
    FindNext $0 $1
  ${EndWhile}
  FindClose $0
  Goto accepted
refused:
  MessageBox MB_OK|MB_ICONEXCLAMATION "Choose an empty folder or the registered installation of ${PRODUCT}." /SD IDOK
  Abort
accepted:
  ClearErrors
FunctionEnd
