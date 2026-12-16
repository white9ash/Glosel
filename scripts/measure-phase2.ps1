#requires -Version 7.4
# 默认保留 P2-6.2 流程。Probe 使用内置离线演示，其余场景由验收人员操作窗口。
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$RunLabel,
    [ValidateSet('Phase2','Probe','Idle','Long')][string]$Scenario = 'Phase2'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target/release/glosel.exe'
$phase3 = $Scenario -ne 'Phase2'
$probe = $Scenario -eq 'Probe'
$prefix = if ($phase3) { 'phase3' } else { 'phase2' }
$dir = Join-Path $root "target/$prefix-$RunLabel"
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
if ($phase3) {
    $run = [guid]::NewGuid().ToString('N')
    $environmentPath = Join-Path $dir 'environment.json'
    $database = Join-Path $root 'target/release/ecdict-p03.sqlite'
    if (!(Test-Path -LiteralPath $database)) { $database = Join-Path $root 'target/p03/ecdict-p03.sqlite' }
    $version = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $display = @(Get-CimInstance Win32_VideoController | Where-Object CurrentHorizontalResolution |
        Select-Object Name, CurrentHorizontalResolution, CurrentVerticalResolution, CurrentRefreshRate)
    $info = [ordered]@{
        RunId = $run
        Scenario = $Scenario
        Commit = git -C $root rev-parse HEAD
        Rust = rustc --version
        PowerShell = $PSVersionTable.PSVersion.ToString()
        Windows = "$($version.DisplayVersion) $($version.CurrentBuild).$($version.UBR)"
        Architecture = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
        Cpu = (Get-CimInstance Win32_Processor | Select-Object -ExpandProperty Name) -join ', '
        LogicalProcessors = [Environment]::ProcessorCount
        Display = $display
        ExeBytes = (Get-Item -LiteralPath $exe).Length
        ExeSha256 = $hash
        DictionarySha256 = if (!$probe) { (Get-FileHash -LiteralPath $database).Hash }
        StartedUtc = [DateTime]::UtcNow.ToString('o')
    }
    $info | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $environmentPath
}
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
if ($probe) {
    $params.ArgumentList = '--measure'
    $params.WindowStyle = 'Hidden'
}
$process = Start-Process @params
$timer = [Diagnostics.Stopwatch]::StartNew()
Write-Output "$Scenario PID $($process.Id) SHA256 $hash"
$ready = $false
function Get-GloselStage {
    if (!$probe) { return ([string](Get-Content -LiteralPath $marker -Raw)).Trim() }
    $line = Select-String -LiteralPath $log -Pattern ' bench=' | Select-Object -Last 1
    if ($line -and $line.Line -match ' bench="?(cold|load1|idle1)"?$') { return $Matches[1] }
}
# 按追加顺序读日志，避免长期采样时为统计事件反复载入整个文件。
$events = 0
$reader = [IO.StreamReader]::new([IO.File]::Open($log, 'Open', 'Read', 'ReadWrite'))
try {
  while (-not $process.HasExited) {
    Start-Sleep -Milliseconds 900
    if ($process.HasExited) { break }
    if (!$ready) {
        $ready = Select-String -LiteralPath $log -Pattern 'stage="ready" elapsed_us=' -Quiet
        if (!$ready -and $timer.Elapsed.TotalSeconds -gt 15) {
            throw "未进入消息循环，本轮采样无效。请检查隔离进程 $($process.Id) 和日志。"
        }
    }
    if (!$ready) { continue }
    $stage = Get-GloselStage
    $family = @(Get-CimInstance -ClassName $counter -Filter "IDProcess=$($process.Id) OR CreatingProcessID=$($process.Id)")
    $memory = $family | Where-Object IDProcess -eq $process.Id
    $workers = @($family | Where-Object { $_.CreatingProcessID -eq $process.Id -and $_.Name -like 'glosel*' })
    $workerBytes = [long]0
    foreach ($worker in $workers) { $workerBytes += $worker.WorkingSetPrivate }
    if (!$stage -or $null -eq $memory -or $stage -ne (Get-GloselStage) -or $process.HasExited) { continue }
    if ($stage -cnotmatch '^[a-z][a-z0-9_]*$') { throw '阶段标记无效' }
    while ($null -ne $reader.ReadLine()) { $events++ }
    $process.Refresh()
    $sample = [ordered]@{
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
        Events = $events
    }
    if ($phase3) { $sample.RunId = $run }
    [pscustomobject]$sample | Export-Csv -NoTypeInformation -Encoding utf8 -Append -LiteralPath $csv
  }
} finally {
    $reader.Dispose()
}
if ($process.ExitCode -ne 0 -or !(Test-Path -LiteralPath $csv) -or
    !(Select-String -LiteralPath $log -Pattern '退出原型 completed=[1-9]\d*$' -Quiet)) {
    throw '未确认成功查询、采样和正常退出，请检查日志'
}
Get-Content -LiteralPath $log -Tail 1
if ($phase3) {
    $lines = @(Get-Content -LiteralPath $log)
    if (($lines -match ' stage="ready" elapsed_us=').Count -ne 1 -or
        $hash -ne (Get-FileHash -LiteralPath $exe).Hash -or
        (!$probe -and $info.DictionarySha256 -ne (Get-FileHash -LiteralPath $database).Hash)) {
        throw '就绪事件缺失或采样期间程序、词库发生变化'
    }
    $info.ReadyUs = [long]([regex]::Match(($lines -match ' stage="ready"')[0], 'elapsed_us=(\d+)').Groups[1].Value)
    $info.Dpi = @($lines | ForEach-Object { if ($_ -match 'stage="geometry" dpi=(\d+)') { [int]$Matches[1] } } | Sort-Object -Unique)
    $info.Completed = [int]([regex]::Match(($lines -match '退出原型 completed=')[0], 'completed=(\d+)').Groups[1].Value)
    $info.EndSeconds = [math]::Round($timer.Elapsed.TotalSeconds, 3)
    $info.SpeechCompleted = @($lines -match 'stage="speech_end" ok=true').Count
    $info.SpeechCancelled = @($lines -match 'stage="speech_end" ok=false cancelled=true').Count
    $info.WorkersStarted = @($lines -match 'stage="speech_worker"').Count
    $info.WorkersReleased = @($lines -match 'stage="speech_released"').Count
    if ($Scenario -eq 'Long') {
        # 用三个时点首条采样的日志位置分段，仅保存各轮计数。
        $from = 0
        $series = Import-Csv -LiteralPath $csv
        $info.Batches = @(foreach ($name in 'idle_05','idle_15','idle_30') {
            $until = [int]($series | Where-Object Stage -eq $name | Select-Object -First 1).Events
            if ($until -le $from -or $until -gt $lines.Count) { throw "长期阶段缺失或无活动 $name" }
            $part = $lines[$from..($until-1)]
            [ordered]@{
                Stage = $name
                Hits = @($part -match 'stage="lookup_return" .* hit=true ').Count
                Demos = @($part -match 'stage="query_start" .* via="demo" ').Count
                Completed = @($part -match 'stage="terminal" .* ok=true ').Count
                Cancelled = @($part -match 'stage="speech_end" ok=false cancelled=true').Count
            }
            $from = $until
        })
    }
    if ($probe -and ($info.Completed -ne 40 -or !($lines -match '弹窗创建次数 created=1$'))) {
        throw '离线探针未在同一弹窗完成 40 次请求'
    }
    & "$PSScriptRoot/export-phase3-timing.ps1" -Log $log -RunId $run -RequireCleanExit |
        Export-Csv -LiteralPath (Join-Path $dir 'timing.csv') -NoTypeInformation
    $info | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $environmentPath
}
