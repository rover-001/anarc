# Installs Anarc + anarc-ctl + CEF runtime on Windows and auto-registers the
# anarc MCP server and anarc-agent skill for detected agent harnesses.
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "anarc"),
    [switch]$NoShortcut,
    [switch]$NoAgentInstall,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$SourceDir = $null
foreach ($candidate in @(
    $ScriptDir,
    (Join-Path $ScriptDir "target\release")
)) {
    if ((Test-Path (Join-Path $candidate "anarc.exe")) -and (Test-Path (Join-Path $candidate "libcef.dll"))) {
        $SourceDir = $candidate
        break
    }
}
if (-not $SourceDir) {
    throw "Could not find anarc.exe and libcef.dll in $ScriptDir or $ScriptDir\target\release. Run 'cargo build --release --bin anarc --bin anarc-ctl' first."
}

Write-Host "==> Installing Anarc from $SourceDir to $InstallDir"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

function Copy-ReplaceFile {
    param([string]$Source, [string]$Dest)
    try {
        Copy-Item -Path $Source -Destination $Dest -Force -ErrorAction Stop
    } catch {
        $Old = "$Dest.old"
        if (Test-Path $Old) { Remove-Item -Path $Old -Force -ErrorAction SilentlyContinue }
        try {
            Move-Item -Path $Dest -Destination $Old -Force -ErrorAction Stop
            Copy-Item -Path $Source -Destination $Dest -Force -ErrorAction Stop
        } catch {
            Write-Warning "Skipped locked file $Dest (close running Anarc/MCP and re-run): $_"
        }
    }
}

foreach ($pattern in @("*.exe", "*.dll", "*.pak", "*.bin", "*.dat")) {
    Get-ChildItem -Path $SourceDir -Filter $pattern -File -ErrorAction SilentlyContinue | ForEach-Object {
        Copy-ReplaceFile -Source $_.FullName -Dest (Join-Path $InstallDir $_.Name)
    }
}

$LocalesDir = Join-Path $SourceDir "locales"
if (Test-Path $LocalesDir) {
    Copy-Item -Path $LocalesDir -Destination (Join-Path $InstallDir "locales") -Recurse -Force
}

foreach ($icoCandidate in @(
    (Join-Path $ScriptDir "assets\anarc.ico"),
    (Join-Path $SourceDir "anarc.ico")
)) {
    if (Test-Path $icoCandidate) {
        Copy-Item -Path $icoCandidate -Destination (Join-Path $InstallDir "anarc.ico") -Force
        break
    }
}

$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$CtlInstalled = Join-Path $InstallDir "anarc-ctl.exe"
if ((Test-Path $CtlInstalled) -and (Test-Path $CargoBin)) {
    Copy-ReplaceFile -Source $CtlInstalled -Dest (Join-Path $CargoBin "anarc-ctl.exe")
}

# Ensure InstallDir is on the User PATH so `anarc` and `anarc-ctl` work everywhere.
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathParts = @()
if ($UserPath) {
    $PathParts = $UserPath -split ";" | Where-Object { $_ -and $_.Trim() -ne "" }
}
if (-not ($PathParts | Where-Object { $_.TrimEnd("\") -ieq $InstallDir.TrimEnd("\") })) {
    $NewPath = (@($PathParts) + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    $env:Path = "$env:Path;$InstallDir"
    Write-Host "==> Added $InstallDir to User PATH"
}

if (-not $NoShortcut) {
    $StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    $ShortcutPath = Join-Path $StartMenu "Anarc.lnk"
    try {
        $WshShell = New-Object -ComObject WScript.Shell
        $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
        $Shortcut.TargetPath = Join-Path $InstallDir "anarc.exe"
        $Shortcut.WorkingDirectory = $InstallDir
        $IconPath = Join-Path $InstallDir "anarc.ico"
        if (Test-Path $IconPath) {
            $Shortcut.IconLocation = $IconPath
        }
        $Shortcut.Save()
        Write-Host "==> Created Start Menu shortcut: $ShortcutPath"
    } catch {
        Write-Warning "Could not create Start Menu shortcut: $_"
    }
}

if (-not $NoAgentInstall -and (Test-Path $CtlInstalled)) {
    Write-Host "==> Configuring agent MCP and anarc-agent skill"
    & $CtlInstalled install --auto
}

if (-not $NoLaunch) {
    $AnarcInstalled = Join-Path $InstallDir "anarc.exe"
    if (Test-Path $CtlInstalled) {
        Write-Host "==> Launching Anarc"
        & $CtlInstalled start
    } elseif (Test-Path $AnarcInstalled) {
        Write-Host "==> Launching Anarc"
        Start-Process -FilePath $AnarcInstalled -WorkingDirectory $InstallDir
    }
}

Write-Host "==> Done. Run 'anarc' or 'anarc-ctl doctor' to verify."
