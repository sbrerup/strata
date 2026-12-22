# Install the built program for this Windows account and add it to the Start menu:
#   cargo build --release
#   powershell -ExecutionPolicy Bypass -File windows\install.ps1
# Another place: add -Folder and a path. Strata may be open. Run it again to update.
# To remove Strata, delete %LOCALAPPDATA%\Programs\Strata and the shortcut in the Start menu.
param([string]$Folder = (Join-Path $env:LOCALAPPDATA 'Programs\Strata'))
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$built = Join-Path $root 'target\release\strata.exe'
$skill = Join-Path $root 'skills\strata'
if (-not (Test-Path $built)) { throw 'Build Strata first. README.md has the commands.' }
New-Item -ItemType Directory -Force (Join-Path $Folder 'skills') | Out-Null

# Windows locks a running program but lets it be renamed. Copies that are open,
# including any that an agent started, keep working until they close.
$program = Join-Path $Folder 'strata.exe'
$previous = Join-Path $Folder "strata-$(Get-Date -Format yyyyMMddHHmmss).old"
if (Test-Path $program) { Rename-Item $program $previous }
try {
    Copy-Item $built $program
    Copy-Item $skill (Join-Path $Folder 'skills') -Recurse -Force
} catch {
    if (Test-Path $previous) { Move-Item $previous $program -Force }
    throw 'Strata could not be installed. Close it and try again.'
}
Get-ChildItem $Folder -Filter 'strata-*.old' | Remove-Item -ErrorAction SilentlyContinue

$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Strata.lnk'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = $program
$link.WorkingDirectory = [Environment]::GetFolderPath('MyDocuments')
$link.Description = 'Edit 3D builds, Litematica schematics and Axiom blueprints'
$link.Save()
"Installed $program"
"Start menu: $shortcut"
