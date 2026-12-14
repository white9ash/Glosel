#requires -Version 7.4
# 只启动并采样，不注入桌面输入。网页组须另获联网许可，使用公开样例白名单入口。
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$RunLabel,
    [switch]$PublicWeb
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target/release/glosel.exe'
$dir = Join-Path $root "target/resident-$RunLabel"
New-Item -ItemType Directory -Path $dir | Out-Null
$log = Join-Path $dir 'app.log'
$csv = Join-Path $dir 'samples.csv'
$params = @{
    FilePath = $exe
    PassThru = $true
    WindowStyle = 'Hidden'
    RedirectStandardOutput = $log
    RedirectStandardError = (Join-Path $dir 'errors.log')
    Environment = @{ APPDATA = $dir; GLOSEL_PERF = '1' }
}
if ($PublicWeb) {
    $params.ArgumentList = '--check-google-web-window'
} else {
    New-Item -ItemType Directory -Path (Join-Path $dir 'Glosel') | Out-Null
    # v1 默认开启图标，仅本地词典，禁用复制。
    Set-Content -LiteralPath (Join-Path $dir 'Glosel/config.toml') -Value 'version = 1' -Encoding utf8NoBOM
}
Write-Output "EXE $((Get-FileHash -LiteralPath $exe).Hash)"
$process = Start-Process @params
$timer = [Diagnostics.Stopwatch]::StartNew()
function Get-ResidentStage {
    $count = 0
    $stage = ''
    foreach ($line in (Get-Content -LiteralPath $log -Encoding utf8)) {
        if ($line -match ' stage="(ready|icon|window|terminal|dismissed|result_layout|web_idle)"') {
            $stage = $Matches[1]
            if ($stage -eq 'terminal') { $count++ }
        }
    }
    if ($stage) { "$stage$count" }
}
while (-not $process.HasExited) {
    Start-Sleep -Milliseconds 900
    if ($process.HasExited) { break }
    $stage = Get-ResidentStage
    $memory = Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($process.Id)" |
        Select-Object -First 1
    if (-not $stage -or $null -eq $memory -or $stage -ne (Get-ResidentStage) -or $process.HasExited) { continue }
    $process.Refresh()
    [pscustomobject]@{
        Seconds = [math]::Round($timer.Elapsed.TotalSeconds, 3)
        Stage = $stage
        CpuSeconds = $process.CPU
        LogicalProcessors = [Environment]::ProcessorCount
        PrivateWorkingSetBytes = $memory.WorkingSetPrivate
        PrivateBytes = $memory.PrivateBytes
        Handles = $memory.HandleCount
        Threads = $memory.ThreadCount
    } | Export-Csv -NoTypeInformation -Encoding utf8 -Append -LiteralPath $csv
}
if ($process.ExitCode -ne 0 -or !(Test-Path -LiteralPath $csv) -or
    !(Select-String -LiteralPath $log -Pattern '退出原型 completed=[1-9]\d*$' -Quiet)) {
    throw '未确认成功查询、采样和正常退出，请核对本轮日志'
}
Get-Content -LiteralPath $log -Tail 1
