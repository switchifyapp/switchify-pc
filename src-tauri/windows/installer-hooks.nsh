; The template's running-app check asks Restart Manager which processes have
; the program file open, and aborts unless it can shut every one of them down.
; That stopped updates, installs and uninstalls in three ways:
;
; - Restart Manager cannot close a copy open in another user's session
;   ("Insufficient permissions to close Switchify PC", #1559).
; - In an update, the copy that started this installer can still be exiting
;   when the check runs ("Failed to kill Switchify PC", #1996).
; - It counts every process with the file open, not only Switchify PC. A
;   service such as security software cannot be shut down, so the check fails
;   even though the file could be replaced (#1996, tauri-apps/tauri#16809).
;
; An aborted update leaves the old version installed and nothing running, so
; these hooks close Switchify PC themselves and then clear the path the
; template checks.
;
; SWITCHIFY_CLOSE_RUNNING_COPIES stops copies of the installed executable
; (matched by path) in every session and waits for them to exit. The files are
; shared, so every copy has to close. It is a hard stop, not a request to
; close, so that copy's input cleanup does not run; the app does its cleanup
; before it starts an update. An interactive install or uninstall asks first.
; Passive and silent runs (in-app updates, deployments) stop them without
; asking. It leaves $0 as "10" only when it has looked and found no copy
; running: not "0", which a program standing in for a blocked PowerShell
; could also return. The path is passed in the environment, not in the script,
; and results come from exit codes because nsExec mixes stderr into the
; output.
!define SWITCHIFY_POWERSHELL '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -InputFormat None -OutputFormat Text -Command'
; Any error ends a script with exit code 1, so a failed search is never read
; as "none running".
!define SWITCHIFY_PS_START "$$ErrorActionPreference = 'Stop'; $$ProgressPreference = 'SilentlyContinue'; if (!$$env:SWITCHIFY_EXE) { exit 1 }"
!define SWITCHIFY_PS_COPIES "@(Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -eq $$env:SWITCHIFY_EXE })"

!macro SWITCHIFY_CLOSE_RUNNING_COPIES PROGRAM
  InitPluginsDir
  System::Call 'kernel32::SetEnvironmentVariable(t "SWITCHIFY_EXE", t "${PROGRAM}")'
  System::Call 'kernel32::SetEnvironmentVariable(t "SWITCHIFY_PIDS", t "$PLUGINSDIR\switchify-running-copies.txt")'
  ; Find the copies and save each one's process id and start time. Exit code
  ; 10 means none is running, 3 that one is open in another session, and 4
  ; that copies are open in this session only.
  nsExec::Exec /TIMEOUT=30000 `${SWITCHIFY_POWERSHELL} "${SWITCHIFY_PS_START}; $$own = (Get-Process -Id $$PID).SessionId; if ($$null -eq $$own) { exit 1 }; $$c = ${SWITCHIFY_PS_COPIES}; $$r = @($$c | ForEach-Object { try { '{0},{1}' -f $$_.ProcessId, (Get-Process -Id $$_.ProcessId).StartTime.ToFileTimeUtc() } catch {} }); Set-Content -LiteralPath $$env:SWITCHIFY_PIDS -Value $$r; if ($$c.Count -eq 0) { exit 10 }; if (@($$c | Where-Object { $$_.SessionId -ne $$own }).Count -gt 0) { exit 3 }; exit 4"`
  Pop $0
  ${If} $0 == "3"
  ${OrIf} $0 == "4"
    ${IfNot} ${Silent}
    ${AndIf} $PassiveMode <> 1
      ${If} $0 == "3"
        MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "${PRODUCTNAME} is open for another account on this computer. Continuing closes every open copy, and that person will need to start it again." /SD IDOK IDOK +2
        Abort "${PRODUCTNAME} is open for another account."
      ${Else}
        MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "${PRODUCTNAME} is running. Continuing closes it." /SD IDOK IDOK +2
        Abort "${PRODUCTNAME} is running."
      ${EndIf}
    ${EndIf}
    ; Stop only the saved copies. Each is opened first (skipped if that
    ; fails); with the handle held, its id cannot be reused, so its start
    ; time and path are checked then, and it is stopped and waited on through
    ; that handle. A process that took over a saved id is stopped only if it
    ; is itself a copy of the installed executable, which has to close
    ; anyway; nothing else is. All are stopped before any wait. Then look
    ; again: exit code 10 means no copy is running now, 5 that one still is.
    nsExec::Exec /TIMEOUT=30000 `${SWITCHIFY_POWERSHELL} "${SWITCHIFY_PS_START}; $$h = @(foreach ($$l in @(Get-Content -LiteralPath $$env:SWITCHIFY_PIDS)) { $$id, $$t = $$l -split ','; try { $$q = Get-Process -Id ([int]$$id); if (!$$q.Handle) { continue }; if ([string]$$q.StartTime.ToFileTimeUtc() -eq $$t -and (Get-CimInstance Win32_Process -Filter ('ProcessId=' + $$q.Id)).ExecutablePath -eq $$env:SWITCHIFY_EXE) { $$q } } catch {} }); $$h | ForEach-Object { try { $$_.Kill() } catch {} }; $$h | ForEach-Object { try { $$null = $$_.WaitForExit(10000) } catch {} }; $$h | ForEach-Object { $$_.Close() }; if (${SWITCHIFY_PS_COPIES}.Count -gt 0) { exit 5 }; exit 10"`
    Pop $0
  ${EndIf}
!macroend

; Tries ${OPERATION} up to ${TRIES} times, half a second apart, until it
; works. The error flag is set afterwards if it never did.
!macro SWITCHIFY_RETRY TRIES OPERATION
  Push $1
  StrCpy $1 0
  ${Do}
    ClearErrors
    ${OPERATION}
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 >= ${TRIES}
      SetErrors
      ${ExitDo}
    ${EndIf}
    Sleep 500
  ${Loop}
  Pop $1
!macroend

; Moves the program file back from where SWITCHIFY_FREE_PROGRAM_FILE put it.
; If Windows will not allow that for five seconds, the install stops, so
; nothing is written over a file still in use, and Windows is asked to move
; the file back at the next restart, so the installed version starts again
; then. MoveFileEx with only MOVEFILE_DELAY_UNTIL_REBOOT (4) does that
; without replacing a file put at the program's path in the meantime, which
; Rename /REBOOTOK would. If it cannot be scheduled, the next run of the
; installer moves the file back. The reason goes to the console too, as the
; template's own do, because a silent run shows nothing.
!macro SWITCHIFY_RESTORE_PROGRAM_FILE PROGRAM OLD
  !insertmacro SWITCHIFY_RETRY 10 'Rename "${OLD}" "${PROGRAM}"'
  ${If} ${Errors}
    System::Call 'kernel32::MoveFileEx(t "${OLD}", t "${PROGRAM}", i 4)'
    StrCpy $0 "${PRODUCTNAME} is still in use. Restart the computer, then try again."
    !insertmacro WriteErrorToConsole "$0$\n"
    Abort "$0"
  ${EndIf}
!macroend

; Restart Manager finds the processes using a file by its path. Once no copy
; of Switchify PC is running ($0 is "10"), move the old program file aside and
; delete it: whatever else still has it open keeps that old file, the path the
; template checks has nothing open on it, and the new file is written to a
; free path. A holder that does not allow the move is given ten seconds to
; let go. If the file cannot be moved, or no copy could be confirmed closed,
; nothing changes and the template's check decides, as it did before.
;
; Windows lets a file that is loaded as a program be moved but not deleted.
; That is a copy the search missed, one started through another name for the
; folder such as a short path or a junction, or another program that has
; loaded the file for a moment. The delete is given five seconds, then the
; file is moved back, so the template's check finds what is using it. The
; install never carries on with the program file moved aside and still in
; use. That holds for a later run too: one that finds the file still moved
; aside moves it back first.
!macro SWITCHIFY_FREE_PROGRAM_FILE PROGRAM OLD
  ${If} ${FileExists} "${OLD}"
  ${AndIfNot} ${FileExists} "${PROGRAM}"
    !insertmacro SWITCHIFY_RESTORE_PROGRAM_FILE "${PROGRAM}" "${OLD}"
  ${EndIf}
  ${If} $0 == "10"
  ${AndIf} ${FileExists} "${PROGRAM}"
    ; So a leftover cannot block the move.
    Delete "${OLD}"
    !insertmacro SWITCHIFY_RETRY 20 'Rename "${PROGRAM}" "${OLD}"'
    ${IfNot} ${Errors}
      !insertmacro SWITCHIFY_RETRY 10 'Delete "${OLD}"'
      ${If} ${Errors}
        !insertmacro SWITCHIFY_RESTORE_PROGRAM_FILE "${PROGRAM}" "${OLD}"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ClearErrors
!macroend

; Both steps, for the install and uninstall hooks.
!macro SWITCHIFY_CLOSE_AND_FREE PROGRAM
  !insertmacro SWITCHIFY_CLOSE_RUNNING_COPIES "${PROGRAM}"
  !insertmacro SWITCHIFY_FREE_PROGRAM_FILE "${PROGRAM}" "${PROGRAM}.old"
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Installing over an earlier version only adds and replaces files, so a file
  ; a newer TextSlinger runtime no longer ships (an older Python or numpy)
  ; would stay beside the new runtime. Remove the installed runtime first. This
  ; hook runs before Tauri checks for a running app, so check first: the
  ; runtime is removed only once the install will go ahead.
  !insertmacro SWITCHIFY_CLOSE_AND_FREE "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  StrCmp $INSTDIR "" +2
  RMDir /r "$INSTDIR\resources\textslinger\runtime"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro SWITCHIFY_CLOSE_AND_FREE "$INSTDIR\${MAINBINARYNAME}.exe"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "app.switchify.pc"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "app.switchify.pc"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Switchify PC"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Switchify PC"
  nsExec::ExecToStack 'schtasks.exe /Delete /TN "Switchify PC" /F'
  Pop $0
  Pop $1
!macroend

; In-app updates start this installer elevated with /UPDATE and, since #1560,
; /SWITCHIFY_RELAUNCH instead of /R, so the template does not start the app
; again itself. Its RunAsUser cannot create a UIAccess executable with the
; user's token (ERROR_ELEVATION_REQUIRED) and falls back to starting it from
; this elevated installer, so the app would run as an administrator, or as the
; admin whose credentials approved the update. Explorer is not UIAccess, so
; RunAsUser can start it as the signed-in user, and Explorer starts the app the
; way Start does: unelevated, with UIAccess granted by the Shell. Explorer
; cannot pass the app's launch arguments, so the window shows after an update.
; If that fails (no shell window, Secondary Logon off), RunAsUser cannot run
; the app either, so open it with ExecShell from this installer instead: an
; elevated app is better than none for a switch user. If even that fails, say
; so.
!macro SWITCHIFY_RELAUNCH_AS_USER
  nsis_tauri_utils::RunAsUser "$WINDIR\explorer.exe" '"$INSTDIR\${MAINBINARYNAME}.exe"'
  Pop $R0
  ${If} $R0 <> 0
    ClearErrors
    ExecShell "open" "$INSTDIR\${MAINBINARYNAME}.exe"
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONINFORMATION "${PRODUCTNAME} was updated. Open it from Start." /SD IDOK
    ${EndIf}
  ${EndIf}
!macroend

; Builds up to 1.16.1 still pass /R (passive or silent), and the template's
; .onInstSuccess would restart the app the elevated way. For those, relaunch
; through Explorer here and Quit, which skips .onInstSuccess. Install work is
; done by now; only the passive page's auto-close is left. SetErrorLevel keeps
; the exit code 0 (the updater does not wait for it anyway: it exits right
; after starting the installer).
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHELL_CONTEXT "Software\Classes\Switchify Panel\DefaultIcon" "" '$INSTDIR\icons\panel.ico,0'
  !insertmacro UPDATEFILEASSOC
  ; The finish page's "Run" and a non-update /R start the app with the
  ; template's RunAsUser, which falls back to ShellExecute from this elevated
  ; installer (#1564). The template defines those launches, so they cannot be
  ; changed here. A process started that way inherits this environment, and
  ; one RunAsUser or Explorer starts with the user's token does not, so the
  ; app sees this, finds itself elevated and hands itself to Explorer. See
  ; windows_installer_launch.rs.
  System::Call 'kernel32::SetEnvironmentVariable(t "SWITCHIFY_STARTED_BY_INSTALLER", t "1")'
  ${If} $UpdateMode = 1
    ClearErrors
    ${GetOptions} $CMDLINE "/SWITCHIFY_RELAUNCH" $R0
    ${IfNot} ${Errors}
      !insertmacro SWITCHIFY_RELAUNCH_AS_USER
    ${Else}
      ClearErrors
      ${GetOptions} $CMDLINE "/R" $R0
      ${IfNot} ${Errors}
        ${If} $PassiveMode = 1
        ${OrIf} ${Silent}
          !insertmacro SWITCHIFY_RELAUNCH_AS_USER
          SetErrorLevel 0
          Quit
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
