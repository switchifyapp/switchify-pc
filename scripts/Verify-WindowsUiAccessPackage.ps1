param(
  # Rust target triple the package was built for. Defaults to the host.
  [string]$Target
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'WindowsTarget.ps1')
$root = Split-Path -Parent $PSScriptRoot
$windowsTarget = Resolve-WindowsTarget $Target (Find-Rustc)
$releaseDirectory = Join-Path $root "src-tauri\target\$($windowsTarget.ReleaseRelative)"
$main = Join-Path $releaseDirectory 'switchify-pc.exe'
$launcher = Join-Path $releaseDirectory 'switchify-pc-startup.exe'
$cli = Join-Path $releaseDirectory 'switchify.exe'
$generatedInstaller = Join-Path $releaseDirectory "nsis\$($windowsTarget.Nsis)\installer.nsi"
$installer = Get-ChildItem (Join-Path $releaseDirectory 'bundle\nsis') -Filter "*_$($windowsTarget.Nsis)-setup.exe" |
  Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName

function Get-WindowsSdkTool([string]$Name) {
  $tool = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Filter $Name -Recurse |
    Where-Object { $_.FullName -match "\\(x64|arm64)\\$([regex]::Escape($Name))$" } |
    Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
  if (-not $tool) { throw "Windows SDK tool $Name was not found." }
  return $tool
}

function Assert-Manifest([string]$Executable, [string]$Level, [string]$UiAccess) {
  if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw "Missing executable: $Executable" }
  $temporary = Join-Path ([System.IO.Path]::GetTempPath()) "switchify-$([guid]::NewGuid().ToString('N')).manifest"
  try {
    & (Get-WindowsSdkTool 'mt.exe') -nologo "-inputresource:$Executable;#1" "-out:$temporary"
    if ($LASTEXITCODE -ne 0) { throw "Could not extract the manifest from $Executable." }
    [xml]$manifest = Get-Content -LiteralPath $temporary -Raw
    $node = $manifest.SelectSingleNode("//*[local-name()='requestedExecutionLevel']")
    if (-not $node -or $node.level -ne $Level -or $node.uiAccess -ne $UiAccess) {
      throw "Unexpected manifest for $Executable. Expected level=$Level uiAccess=$UiAccess."
    }
  } finally {
    Remove-Item -LiteralPath $temporary -Force -ErrorAction SilentlyContinue
  }
}

function Assert-Signature([string]$Path) {
  $signature = Get-AuthenticodeSignature -LiteralPath $Path
  if ($signature.Status -eq 'Valid') { return }
  if ($env:SWITCHIFY_ALLOW_UNSIGNED_UIACCESS_PACKAGE -eq '1' -and $signature.Status -eq 'NotSigned') {
    Write-Warning "Accepting unsigned development artifact: $Path"
    return
  }
  throw "Invalid Authenticode signature for $Path. Status: $($signature.Status)"
}

Assert-Manifest $main 'asInvoker' 'true'
Assert-Manifest $launcher 'asInvoker' 'false'
Assert-Signature $main
Assert-Signature $launcher
Assert-Signature $cli
Assert-Signature $installer

if (-not (Test-Path -LiteralPath $generatedInstaller -PathType Leaf)) {
  throw "Generated NSIS script is missing: $generatedInstaller"
}
$installerScript = Get-Content -LiteralPath $generatedInstaller -Raw
foreach ($expected in @(
  '!define INSTALLMODE "perMachine"',
  'switchify-pc-startup.exe',
  'switchify.exe',
  'installer-hooks.nsh',
  'bridge.py',
  'neural.py'
)) {
  if (-not $installerScript.Contains($expected)) {
    throw "Generated NSIS script is missing: $expected"
  }
}

$configuration = Get-Content (Join-Path $root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
if ($configuration.bundle.windows.nsis.installMode -ne 'perMachine') {
  throw 'The Windows installer must use perMachine installation for UIAccess.'
}

Write-Output "Verified Windows UIAccess package: $installer"

# Inspect installed bytes: Tauri signs external binaries after the build copy.
$archiveTool = (Get-Command 7z -ErrorAction Stop).Source
$unpacked = Join-Path ([IO.Path]::GetTempPath()) "switchify-package-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $unpacked | Out-Null
try {
  & $archiveTool x $installer "-o$unpacked" -y | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'Could not extract the installer for verification.' }
  # The bundled TextSlinger runtime: every program and library signed, and
  # the installed copy answers a fixed request through the bridge.
  $runtimes = @(Get-ChildItem -LiteralPath $unpacked -Recurse -Directory -Filter 'runtime' |
    Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'manifest.json') })
  if ($runtimes.Count -ne 1) { throw 'Expected one installed TextSlinger runtime' }
  $runtimeBinaries = @(Get-ChildItem -LiteralPath $runtimes[0].FullName -Recurse -File |
    Where-Object { $_.Extension -in '.exe', '.dll', '.pyd' })
  if ($runtimeBinaries.Count -eq 0) { throw 'The installed TextSlinger runtime has no programs' }
  foreach ($binary in $runtimeBinaries) { Assert-Signature $binary.FullName }
  & node (Join-Path $PSScriptRoot 'check-textslinger-runtime.mjs') $unpacked
  if ($LASTEXITCODE -ne 0) { throw 'The installed TextSlinger runtime failed its check.' }
  # The installed switchify command-line tool runs and names its version.
  $installedCli = @(Get-ChildItem -LiteralPath $unpacked -Recurse -File -Filter 'switchify.exe')
  if ($installedCli.Count -ne 1) { throw 'Expected one installed switchify command-line tool' }
  Assert-Signature $installedCli[0].FullName
  # A cross build (ARM64 on an x64 signing runner) cannot run here.
  if (-not $windowsTarget.Cross) {
    $expectedVersion = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
    $cliVersion = & $installedCli[0].FullName --version
    if ($LASTEXITCODE -ne 0 -or $cliVersion -ne "switchify $expectedVersion (protocol 1)") {
      throw "The installed switchify tool did not report version $expectedVersion`: $cliVersion"
    }
  }
} finally {
  $resolved = [IO.Path]::GetFullPath($unpacked)
  $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
  if (-not $resolved.StartsWith($tempRoot, [StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid verification directory' }
  # Running the installed runtime can leave its DLLs briefly in use after the
  # process exits (the antivirus scanner, or the x64 emulation cache on ARM64).
  for ($attempt = 1; ; $attempt++) {
    try {
      Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop
      break
    } catch {
      if ($attempt -ge 10) { throw }
      Start-Sleep -Seconds (2 * $attempt)
    }
  }
}
