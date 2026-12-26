$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
if (-not $env:SIGIL_WEBVIEW2) { throw "Set SIGIL_WEBVIEW2 to the WebView2 .NET Framework SDK directory with the matching WebView2Loader.dll." }
$env:Path = $env:SIGIL_WEBVIEW2 + ";" + $env:Path
foreach ($name in @("Core", "WinForms")) {
    Add-Type -LiteralPath (Join-Path $env:SIGIL_WEBVIEW2 "Microsoft.Web.WebView2.$name.dll")
}
$form = New-Object System.Windows.Forms.Form
$form.Text = "SIGIL - Web preview"
$form.ClientSize = New-Object System.Drawing.Size([int]$env:SIGIL_PREVIEW_WIDTH, [int]$env:SIGIL_PREVIEW_HEIGHT)
$view = New-Object Microsoft.Web.WebView2.WinForms.WebView2
$view.CreationProperties = New-Object Microsoft.Web.WebView2.WinForms.CoreWebView2CreationProperties
$view.CreationProperties.UserDataFolder = Join-Path $env:LOCALAPPDATA "SIGIL\WebPreview"
$view.Dock = "Fill"
$form.Controls.Add($view)
$view.add_CoreWebView2InitializationCompleted({
    param($sender, $event)
    if (-not $event.IsSuccess) {
        [Console]::Error.WriteLine($event.InitializationException.Message)
        $script:failed = $true
        $form.Close()
    }
})
$view.Source = [Uri]$env:SIGIL_PREVIEW_URL
[System.Windows.Forms.Application]::Run($form)
$view.Dispose()
$form.Dispose()
if ($script:failed) { exit 1 }
