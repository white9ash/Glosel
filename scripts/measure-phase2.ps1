#requires -Version 7.4
# P2-6.2 只启动已构建的隔离进程并读取计数器。窗口操作由验收人员完成。
param([Parameter(Mandatory)][ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$RunLabel)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target/release/glosel.exe'
$dir = Join-Path $root "target/phase2-$RunLabel"
$log = Join-Path $dir 'app.log'
$csv = Join-Path $dir 'samples.csv'
$marker = Join-Path $dir 'stage.txt'
$counter = 'Win32_PerfFormattedData_PerfProc_Process'
$null = Get-CimInstance -ClassName $counter -Filter "IDProcess=$PID"
New-Item -ItemType Directory -Path $dir | Out-Null
New-Item -ItemType Directory -Path (Join-Path $dir 'Glosel') | Out-Null
@'
version=1
[hotkeys]
vocabulary="Ctrl+Shift+8"
[translation]
provider="offline"
'@ | Set-Content -LiteralPath (Join-Path $dir 'Glosel/config.toml') -Encoding utf8NoBOM
Set-Content -LiteralPath $marker -Value 'startup'
$hash = (Get-FileHash -LiteralPath $exe).Hash
Set-Content -LiteralPath (Join-Path $dir 'sha256.txt') -Value $hash
$params = @{
    FilePath = $exe
    ArgumentList = '--measure-phase2'
    PassThru = $true
    # 生词本与设置是本轮需要直接交互的窗口，不能把 SW_HIDE 传给 GPUI。
    WindowStyle = 'Normal'
    RedirectStandardOutput = $log
    RedirectStandardError = (Join-Path $dir 'errors.log')
    Environment = @{ APPDATA = $dir; GLOSEL_PERF = '1' }
}
$process = Start-Process @params
$timer = [Diagnostics.Stopwatch]::StartNew()
Write-Output "Phase 2 PID $($process.Id) SHA256 $hash"
$ready = $false
while (-not $process.HasExited) {
    Start-Sleep -Milliseconds 900
    if ($process.HasExited) { break }
    if (!$ready) {
        $ready = Select-String -LiteralPath $log -Pattern 'stage="ready" elapsed_us=' -Quiet
        if (!$ready -and $timer.Elapsed.TotalSeconds -gt 15) {
            throw "未进入消息循环，本轮采样无效。请检查隔离进程 $($process.Id) 和日志。"
        }
    }
    $stage = Get-Content -LiteralPath $marker
    $family = @(Get-CimInstance -ClassName $counter -Filter "IDProcess=$($process.Id) OR CreatingProcessID=$($process.Id)")
    $memory = $family | Where-Object IDProcess -eq $process.Id
    $workers = @($family | Where-Object { $_.CreatingProcessID -eq $process.Id -and $_.Name -like 'glosel*' })
    $workerBytes = [long]0
    foreach ($worker in $workers) { $workerBytes += $worker.WorkingSetPrivate }
    if (!$stage -or $null -eq $memory -or $stage -ne (Get-Content -LiteralPath $marker) -or $process.HasExited) { continue }
    $process.Refresh()
    [pscustomobject]@{
        Seconds = [math]::Round($timer.Elapsed.TotalSeconds, 3)
        Stage = $stage
        CpuSeconds = $process.CPU
        LogicalProcessors = [Environment]::ProcessorCount
        PrivateWorkingSetBytes = $memory.WorkingSetPrivate
        SpeechWorkers = $workers.Count
        SpeechWorkingSetBytes = $workerBytes
        CombinedWorkingSetBytes = $memory.WorkingSetPrivate + $workerBytes
        PrivateBytes = $memory.PrivateBytes
        Handles = $memory.HandleCount
        Threads = $memory.ThreadCount
        Events = (Get-Content -LiteralPath $log | Measure-Object).Count
    } | Export-Csv -NoTypeInformation -Encoding utf8 -Append -LiteralPath $csv
}
if ($process.ExitCode -ne 0 -or !(Test-Path -LiteralPath $csv) -or
    !(Select-String -LiteralPath $log -Pattern '退出原型 completed=[1-9]\d*$' -Quiet)) {
    throw '未确认成功查询、采样和正常退出，请检查日志'
}
Get-Content -LiteralPath $log -Tail 1
