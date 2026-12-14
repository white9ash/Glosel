# 在已登录的 Windows 桌面运行，关闭其他 Glosel 实例。
param(
    [switch]$Long,
    [ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$RunLabel
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target/release/glosel.exe'
$name = if ($Long) { 'measure-long' } else { 'measure' }
$limit = if ($Long) { 220 } else { 50 }
$expected = if ($Long) { 121 } else { 40 }
# 阶段复测可单独命名，避免覆盖先前的采样和日志。程序参数保持不变。
$outputName = if ($RunLabel) { "$name-$RunLabel" } else { $name }
$log = Join-Path $root "target/$outputName.log"
$errors = Join-Path $root "target/$outputName-errors.log"
$csv = Join-Path $root "target/$outputName.csv"
$binary = Get-Item -LiteralPath $exe
Write-Output "EXE $($binary.Length) bytes $((Get-FileHash $exe).Hash)"
$process = Start-Process -FilePath $exe -ArgumentList "--$name" -PassThru -WindowStyle Hidden -RedirectStandardOutput $log -RedirectStandardError $errors
$timer = [Diagnostics.Stopwatch]::StartNew()
function Get-MeasureStage {
    $marker = Get-Content -Encoding utf8 -LiteralPath $log |
        Where-Object { $_ -match ' bench=' } | Select-Object -Last 1
    if ($marker -match ' bench="?(\w+)"?$') { $Matches[1] }
}
$samples = while (-not $process.HasExited -and $timer.Elapsed.TotalSeconds -lt $limit) {
    Start-Sleep -Milliseconds 900
    if ($process.HasExited) { break }
    $stage = Get-MeasureStage
    if (-not $stage -or $stage -eq 'opening') { continue }
    $memory = Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($process.Id)" | Select-Object -First 1
    # 查询计数器期间可能切换阶段，排除跨阶段的读数。
    if ($null -eq $memory -or $stage -ne (Get-MeasureStage) -or $process.HasExited) { continue }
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
    }
}
$samples | Export-Csv -NoTypeInformation -Encoding utf8 -LiteralPath $csv
Get-Content -Encoding utf8 -LiteralPath $log, $errors | Where-Object { $_ -notmatch 'Accessibility activated' }
if (-not $process.HasExited -or $process.ExitCode -ne 0) { throw '原型未正常退出' }
if (-not (Select-String -LiteralPath $log -Encoding utf8 -Pattern "退出原型 completed=$expected$" -Quiet)) {
    throw "未完成全部 $expected 次模拟请求"
}
if (-not (Select-String -LiteralPath $log -Encoding utf8 -Pattern '弹窗创建次数 created=1$' -Quiet)) {
    throw '未确认全程复用同一个弹窗'
}
& (Join-Path $PSScriptRoot 'summarize-measure.ps1') -Path $csv -Long:$Long
