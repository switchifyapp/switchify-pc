param(
  # Rust target triple the package was built for. Defaults to the host.
  [string]$Target,
  # The folder a Tauri NSIS build generated. Defaults to that target's.
  [string]$TemplateDirectory
)

# Tests src-tauri/windows/installer-hooks.nsh with the Tauri template's own
# running-app check, on folders made here. Nothing is installed, and the
# Switchify PC installed on this computer is not touched: the stand-in app is
# matched by its path inside the test folder.

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'WindowsTarget.ps1')
$root = Split-Path -Parent $PSScriptRoot
if (-not $TemplateDirectory) {
  $windowsTarget = Resolve-WindowsTarget $Target (Find-Rustc)
  $TemplateDirectory = Join-Path $root "src-tauri\target\$($windowsTarget.ReleaseRelative)\nsis\$($windowsTarget.Nsis)"
}
if (-not (Test-Path -LiteralPath (Join-Path $TemplateDirectory 'process.nsh'))) {
  throw "No generated NSIS template in $TemplateDirectory. Build the Windows package first."
}
# Tauri downloads NSIS here the first time it builds a Windows package, into
# a folder named for the NSIS version. Use the one it downloaded last.
$tools = Join-Path $env:LOCALAPPDATA 'tauri'
$makensis = Get-ChildItem -LiteralPath $tools -Directory -Filter 'NSIS*' -ErrorAction SilentlyContinue |
  Sort-Object CreationTimeUtc -Descending |
  ForEach-Object { Join-Path $_.FullName 'makensis.exe' } |
  Where-Object { Test-Path -LiteralPath $_ } |
  Select-Object -First 1
if (-not $makensis) { throw "makensis.exe was not found under $tools. Build the Windows package first." }

$work = Join-Path ([IO.Path]::GetTempPath()) "switchify-hooks-test-$([guid]::NewGuid().ToString('N'))"
$started = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()
$payload = Join-Path $work 'new-program.bin'

function Build-Program([string]$Name, [string[]]$Defines) {
  $out = Join-Path $work $Name
  $arguments = @('/V2', "/DOUT=$out") + ($Defines | ForEach-Object { "/D$_" }) +
    (Join-Path $PSScriptRoot 'installer-hooks-test.nsi')
  $output = & $makensis @arguments
  if ($LASTEXITCODE -ne 0) { throw "makensis failed for $Name`n$($output -join "`n")" }
  return $out
}

function Get-ProgramFile([string]$Folder) {
  return Join-Path $Folder 'switchify-pc.exe'
}

# An install folder with $Program as its program file and a file of the old
# runtime. The space in its name is deliberate: the real one is in
# "Program Files".
function New-Install([string]$Name, [string]$Program) {
  $install = Join-Path $work "$Name\Switchify PC"
  New-Item -ItemType Directory -Path (Join-Path $install 'resources\textslinger\runtime') | Out-Null
  Copy-Item -LiteralPath $Program -Destination (Get-ProgramFile $install)
  Set-Content -LiteralPath (Join-Path $install 'resources\textslinger\runtime\old.txt') -Value 'old'
  return $install
}

# Starts the program file in $Folder, which is the install folder or another
# name for it.
function Start-Copy([string]$Folder, [string]$Arguments) {
  $options = @{ FilePath = Get-ProgramFile $Folder; WindowStyle = 'Hidden'; PassThru = $true }
  if ($Arguments) { $options.ArgumentList = $Arguments }
  $copy = Start-Process @options
  $started.Add($copy)
  return $copy
}

# Another program that keeps the program file open, as security software
# does. $Share is what it lets others do with the file meanwhile.
function Start-Holder([string]$Install, [string]$Share) {
  $ready = Join-Path $Install 'holder-ready.txt'
  $env:SWITCHIFY_TEST_FILE = Get-ProgramFile $Install
  $env:SWITCHIFY_TEST_READY = $ready
  $command = "`$f = [IO.File]::Open(`$env:SWITCHIFY_TEST_FILE, 'Open', 'Read', '$Share'); Set-Content -LiteralPath `$env:SWITCHIFY_TEST_READY -Value 1; Start-Sleep 600"
  $holder = Start-Process -FilePath powershell.exe -WindowStyle Hidden -PassThru `
    -ArgumentList '-NoProfile', '-NonInteractive', '-Command', "`"$command`""
  $started.Add($holder)
  for ($waited = 0; -not (Test-Path -LiteralPath $ready); $waited++) {
    if ($waited -ge 150) { throw 'The program holding the file open did not start.' }
    Start-Sleep -Milliseconds 200
  }
  Remove-Item -LiteralPath $ready
  return $holder
}

# NSIS takes the folder from /D=, which must come last and unquoted.
function Invoke-Program([string]$Program, [string]$Install) {
  return (Start-Process -FilePath $Program -ArgumentList "/S /D=$Install" -Wait -PassThru).ExitCode
}

function Assert-That([bool]$Condition, [string]$Message) {
  if (-not $Condition) { throw $Message }
}

function Test-SameFile([string]$Left, [string]$Right) {
  return (Get-FileHash -LiteralPath $Left).Hash -eq (Get-FileHash -LiteralPath $Right).Hash
}

# A test of what happens to a running copy shows nothing if the copy has
# already gone.
function Assert-Running([System.Diagnostics.Process]$Copy) {
  Assert-That (-not $Copy.HasExited) 'the stand-in app stopped before the test'
}

# Where the hooks move the old program file.
function Get-MovedAsideFile([string]$Install) {
  return "$(Get-ProgramFile $Install).old"
}

function Assert-NothingMovedAside([string]$Install) {
  Assert-That (-not (Test-Path -LiteralPath (Get-MovedAsideFile $Install))) 'the old program file was left moved aside'
}

function Assert-Installed([string]$Install, [int]$ExitCode) {
  Assert-That ($ExitCode -eq 0) "the installer stopped with exit code $ExitCode"
  Assert-That (Test-SameFile (Get-ProgramFile $Install) $payload) 'the new program file was not written'
  Assert-NothingMovedAside $Install
  Assert-That (-not (Test-Path -LiteralPath (Join-Path $Install 'resources\textslinger\runtime'))) 'the old runtime was not removed'
}

# For cases the template's check is left to decide. Where Restart Manager can
# close what it finds, the install goes ahead; where it cannot, the install
# stops with the old version whole.
function Assert-InstalledOrUnchanged([string]$Install, [int]$ExitCode, [string]$OldProgram) {
  if ($ExitCode -eq 0) {
    Assert-Installed $Install $ExitCode
    return
  }
  Assert-That (Test-SameFile (Get-ProgramFile $Install) $OldProgram) 'the old program file was changed'
  Assert-NothingMovedAside $Install
  Assert-That (Test-Path -LiteralPath (Join-Path $Install 'resources\textslinger\runtime\old.txt')) 'the old runtime was removed'
}

function Assert-Uninstalled([string]$Install, [int]$ExitCode) {
  Assert-That ($ExitCode -eq 0) "the uninstaller stopped with exit code $ExitCode"
  Assert-That (-not (Test-Path -LiteralPath (Get-ProgramFile $Install))) 'the program file was not removed'
  Assert-NothingMovedAside $Install
}

# Starts a copy through another name for the install folder, a junction.
# Windows reports that copy under the junction's name, so the hooks' search by
# path misses it, and its file can be moved but not deleted while it runs.
# ping.exe stands in for the app because it does not keep its own file open.
# $Prepare, if given, changes the install folder before the installer runs.
function Assert-NotInstalledOverMissedCopy([string]$Name, [scriptblock]$Prepare) {
  $install = New-Install $Name $ping
  $alias = Join-Path $work "$Name\Linked"
  New-Item -ItemType Junction -Path $alias -Target $install | Out-Null
  try {
    $copy = Start-Copy $alias '-n 600 127.0.0.1'
    $reported = (Get-CimInstance Win32_Process -Filter "ProcessId=$($copy.Id)").ExecutablePath
    Assert-That ($reported -ne (Get-ProgramFile $install)) 'Windows reported the copy under the install folder, so the search finds it'
    if ($Prepare) { & $Prepare $install }
    Assert-Running $copy
    $code = Invoke-Program $installer $install
  } finally {
    # Not the folder it points to.
    [IO.Directory]::Delete($alias)
  }
  Assert-InstalledOrUnchanged $install $code $ping
  Assert-That ($code -ne 0 -or $copy.HasExited) 'the program file was replaced under a running copy'
}

$scenarios = [ordered]@{
  'installs into an empty folder' = {
    $install = Join-Path $work 'empty\Switchify PC'
    Assert-Installed $install (Invoke-Program $installer $install)
  }
  'replaces the program file when nothing is running' = {
    $install = New-Install 'idle' $app
    Assert-Installed $install (Invoke-Program $installer $install)
  }
  'replaces the program file when an old one was left beside it' = {
    $install = New-Install 'leftover' $app
    Copy-Item -LiteralPath $app -Destination (Get-MovedAsideFile $install)
    Assert-Installed $install (Invoke-Program $installer $install)
  }
  # What an earlier run leaves if it stops with the program file moved aside.
  'puts back a program file an earlier run left moved aside, then installs' = {
    $install = New-Install 'moved-aside' $app
    Move-Item -LiteralPath (Get-ProgramFile $install) -Destination (Get-MovedAsideFile $install)
    Assert-Installed $install (Invoke-Program $installer $install)
  }
  'stops a running copy, then installs' = {
    $install = New-Install 'running' $app
    $copy = Start-Copy $install
    Assert-Running $copy
    Assert-Installed $install (Invoke-Program $installer $install)
    Assert-That $copy.HasExited 'the running copy was not stopped'
  }
  'installs while another program has the program file open, and leaves that program running' = {
    $install = New-Install 'held' $app
    $holder = Start-Holder $install 'ReadWrite,Delete'
    Assert-Installed $install (Invoke-Program $installer $install)
    Assert-That (-not $holder.HasExited) 'the other program was closed'
  }
  'stops a running copy while another program has the program file open' = {
    $install = New-Install 'running-and-held' $app
    $copy = Start-Copy $install
    $holder = Start-Holder $install 'ReadWrite,Delete'
    Assert-Running $copy
    Assert-Installed $install (Invoke-Program $installer $install)
    Assert-That $copy.HasExited 'the running copy was not stopped'
    Assert-That (-not $holder.HasExited) 'the other program was closed'
  }
  # The holder does not let the file be moved.
  'leaves the template to decide when the program file cannot be moved' = {
    $install = New-Install 'locked' $app
    Start-Holder $install 'Read' | Out-Null
    Assert-InstalledOrUnchanged $install (Invoke-Program $installer $install) $app
  }
  'puts the program file back for a copy started through another name for the folder' = {
    Assert-NotInstalledOverMissedCopy 'alias' $null
  }
  # What an earlier run leaves if it could not put the file back.
  'does not install over a missed copy still running from a program file left moved aside' = {
    Assert-NotInstalledOverMissedCopy 'alias-moved-aside' {
      param($install)
      Move-Item -LiteralPath (Get-ProgramFile $install) -Destination (Get-MovedAsideFile $install)
    }
  }
  'uninstalls while another program has the program file open, and leaves that program running' = {
    $install = New-Install 'uninstall-held' $app
    $holder = Start-Holder $install 'ReadWrite,Delete'
    Assert-Uninstalled $install (Invoke-Program $uninstaller $install)
    Assert-That (-not $holder.HasExited) 'the other program was closed'
  }
  'uninstalls a program file an earlier run left moved aside' = {
    $install = New-Install 'uninstall-moved-aside' $app
    Move-Item -LiteralPath (Get-ProgramFile $install) -Destination (Get-MovedAsideFile $install)
    Assert-Uninstalled $install (Invoke-Program $uninstaller $install)
  }
  'stops a running copy while another program has the program file open, then uninstalls' = {
    $install = New-Install 'uninstall-running-and-held' $app
    $copy = Start-Copy $install
    $holder = Start-Holder $install 'ReadWrite,Delete'
    Assert-Running $copy
    Assert-Uninstalled $install (Invoke-Program $uninstaller $install)
    Assert-That $copy.HasExited 'the running copy was not stopped'
    Assert-That (-not $holder.HasExited) 'the other program was closed'
  }
}

$failed = 0
New-Item -ItemType Directory -Path $work | Out-Null
try {
  Set-Content -LiteralPath $payload -Value 'the new program file' -NoNewline
  $ping = Join-Path $env:SystemRoot 'System32\ping.exe'
  $app = Build-Program 'app.exe' @('APP')
  $harness = @(
    "TEMPLATE=$TemplateDirectory",
    "HOOKS=$(Join-Path $root 'src-tauri\windows\installer-hooks.nsh')",
    "PAYLOAD=$payload"
  )
  $installer = Build-Program 'install.exe' $harness
  $uninstaller = Build-Program 'uninstall.exe' ($harness + 'UNINSTALL')
  foreach ($name in $scenarios.Keys) {
    try {
      & $scenarios[$name]
      Write-Output "ok   $name"
    } catch {
      $failed++
      Write-Output "FAIL $name`: $($_.Exception.Message)"
    }
  }
} finally {
  foreach ($process in $started) {
    if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
  }
  Remove-TemporaryDirectory $work
}
if ($failed -gt 0) { throw "$failed installer hook test(s) failed." }
Write-Output "Installer hooks: $($scenarios.Count) tests passed."
