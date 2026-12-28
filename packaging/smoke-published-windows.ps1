# Exercise the pinned public downloads on an ephemeral GitHub Windows desktop.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:SIGIL_RUNNER -ne 'github-hosted' -or !$IsWindows -or !$env:RUNNER_TEMP) {
    throw 'This test installs and removes the public build on a fresh hosted Windows runner only.'
}
$work = Join-Path $env:RUNNER_TEMP ("SIGIL downloads " + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
$raw = Get-Content website/releases.js -Raw
$release = ($raw -replace '^window\.sigilRelease = ', '' -replace ';\s*$', '') | ConvertFrom-Json
$tag = $release.tag_name
if ($tag -notmatch '^v\d+\.\d+\.\d+(-[a-z0-9.-]+)?$') { throw "Invalid version" }
$cpu = switch ($env:RUNNER_ARCH) {
    'ARM64' { 'aarch64' }
    'X64' { 'x86_64' }
    default { throw 'Unsupported CPU' }
}
function Receive-Preview([string]$suffix) {
    $name = "SIGIL-$($tag.Substring(1))-windows-$cpu-$suffix"
    $asset = @($release.assets | Where-Object name -CEQ $name)
    $url = "https://github.com/Arhaan-Siddiquee/SIGIL/releases/download/$tag/$name"
    if ($asset.Count -ne 1 -or $asset[0].browser_download_url -cne $url) { throw "Bad release link for $name" }
    $path = Join-Path $work $name
    curl.exe -fsSL --proto '=https' --proto-redir '=https' --max-time 120 --retry 3 -o $path $url
    if ($LASTEXITCODE -or (Get-Item $path).Length -ne $asset[0].size -or
        "sha256:$((Get-FileHash $path -Algorithm SHA256).Hash)" -ne $asset[0].digest) {
        throw "Invalid download for $name"
    }
    Write-Host "Verified $name"
    return $path
}
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class EditorWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int L,T,R,B; }
    [StructLayout(LayoutKind.Sequential)] struct Point { public int X,Y; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    public static uint Owner(IntPtr hwnd) {
        uint pid;
        GetWindowThreadProcessId(hwnd, out pid);
        return pid;
    }
    // On a disposable hosted desktop, click the middle of SIGIL's title bar.
    // Never click through an overlay or target a different process.
    public static bool ActivateByPointer(IntPtr hwnd, uint pid) {
        Rect r;
        Point p;
        if (Owner(hwnd) != pid || !GetWindowRect(hwnd, out r) || r.R-r.L < 400 || r.B-r.T < 200) return false;
        int x = r.L+(r.R-r.L)/2, y = r.T+16;
        SetWindowPos(hwnd, new IntPtr(-1),0,0,0,0,3);
        try {
            if (!SetCursorPos(x,y)) return false;
            System.Threading.Thread.Sleep(200);
            if (!GetCursorPos(out p) || p.X!=x || p.Y!=y || WindowFromPoint(p)!=hwnd || Owner(hwnd)!=pid) return false;
            mouse_event(2,0,0,0,UIntPtr.Zero);
            mouse_event(4,0,0,0,UIntPtr.Zero);
            return true;
        } finally {
            SetWindowPos(hwnd, new IntPtr(-2),0,0,0,0,3);
        }
    }
}
'@
function Get-ForegroundProcess {
    $ownerId = [EditorWindow]::Owner([EditorWindow]::GetForegroundWindow())
    return (Get-Process -Id $ownerId -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty ProcessName)
}
function Send-EditorKeys($process, [string]$keys, [switch]$FirstKey) {
    $process.Refresh()
    $window = $process.MainWindowHandle
    $clicked = $false
    if ($process.HasExited -or !$window) { throw 'Editor window closed' }
    # The hosted desktop can still be handing focus back from Setup. Only send
    # keys when our own process has the active window on this Windows session.
    for ($n = 0; $n -lt 24 -and [EditorWindow]::GetForegroundWindow() -ne $window; $n++) {
        if ($process.HasExited) { throw 'Editor quit during activation' }
        $null = [EditorWindow]::ShowWindowAsync($window, 9)
        $null = [EditorWindow]::SetForegroundWindow($window)
        if ($n -eq 4) {
            $shell = New-Object -ComObject WScript.Shell
            $null = $shell.AppActivate([int]$process.Id)
        }
        if ($n -eq 8) {
            $clicked = [EditorWindow]::ActivateByPointer($window, $process.Id)
            Write-Host "Verified title bar click delivered: $clicked"
        }
        Start-Sleep -Milliseconds 400
    }
    if ([EditorWindow]::GetForegroundWindow() -ne $window) {
        $ownerName = Get-ForegroundProcess
        # Some hosted ARM images present the OS welcome screen before we
        # even launch the editor. Never interact with or dismiss it.
        if ($FirstKey -and $cpu -eq 'aarch64' -and $script:initialOwner -eq 'WWAHost' -and
            $ownerName -eq 'WWAHost' -and !$clicked -and $process.Responding) {
            $script:blocked++
            $reason = "Keyboard check BLOCKED for $($process.Path) by the pre-existing Windows welcome host."
            Write-Host "::warning::$reason"
            Add-Content $env:GITHUB_STEP_SUMMARY $reason
            return $false
        }
        Write-Host "Foreground process: $ownerName. SIGIL window: $($process.MainWindowTitle)"
        throw "Editor never became active. Desktop session $($process.SessionId), editor $window, foreground $([EditorWindow]::GetForegroundWindow())"
    }
    [System.Windows.Forms.SendKeys]::SendWait($keys)
    Start-Sleep -Milliseconds 450
    return $true
}
function Confirm-Contents([string]$path, [string]$expected) {
    for ($i=0; $i -lt 80; $i++) {
        if ([IO.File]::ReadAllText($path) -ceq $expected) { return }
        Start-Sleep -Milliseconds 150
    }
    throw "Expected '$expected', got '$([IO.File]::ReadAllText($path))'"
}
function Test-Editing([string]$folder, [switch]$Portable) {
    $name = if ($Portable) { 'Portable' } else { 'Installed' }
    $file = Join-Path $work "$name example.rs"
    $original = "// $name example`r`nfn main() {}"
    [IO.File]::WriteAllText($file, $original)
    $bin = Join-Path $folder 'sigil-editor.exe'
    $env:SIGIL_HOME = Join-Path $work 'installed profile'
    if ($Portable) {
        $profileDir = Join-Path $folder 'UserData'
        & (Join-Path $folder 'Portable.cmd') --new-window $file
        $editor = $null
        for ($i = 0; $i -lt 50; $i++) {
            $editor = Get-Process -Name sigil-editor -ErrorAction SilentlyContinue | Where-Object Path -EQ $bin
            if ($editor) { break }
            Start-Sleep -Milliseconds 200
        }
        if (!$editor) { throw 'Portable.cmd did not launch the extracted binary' }
    } else {
        $profileDir = $env:SIGIL_HOME
        $editor = Start-Process $bin -ArgumentList "--new-window ""$file""" -PassThru
    }
    try {
        $session = Join-Path $profileDir session.json
        for ($i = 0; $i -lt 150; $i++) {
            Start-Sleep -Milliseconds 200
            $editor.Refresh()
            if ($editor.HasExited) { throw "$name exited at launch" }
            if ($editor.MainWindowHandle -and $editor.Responding -and (Test-Path $session)) {
                $activeFile = (Get-Content $session -Raw | ConvertFrom-Json).active
                if ($activeFile -and $activeFile.EndsWith("$name example.rs")) { break }
            }
        }
        if ($i -ge 150) { throw "$name did not open the expected file and profile" }
        Start-Sleep -Seconds 1
        Write-Host "$name opened the requested file in its own profile and responds."
        # A window can be responsive before the editor child owns keyboard
        # focus. Require a fresh, exact two-line copy before sending text.
        for ($attempt = 0; $attempt -lt 5; $attempt++) {
            if (!(Send-EditorKeys $editor '^a' -FirstKey:($attempt -eq 0))) { return }
            Set-Clipboard -Value ([guid]::NewGuid().ToString())
            $null = Send-EditorKeys $editor '^c'
            $copy = Get-Clipboard -Raw
            if ($copy -and $copy.Replace("`r`n", "`n") -ceq $original.Replace("`r`n", "`n")) { break }
        }
        if ($attempt -eq 5) { throw "$name could not select and copy the complete file" }
        Write-Host "$name copied both lines on selection attempt $($attempt + 1)."
        $null = Send-EditorKeys $editor 'x'
        $null = Send-EditorKeys $editor '^s'
        Confirm-Contents $file 'x'
        $null = Send-EditorKeys $editor '^z'
        $null = Send-EditorKeys $editor '^s'
        Confirm-Contents $file $original
        Write-Host "$name passed open, select all, replace, save, undo and resave."
    } finally {
        if (!$editor.HasExited) {
            $null = $editor.CloseMainWindow()
            if (!$editor.WaitForExit(10000)) { $editor.Kill(); throw "$name failed to close cleanly" }
        }
    }
}
$script:initialOwner = Get-ForegroundProcess
$script:blocked = 0
Write-Host "Foreground process before setup: $script:initialOwner"
$setup = Receive-Preview 'setup.exe'
$archive = Receive-Preview 'portable.zip'
$dest = Join-Path $work 'installed build'
$portableRoot = Join-Path $work 'portable build'
Expand-Archive $archive -DestinationPath $portableRoot
$portable = Join-Path $portableRoot 'SIGIL'
$install = Start-Process $setup -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS=context,path,associate /DIR=""$dest""" -Wait -PassThru
if ($install.ExitCode) { throw "Install failed with $($install.ExitCode)" }
$app = Join-Path $dest 'sigil-editor.exe'
try {
    & "$PSScriptRoot/check-windows.ps1" -App $app
    if ((Get-FileHash $app).Hash -ne (Get-FileHash "$portable/sigil-editor.exe").Hash) { throw "Installer and portable binaries differ" }
    Test-Editing $dest
    Test-Editing $portable -Portable
} finally {
    $uninstall = Start-Process (Join-Path $dest unins000.exe) -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
    if ($uninstall.ExitCode -or (Test-Path $app)) { throw 'Uninstall failed' }
    & "$PSScriptRoot/check-windows.ps1" -App $app -Removed
}

if ($script:blocked -gt 0) {
    "keyboard=blocked" >> $env:GITHUB_OUTPUT
} else {
    "keyboard=verified" >> $env:GITHUB_OUTPUT
}
