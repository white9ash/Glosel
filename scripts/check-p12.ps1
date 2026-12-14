#requires -Version 7.2
# 默认只校验临时配置。-Desktop 才启动常驻程序，需要用户手动操作和退出。
[CmdletBinding()]
param(
    [ValidateSet('Preview', 'Off', 'ExcludeNotepad', 'WebSamples')]
    [string]$Mode = 'Preview',
    [switch]$Desktop
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath (Join-Path $PSScriptRoot '../target/release/glosel.exe')
$profileDir = Join-Path ([IO.Path]::GetTempPath()) "glosel-p12-$([guid]::NewGuid())"
$dir = Join-Path $profileDir 'Glosel'
$file = Join-Path $dir 'config.toml'
$enabled = if ($Mode -eq 'Off') { 'false' } else { 'true' }
$excluded = if ($Mode -eq 'ExcludeNotepad') { '["notepad.exe"]' } else { '[]' }
$provider = if ($Mode -eq 'WebSamples') { 'google-web' } else { 'offline' }

function Invoke-GloselCheck([bool]$ValidateOnly) {
    $start = [Diagnostics.ProcessStartInfo]::new($exe.FullName)
    $start.UseShellExecute = $false
    $start.Environment['APPDATA'] = $profileDir
    if ($ValidateOnly) { $start.ArgumentList.Add('--check-config') }
    $child = [Diagnostics.Process]::Start($start)
    try {
        $child.WaitForExit()
        if ($child.ExitCode -ne 0) { throw "Glosel 退出码 $($child.ExitCode)" }
    } finally {
        $child.Dispose()
    }
}

New-Item -ItemType Directory -Path $dir | Out-Null
try {
    @"
version = 1
icon.enabled = $enabled
icon.excluded_apps = $excluded
selection.copy_enabled = false
translation.provider = "$provider"
"@ | Set-Content -LiteralPath $file -Encoding utf8NoBOM
    Write-Output "Glosel $Mode  $((Get-FileHash -LiteralPath $exe.FullName).Hash)"
    Invoke-GloselCheck $true
    if ($Desktop) {
        if ($Mode -eq 'WebSamples') {
            Write-Warning '普通常驻模式没有样例白名单。点击图标或按 Alt + Q 可能将选区发往 Google，原文会进入 URL。'
            Write-Output '仅使用 fixtures/Glosel-P032.txt。英文左击图标，日文按 Alt + Q。若遇限流立即停止，右击托盘退出。'
        } else {
            Write-Output '请用记事本打开 fixtures/Glosel-P13.txt。观察划词图标与 preview、verify 字段，完成后右击托盘退出。'
        }
        Invoke-GloselCheck $false
    }
} finally {
    # 只清理本轮文件和空目录，不递归删除用户放入的其他内容。
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    [IO.Directory]::Delete($dir)
    [IO.Directory]::Delete($profileDir)
}
