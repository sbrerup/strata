# Install the built program for this Windows account and add it to the Start menu:
#   powershell -ExecutionPolicy Bypass -File windows\install.ps1
# To remove Strata, delete the folder and the shortcut.
param([string]$Folder = (Join-Path $env:LOCALAPPDATA 'Programs\Strata'))
$ErrorActionPreference = 'Stop'

$build = Join-Path (Split-Path $PSScriptRoot) 'build'
$cache = Join-Path $build 'CMakeCache.txt'
if (-not (Test-Path (Join-Path $build 'strata.exe')) -or -not (Test-Path $cache)) {
    throw 'Build Strata first. README.md has the commands.'
}
$cmake = (Select-String -Path $cache -Pattern '^CMAKE_COMMAND:INTERNAL=(.+)$').Matches[0].Groups[1].Value

# Windows locks a running program but lets it be renamed. Copies that are open,
# including any that an agent started, keep working until they close.
$program = Join-Path $Folder 'strata.exe'
$previous = Join-Path $Folder "strata-$(Get-Date -Format yyyyMMddHHmmss).old"
if (Test-Path $program) { Rename-Item $program $previous }
& $cmake --install $build --prefix $Folder | Out-Null
if ($LASTEXITCODE -ne 0) {
    if ((Test-Path $previous) -and -not (Test-Path $program)) { Rename-Item $previous $program }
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
