; Silent harness for the exact directory check used in the installer.
; No registry access, installation, uninstallation or file writes.
Unicode true
RequestExecutionLevel user
SilentInstall silent
Name "Beta installation directory check"
OutFile "${OUTFILE}"
!include "LogicLib.nsh"
!define EXE "faforever-client-beta.exe"
!define PRODUCT "FAForever Client Beta"
!include "check-folder.nsh"

Section
  StrCpy $0 "$EXEDIR\registered"
  Call ValidateFolder
SectionEnd
