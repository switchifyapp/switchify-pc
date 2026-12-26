; Runs the installer hooks, then the Tauri template's running-app check, on a
; folder a test made, so the hooks are tested without installing Switchify PC.
; Test-InstallerHooks.ps1 builds and runs it, and passes:
;   OUT       the program to write
;   TEMPLATE  the folder a Tauri NSIS build generated (process.nsh, plugins)
;   HOOKS     the installer hooks file
;   PAYLOAD   the file standing in for the new program file
; With APP defined it builds a stand-in for a running Switchify PC instead: a
; program that waits. With UNINSTALL defined it runs the uninstaller's steps.
Unicode true
Name "Switchify PC installer hooks test"
OutFile "${OUT}"
RequestExecutionLevel user
SilentInstall silent

!ifdef APP

Section
  Sleep 600000
SectionEnd

!else

!addplugindir "${TEMPLATE}\Plugins\x86-unicode"
!include LogicLib.nsh
!include FileFunc.nsh
!include "Win\RestartManager.nsh"
!define MAINBINARYNAME "switchify-pc"
!define PRODUCTNAME "Switchify PC"
Var PassiveMode
Var UpdateMode
!include "${HOOKS}"
!include "${TEMPLATE}\console.nsh"
!include "${TEMPLATE}\process.nsh"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
!include "${TEMPLATE}\English.nsh"

Section
  SetOutPath $INSTDIR
  !ifdef UNINSTALL
    ; Not the whole uninstall hook: it also removes the startup entries of the
    ; Switchify PC installed on this computer.
    !insertmacro SWITCHIFY_CLOSE_RUNNING_COPIES
    !insertmacro SWITCHIFY_FREE_PROGRAM_FILE
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    Delete "$INSTDIR\${MAINBINARYNAME}.exe"
  !else
    !insertmacro NSIS_HOOK_PREINSTALL
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    File "/oname=$INSTDIR\${MAINBINARYNAME}.exe" "${PAYLOAD}"
  !endif
SectionEnd

!endif
