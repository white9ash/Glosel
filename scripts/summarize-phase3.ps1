#requires -Version 7.2
# 只读取同轮的三份脱敏归档。短探针不输出空闲达标结论。
param([Parameter(Mandatory)][string]$Directory)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$info = Get-Content -LiteralPath (Join-Path $Directory 'environment.json') -Raw | ConvertFrom-Json
$csv = Join-Path $Directory 'samples.csv'
$rows = @(Import-Csv -LiteralPath $csv)
$queries = @(Import-Csv -LiteralPath (Join-Path $Directory 'timing.csv'))
if (!$rows.Count -or !$queries.Count -or $info.RunId -cnotmatch '^[a-f0-9]{32}$' -or
    $info.ExeSha256 -notmatch '^[a-f0-9]{64}$' -or $info.EndSeconds -lt [double]$rows[-1].Seconds -or
    $info.WorkersStarted -ne $info.WorkersReleased -or $info.Completed -le 0) {
    throw '归档不完整或语音进程没有配对释放'
}
$longText = @()
$hits = @($queries | Where-Object { $_.Ok -eq 'true' -and $_.Hit -eq 'true' -and $_.Via -in 'icon','hotkey' }).Count
$demos = @($queries | Where-Object { $_.Ok -eq 'true' -and $_.Via -eq 'demo' }).Count
switch ($info.Scenario) {
    Probe {
        $order = 'cold','load1','idle1'
        $idle = @()
        if ($info.Completed -ne 40 -or $queries.Count -ne 40) { throw '短探针应完成 40 次演示' }
    }
    Idle {
        $regular = 'startup','lookup_idle','book_idle','settings_idle','stream_idle','speech_idle'
        $longText = 'long_idle','repeat_idle','select_idle','cancel_idle','restore_idle'
        $idle = $regular + $longText
        $order = @('startup') + @(foreach ($name in $idle[1..($idle.Count-1)]) { $name -replace '_idle$',''; $name }) + 'exit'
        if ($info.SpeechCompleted -lt 3 -or $info.SpeechCancelled -lt 1 -or $hits -lt 3 -or $demos -lt 13) {
            throw '常规与长文操作次数不足'
        }
    }
    Long {
        $idle = 'idle_05','idle_15','idle_30'
        $order = 'startup','batch_1','idle_05','batch_2','idle_15','batch_3','idle_30','exit'
        $longText = $idle
        if ($info.SpeechCompleted -ne 0 -or $info.WorkersStarted -ne 9) {
            throw '长期朗读应启动并释放九个语音子进程，全部中途取消'
        }
        if ($info.SpeechCancelled -ne 9 -or $info.Completed -ne 39 -or $info.Batches.Count -ne 3 -or
            $hits -ne 30 -or $demos -ne 9) {
            throw '未完成三轮等量操作'
        }
        # 忽略只显示图标的行，另用请求归档核对各轮的成功顺序。
        $completed = @($queries | Where-Object Ok -eq 'true')
        if ($completed.Count -ne 39) { throw '长期成功请求计数不符' }
        for ($i = 0; $i -lt 3; $i++) {
            $batch = $info.Batches[$i]
            if ($batch.Stage -cne $idle[$i] -or $batch.Hits -ne 10 -or $batch.Demos -ne 3 -or
                $batch.Completed -ne 13 -or $batch.Cancelled -ne 3) { throw "长期操作数量不符 $($idle[$i])" }
            for ($j = 0; $j -lt 13; $j++) {
                $q = $completed[13 * $i + $j]
                if (!$q.BodyLayoutUs -or !$q.AfterTerminalUs -or !$q.TerminalUs -or
                    ($j -lt 10 -and ($q.Hit -ne 'true' -or $q.Via -notin 'hotkey','icon')) -or
                    ($j -ge 10 -and ($q.Via -ne 'demo' -or !$q.FirstChunkUs))) {
                    throw "长期请求顺序或排版不符 $($idle[$i])"
                }
            }
        }
    }
    default { throw '未知采样方案' }
}
if ($idle.Count -and $info.DictionarySha256 -notmatch '^[a-f0-9]{64}$') { throw '未确认本机词库' }
$index = -1
$previous = $null
$maxGap = 0.0
foreach ($row in $rows) {
    if ($row.RunId -cne $info.RunId -or [int]$row.LogicalProcessors -ne $info.LogicalProcessors -or
        $row.Events -notmatch '^\d+$' -or ($previous -and [long]$row.Events -lt [long]$previous.Events)) {
        throw '采样编号、处理器数或事件顺序异常'
    }
    if (!$previous -or $row.Stage -cne $previous.Stage) {
        if ($previous -and [double]$row.Seconds - [double]$previous.Seconds -gt 6) { throw '跨阶段采样中断' }
        $index++
        if ($index -ge $order.Count -or $row.Stage -cne $order[$index]) { throw "阶段顺序错误 $($row.Stage)" }
        if ($row.Stage -match '^idle_(\d+)$' -and [double]$row.Seconds -lt 60 * [int]$Matches[1]) {
            throw "长期采样提前 $($row.Stage)"
        }
    } else {
        $gap = [double]$row.Seconds - [double]$previous.Seconds
        if ($gap -gt 4) { throw "同阶段采样中断 $($row.Seconds)" }
        $maxGap = [math]::Max($maxGap, $gap)
    }
    $previous = $row
}
if ($index -ne $order.Count - 1) { throw '末段缺测' }
$seen = [Collections.Generic.HashSet[long]]::new()
foreach ($q in $queries) {
    if ($q.RunId -cne $info.RunId -or $q.Query -notmatch '^[1-9]\d*$' -or !$seen.Add([long]$q.Query) -or
        $q.Via -cnotmatch '^(demo|hotkey|icon)?$' -or $q.Ok -cnotmatch '^(true|false)?$' -or
        $q.Hit -cnotmatch '^(true|false)?$') { throw '请求编号或分类异常' }
    foreach ($key in 'IconUs','StartUs','ResolveUs','LookupUs','FirstChunkUs','TerminalUs','FirstLayoutUs','BodyLayoutUs','AfterTerminalUs') {
        if ($q.$key -notmatch '^\d*$') { throw "计时无效 $key" }
    }
    if ($q.BodyLayoutUs -and (!$q.FirstLayoutUs -or [long]$q.BodyLayoutUs -lt [long]$q.FirstLayoutUs)) {
        throw '正文排版早于首次排版'
    }
    if ($info.Scenario -eq 'Probe' -and ($q.Via -ne 'demo' -or !$q.StartUs -or !$q.FirstChunkUs -or
        !$q.BodyLayoutUs -or !$q.AfterTerminalUs -or !$q.TerminalUs -or $q.Ok -ne 'true')) {
        throw '探针计时缺失'
    }
}
if (@($queries | Where-Object Ok -eq 'true').Count -ne $info.Completed) { throw '成功请求数与退出记录不符' }
$options = @{ Path = $csv }
if ($idle.Count) {
    $options.Phase2 = $true
    $options.TieredIdle = $true
    $options.Phase2Stage = $idle
    $options.LongTextStage = $longText
}
$groups = @(& "$PSScriptRoot/summarize-measure.ps1" @options)
if ($info.Scenario -eq 'Idle') {
    $baseline = ($rows | Where-Object Stage -eq 'stream_idle' | Select-Object -Skip 1 |
        Measure-Object PrivateWorkingSetBytes -Average).Average
    foreach ($group in $groups | Where-Object Stage -in $longText) {
        $mean = ($rows | Where-Object Stage -eq $group.Stage | Select-Object -Skip 1 |
            Measure-Object PrivateWorkingSetBytes -Average).Average
        $group | Add-Member -NotePropertyName DeltaFromStreamMB -NotePropertyValue ([math]::Round(($mean - $baseline) / 1e6, 3))
    }
}
$peaks = foreach ($group in $rows | Group-Object Stage) {
    $peak = [ordered]@{ Stage = $group.Name; Samples = $group.Count }
    foreach ($field in 'PrivateWorkingSetBytes','CombinedWorkingSetBytes','PrivateBytes','Handles','Threads','SpeechWorkers') {
        $peak[$field] = [long]($group.Group | Measure-Object $field -Maximum).Maximum
    }
    [pscustomobject]$peak
}
# 只汇总同一路径。正式验收还要依据操作记录分别选择重开、复用及样例类型。
$timings = foreach ($group in $queries | Where-Object Ok -eq 'true' | Group-Object Via) {
    foreach ($field in 'IconUs','ResolveUs','LookupUs','FirstChunkUs','TerminalUs','FirstLayoutUs','BodyLayoutUs','AfterTerminalUs') {
        $values = @($group.Group | Where-Object {
            $_.$field -and ($field -notin 'ResolveUs','LookupUs' -or $_.Hit -eq 'true')
        } | ForEach-Object { [long]$_.$field } | Sort-Object)
        $n = $values.Count
        if (!$n) { continue }
        $mid = [int][math]::Floor($n / 2)
        [pscustomobject]@{
            Via = $group.Name
            Metric = $field
            Samples = $n
            MedianUs = ($values[$mid] + $values[$n-1-$mid]) / 2
            P95Us = $values[[math]::Ceiling(0.95 * $n) - 1]
        }
    }
}
[pscustomobject]@{
    Scenario = $info.Scenario
    Samples = $rows.Count
    MaxWithinStageGapSeconds = [math]::Round($maxGap, 3)
    Groups = $groups
    Peaks = @($peaks)
    Timings = @($timings)
}
