# 离线回放 C12–C14 实测与 C13、C14 合成数据。不启动 Glosel，不查询本机计数器。
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$archive = Join-Path $PSScriptRoot '../docs/archive/phase-3/phase-3-probe'
$summary = Join-Path $PSScriptRoot 'summarize-phase3.ps1'
$probe = & $summary $archive
$body = $probe.Timings | Where-Object Metric -eq 'BodyLayoutUs'
if ($probe.Samples -ne 19 -or $body.Samples -ne 40 -or $body.MedianUs -ne 134731.5 -or
    $body.P95Us -ne 143874 -or ($probe.Peaks | Where-Object Stage -eq 'load1').PrivateWorkingSetBytes -ne 43171840) {
    throw 'C12 探针复算不符'
}
$latency = & "$PSScriptRoot/summarize-latency.ps1"
$reopen = $latency | Where-Object Group -eq 'managed reopen probe'
$first = $latency | Where-Object Group -eq 'managed icon first lookup'
$warm = $latency | Where-Object Group -eq 'manual hotkey warm BodyLayoutUs'
if ($reopen.MedianUs -ne 25213.5 -or $reopen.Over30ms -ne 1 -or
    $first.P95DeltaUs -ne 14593 -or $first.Over30ms -ne 10 -or
    $warm.P95Us -ne 51269 -or $warm.MaxUs -ne 127601 -or
    ($latency | Where-Object Group -eq 'icon').Samples -ne 80) {
    throw 'C12 词库与双入口复算不符'
}
$preopened = & "$PSScriptRoot/summarize-latency.ps1" -Preopened
if (($preopened | Where-Object Group -eq 'startup PreopenUs').MedianUs -ne 43101.5 -or
    ($preopened | Where-Object Group -eq 'managed reopen probe').Over30ms -ne 3 -or
    ($preopened | Where-Object Group -eq 'managed icon first lookup').P95Us -ne 25102 -or
    ($preopened | Where-Object Group -eq 'managed hotkey first lookup').P95Us -ne 8189 -or
    ($preopened | Where-Object Group -eq 'managed icon warm BodyLayoutUs').Samples -ne 30 -or
    ($preopened | Where-Object Group -eq 'icon').Samples -ne 40) {
    throw 'C12 预开复测归档不符'
}
$stream = & "$PSScriptRoot/summarize-latency.ps1" -Stream
if ($stream.Count -ne 16 -or
    ($stream | Where-Object Group -eq 'builtin FirstChunkUs').MedianUs -ne 128725 -or
    ($stream | Where-Object Group -eq 'http BodyLayoutUs').MedianUs -ne 130561.5 -or
    ($stream | Where-Object Group -eq 'builtin ChunkToBodyUs').P95Us -ne 6822 -or
    ($stream | Where-Object Group -eq 'http FinalLayoutUs').P95Us -ne 397580) {
    throw 'C12 流式分组复算不符'
}
# 保留原目标的偏差，另核验 Phase 3 验收上限。复算只覆盖固定归档。
$measured = & $summary (Join-Path $PSScriptRoot '../docs/archive/phase-3/phase-3-idle')
$over = @($measured.Groups | Where-Object { !$_.IdleWithinTarget })
$speechStages = @($measured.Peaks | Where-Object SpeechWorkers -gt 0 | Select-Object -ExpandProperty Stage | Sort-Object)
if ($measured.Samples -ne 802 -or $measured.Groups.Count -ne 11 -or
    ($measured.Groups | Where-Object { !$_.IdleWithinLimit }) -or
    $over.Count -ne 1 -or $over[0].Stage -ne 'settings_idle' -or
    $over[0].MeanPrivateMB -ne 51.47 -or $over[0].MachineCpuPercent -ne 0.062 -or
    ($speechStages -join ',') -ne 'cancel,speech' -or
    ($measured.Peaks | Where-Object Stage -eq 'cancel').CombinedWorkingSetBytes -ne 66473984 -or
    ($measured.Groups | Where-Object Stage -eq 'restore_idle').DeltaFromStreamMB -ne 2.605) {
    throw 'C13 同进程空闲实测复算不符'
}
Write-Output "C13 归档 11 组均在 55 MB 内，$($over[0].Stage) 为 $($over[0].MeanPrivateMB) MB，超过 50 MB 优化目标"
$longArchive = Join-Path $PSScriptRoot '../docs/archive/phase-3/phase-3-long'
$resources = Join-Path $PSScriptRoot 'summarize-measure.ps1'
$book = & $resources -Path "$longArchive/book.csv" -Phase2 -TieredIdle -Phase2Stage control_idle
$settings = & $resources -Path "$longArchive/settings.csv" -Phase2 -TieredIdle -Phase2Stage control_idle,repeat_idle,more_idle
if ($book.MeanPrivateMB -ne 46.66 -or $settings[0].MeanPrivateMB -ne 47.35 -or
    $settings[1].MeanPrivateMB -ne 52.99 -or $settings[2].MeanPrivateMB -ne 53.22 -or
    $settings[1].IdleTargetMB -ne 50 -or $settings[1].IdleWithinTarget -or $settings[2].IdleWithinTarget -or
    !$settings[1].IdleWithinLimit -or !$settings[2].IdleWithinLimit) {
    throw '设置窗口对照组复算不符'
}
$run = & $summary $longArchive
if ($run.Scenario -ne 'Long' -or $run.Samples -ne 1271 -or $run.Groups.Count -ne 3 -or
    $run.Groups[0].MeanPrivateMB -ne 49.57 -or $run.Groups[1].MeanPrivateMB -ne 49.69 -or
    $run.Groups[2].MeanPrivateMB -ne 49.75 -or $run.Groups[2].MachineCpuPercent -ne 0.039 -or
    $run.Groups[2].EndSeconds -ne 1925.542 -or $run.Groups[2].LastHandles -ne 471 -or
    ($run.Peaks | Where-Object Stage -eq 'batch_3').CombinedWorkingSetBytes -ne 67780608 -or
    ($run.Timings | Where-Object { $_.Via -eq 'hotkey' -and $_.Metric -eq 'LookupUs' }).Samples -ne 30) {
    throw 'C14 长期运行实测复算不符'
}
Write-Output 'C14 设置对照和三轮长期实测复算通过'
$dir = Join-Path $PSScriptRoot ("../target/check-phase3-" + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $dir
$csv = Join-Path $dir 'samples.csv'
$timing = Join-Path $dir 'timing.csv'
$envFile = Join-Path $dir 'environment.json'
$log = Join-Path $dir 'events.log'
$streamFile = Join-Path $dir 'stream.csv'
function Invoke-GloselReplay([string]$reject = '') {
    $series | Export-Csv -LiteralPath $csv -NoTypeInformation
    $info | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $envFile
    try {
        $result = & $summary $dir
    } catch {
        if ($reject -and $_.Exception.Message -match $reject) { return }
        throw
    }
    if ($reject) { throw "错误接受了无效样本 $reject" }
    $result
}
function New-GloselSamples([string]$stage, [int]$count) {
    for ($i = 0; $i -lt $count; $i++) {
        $row = $template.PSObject.Copy()
        $row.Seconds = ($series.Count+1)*2
        $row.Stage = $stage
        $row.PrivateWorkingSetBytes = if ($stage -eq 'startup') { 50000001 } else { 51000000 }
        $row.CombinedWorkingSetBytes = $row.PrivateWorkingSetBytes
        $series.Add($row)
    }
}
try {
    $invalid = @(Import-Csv -LiteralPath "$PSScriptRoot/../docs/archive/phase-3/phase-3-latency/stream.csv")
    $invalid[0].BodyLayoutUs = $invalid[0].TerminalUs
    $invalid | Export-Csv -LiteralPath $streamFile -NoTypeInformation
    try {
        $null = & "$PSScriptRoot/summarize-latency.ps1" -Directory $dir -Stream
        throw '错误接受了终态才排版正文的流式请求'
    } catch {
        if ($_.Exception.Message -notmatch '缺少有效的流式排版时序') { throw }
    }
    $info = Get-Content -Raw -LiteralPath (Join-Path $archive 'environment.json') | ConvertFrom-Json
    $info.Scenario = 'Idle'
    $info.DictionarySha256 = '0'*64
    $info.EndSeconds = 2000
    $info.SpeechCompleted = 3
    $info.SpeechCancelled = 1
    $info.WorkersStarted = $info.WorkersReleased = 2
    $info.Completed = 16
    @(
        'DEBUG stage="query_start" id=RequestId(1) via="hotkey" elapsed_us=10'
        'INFO private-marker'
        'DEBUG stage="lookup_return" id=RequestId(1) hit=true elapsed_us=20'
        'DEBUG stage="terminal" id=RequestId(1) ok=true elapsed_us=50'
        'DEBUG stage="query_start" id=RequestId(2) via="icon" elapsed_us=1'
    ) | Set-Content -LiteralPath $log
    & "$PSScriptRoot/export-phase3-timing.ps1" -Log $log -RunId $info.RunId | Export-Csv -LiteralPath $timing -NoTypeInformation
    $parsed = @(Import-Csv -LiteralPath $timing)
    if ($parsed.Count -ne 2 -or $parsed[1].TerminalUs -or $parsed[0].LookupUs -ne '20' -or
        (Select-String -LiteralPath $timing -Pattern 'private-marker' -Quiet)) { throw '计时提取异常' }
    $export = Join-Path $PSScriptRoot 'export-phase3-timing.ps1'
    try {
        $null = & $export -Log $log -RunId $info.RunId -RequireCleanExit
        throw '错误接受了未退出的日志'
    } catch {
        if ($_.Exception.Message -notmatch '缺少唯一的退出标记') { throw }
    }
    Add-Content -LiteralPath $log -Value ' INFO 退出原型 completed=1'
    $null = & $export -Log $log -RunId $info.RunId -RequireCleanExit
    Add-Content -LiteralPath $log -Value 'ERROR handling resize for window WindowId(1v1): window not found'
    try {
        $null = & $export -Log $log -RunId $info.RunId -RequireCleanExit
        throw '错误接受了退出标记后的窗口错误'
    } catch {
        if ($_.Exception.Message -notmatch '窗口或运行时错误') { throw }
    }
    $template = Import-Csv -LiteralPath (Join-Path $archive 'samples.csv') | Select-Object -First 1
    $requests = @(Import-Csv -LiteralPath (Join-Path $archive 'timing.csv'))
    foreach ($q in $requests[0..2]) { $q.Via = 'hotkey'; $q.Hit = 'true'; $q.LookupUs = '20' }
    $requests[0..15] | Export-Csv -LiteralPath $timing -NoTypeInformation
    $series = [Collections.Generic.List[object]]::new()
    New-GloselSamples startup 32
    foreach ($name in 'lookup','book','settings','stream','speech','long','repeat','select','cancel','restore') {
        New-GloselSamples $name 2
        New-GloselSamples "${name}_idle" 32
    }
    New-GloselSamples exit 1
    $idle = Invoke-GloselReplay
    if ($idle.Groups.Count -ne 11 -or $idle.Groups[0].MeanPrivateMB -ne 50 -or $idle.Groups[0].IdleWithinTarget -or
        !$idle.Groups[0].IdleWithinLimit -or $idle.Groups[5].IdleTargetMB -ne 50 -or
        $idle.Groups[6].IdleTargetMB -ne 55 -or !$idle.Groups[6].IdleWithinTarget -or $idle.Groups[-1].IdleLimitMB -ne 55) {
        throw 'C13 分组或未舍入上限比较异常'
    }
    # 相同样本按旧版复算仍应超限。新目标和新上限分别测试等号和微小偏差。
    $legacy = & $resources -Path $csv -Phase2 -Phase2Stage startup
    if ($legacy.IdleLimitMB -ne 50 -or $legacy.IdleWithinLimit) { throw 'Phase 2 原始上限发生变化' }
    foreach ($row in $series | Where-Object Stage -eq 'startup') {
        $row.PrivateWorkingSetBytes = $row.CombinedWorkingSetBytes = 50000000
    }
    foreach ($row in $series | Where-Object Stage -in 'speech_idle','long_idle') {
        $row.PrivateWorkingSetBytes = $row.CombinedWorkingSetBytes = 55000000
    }
    $boundary = Invoke-GloselReplay
    if (!$boundary.Groups[0].IdleWithinTarget -or $boundary.Groups[5].IdleWithinTarget -or !$boundary.Groups[5].IdleWithinLimit -or
        !$boundary.Groups[6].IdleWithinTarget -or !$boundary.Groups[6].IdleWithinLimit) { throw '55 MB 边界判定异常' }
    foreach ($stage in 'speech_idle','long_idle') {
        $row = $series | Where-Object Stage -eq $stage | Select-Object -Last 1
        $row.PrivateWorkingSetBytes = $row.CombinedWorkingSetBytes = 55000001
    }
    $above = Invoke-GloselReplay
    if ($above.Groups[5].MeanPrivateMB -ne 55 -or $above.Groups[5].IdleWithinLimit -or
        $above.Groups[6].IdleWithinLimit -or $above.Groups[6].IdleWithinTarget) { throw '未舍入均值超限判定异常' }
    $series[3].RunId = 'other'
    Invoke-GloselReplay '采样编号'
    $series[3].RunId = $info.RunId
    $series[31].Seconds = 63.999
    Invoke-GloselReplay '时长不足'
    $series[31].Seconds = 64
    $series[0].Events = $series[1].Events = [int]$template.Events - 1
    Invoke-GloselReplay '期间有应用事件'
    $series[0].Events = $series[1].Events = $template.Events
    $series[3].SpeechWorkers = 1
    $series[3].SpeechWorkingSetBytes = 500
    $series[3].CombinedWorkingSetBytes += 500
    Invoke-GloselReplay '仍有语音子进程'
    $series[3].SpeechWorkers = 0
    $series[3].SpeechWorkingSetBytes = 0
    $series[3].CombinedWorkingSetBytes -= 500
    $series.RemoveRange(4,2)
    Invoke-GloselReplay '采样中断'
    $series.Clear()
    $info.Scenario = 'Long'
    $info.Completed = 39
    $info.SpeechCancelled = 9
    $info.SpeechCompleted = 0
    $info.WorkersStarted = $info.WorkersReleased = 9
    $batches = @(foreach ($stage in 'idle_05','idle_15','idle_30') {
        [pscustomobject]@{Stage=$stage; Hits=10; Demos=3; Completed=13; Cancelled=3}
    })
    $info | Add-Member -NotePropertyName Batches -NotePropertyValue $batches
    foreach ($i in 0..38) {
        if ($i % 13 -ge 10) { continue }
        $requests[$i].Via = 'icon'
        $requests[$i].Hit = 'true'
        $requests[$i].LookupUs = '40'
    }
    $requests[0..38] | Export-Csv -LiteralPath $timing -NoTypeInformation
    New-GloselSamples startup 2
    New-GloselSamples batch_1 148
    New-GloselSamples idle_05 32
    New-GloselSamples batch_2 268
    New-GloselSamples idle_15 32
    New-GloselSamples batch_3 418
    New-GloselSamples idle_30 32
    New-GloselSamples exit 1
    $long = Invoke-GloselReplay
    if ($long.Groups.Count -ne 3 -or $long.Groups[-1].DurationSeconds -ne 60 -or
        $long.Groups[-1].StartSeconds -ne 1804 -or $long.Groups[-1].EndSeconds -ne 1864) { throw 'C14 时长复算异常' }
    $info.WorkersStarted = $info.WorkersReleased = 8
    Invoke-GloselReplay '长期朗读应启动'
    $info.WorkersStarted = $info.WorkersReleased = 9
    $requests[9], $requests[10] = $requests[10], $requests[9]
    $requests[0..38] | Export-Csv -LiteralPath $timing -NoTypeInformation
    Invoke-GloselReplay '长期请求顺序'
    $requests[9], $requests[10] = $requests[10], $requests[9]
    $requests[0..38] | Export-Csv -LiteralPath $timing -NoTypeInformation
    $batches[1].Hits = 9
    Invoke-GloselReplay '长期操作数量不符'
    Write-Output 'C12 探针、双入口、流式与 C13、C14 合成归档复算通过'
} finally {
    foreach ($path in $csv,$timing,$envFile,$log,$streamFile) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.Directory]::Delete($dir)
}
