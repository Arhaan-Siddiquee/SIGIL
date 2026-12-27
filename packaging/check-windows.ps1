# Run on a fresh ephemeral Windows runner after per-user install and removal.
param([Parameter(Mandatory)][string]$App, [switch]$Removed)
$ErrorActionPreference = 'Stop'

function Assert-IntegrationState([string]$Name, [bool]$Present) {
    if ($Present -eq $Removed.IsPresent) {
        throw "Unexpected registration state for $Name (present=$Present, removed=$Removed)"
    }
}

$dir = Split-Path $App -Parent
$pathValue = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment").GetValue("Path", "")
Assert-IntegrationState 'Current user PATH' (($pathValue -split ';') -contains $dir)
$programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs)
$shortcut = Join-Path $programs "SIGIL.lnk"
Assert-IntegrationState 'Start menu shortcut' (Test-Path -LiteralPath $shortcut)
if (!$Removed) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    if ($link.TargetPath -ne $App) { throw "Incorrect Start menu shortcut" }
}
foreach ($key in @('*\shell\SIGIL', 'Directory\shell\SIGIL', 'SIGIL.Source', 'Applications\sigil-editor.exe')) {
    $suffix = if ($key -like '*\SIGIL') { '\command' } else { '\shell\open\command' }
    $path = "Software\Classes\$key$suffix"
    $command = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($path)
    Assert-IntegrationState $key ($null -ne $command)
    if ($command -and $command.GetValue('') -ne ('"' + $App + '" "%1"')) {
        throw "Unexpected command registered at $key"
    }
}
foreach ($ext in @("rs", "py", "cpp", "ts", "swift")) {
    $openWith = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\Classes\.$ext\OpenWithProgids")
    Assert-IntegrationState $ext ($openWith -and ($openWith.GetValueNames() -contains "SIGIL.Source"))
}
Write-Output "Verified PATH, Start menu, file and directory shell commands and Open With (removed=$Removed)."
