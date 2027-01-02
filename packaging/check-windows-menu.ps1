[CmdletBinding()]
param([Parameter(Mandatory)][IntPtr]$Window, [Parameter(Mandatory)][string]$Sample)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class SigilWindowMenu {
    [DllImport("user32.dll")] public static extern IntPtr GetMenu(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr menu, int index);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] public static extern uint GetMenuItemID(IntPtr menu, int index);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern int GetMenuStringW(IntPtr menu, uint item, StringBuilder output, int length, uint flags);
    [DllImport("user32.dll", SetLastError=true)]
    public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);
}
'@
$bar = [SigilWindowMenu]::GetMenu($Window)
if ($bar -eq 0 -or [SigilWindowMenu]::GetMenuItemCount($bar) -ne 4) { throw "Expected native menu bar" }
$actions = @{}
for ($group = 0; $group -lt 4; $group++) {
    $sub = [SigilWindowMenu]::GetSubMenu($bar, $group)
    for ($i = 0; $i -lt [SigilWindowMenu]::GetMenuItemCount($sub); $i++) {
        $label = [System.Text.StringBuilder]::new(256)
        $null = [SigilWindowMenu]::GetMenuStringW($sub, $i, $label, 256, 0x400)
        $actions[$label.ToString().Replace('&', '')] = [SigilWindowMenu]::GetMenuItemID($sub, $i)
    }
}
foreach ($command in @('Duplicate lines', 'Save')) {
    if (!$actions.ContainsKey($command)) { throw "Missing native menu command $command" }
    $id = [UIntPtr]::new([uint32]$actions[$command])
    if (![SigilWindowMenu]::PostMessageW($Window, 0x111, $id, [IntPtr]::Zero)) { throw "Cannot post $command" }
    Start-Sleep -Milliseconds 450
}
for ($i = 0; $i -lt 40; $i++) {
    if (((Get-Content -LiteralPath $Sample -Raw) -replace '\r', '').TrimEnd() -eq "fn main() {}`nfn main() {}") {
        Write-Output "Native menu commands duplicated and saved the installed editor sample."
        return
    }
    Start-Sleep -Milliseconds 200
}
throw "Native menu sample contents differ"
