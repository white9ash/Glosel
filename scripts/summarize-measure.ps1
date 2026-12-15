# 只读 CSV，可在不同 CPU 的机器上离线复算。
param(
    [Parameter(Mandatory)][string]$Path,
    [switch]$Long,
    [string[]]$ResidentStage,
    [switch]$Phase2,
    [string[]]$Phase2Stage,
    [string[]]$LongTextStage,
    [switch]$TieredIdle
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($Phase2Stage -and !$Phase2) { throw '专项阶段须与 -Phase2 一起使用' }
if ($TieredIdle -and !$Phase2) { throw '空闲分级须与 -Phase2 一起使用' }
foreach ($name in $LongTextStage) {
    if (!$name -or $name -notin $Phase2Stage) { throw '长文组必须是本次列出的 Phase 2 专项阶段' }
}
if (($Long -and $ResidentStage) -or ($Phase2 -and ($Long -or $ResidentStage))) { throw '不同采样模式须分开复算' }
$stages = if ($Phase2Stage) {
    $Phase2Stage
} elseif ($Phase2) {
    'startup','lookup_idle','book_idle','settings_idle','stream_idle','speech_idle'
} elseif ($ResidentStage) {
    $ResidentStage
} elseif ($Long) {
    'cold', 'once', 'load1', 'idle1', 'load2', 'idle2', 'load3', 'idle3'
} else {
    'cold', 'load1', 'idle1'
}
$rows = @(Import-Csv -LiteralPath $Path -Encoding utf8)
if ($rows.Count -eq 0) { throw '采样文件为空' }
$cores = [int]$rows[0].LogicalProcessors
$family = $rows[0].PSObject.Properties.Name -contains 'SpeechWorkers'
if ($Phase2Stage -and !$family) { throw '语音专项必须同时采集子进程' }
$index = -1
$lastTime = 0
$lastCpu = 0
foreach ($row in $rows) {
    if ($Phase2) {
        if ($row.Stage -cnotmatch '^[a-z][a-z0-9_]*$' -or $row.Events -notmatch '^\d+$') { throw '无效的 Phase 2 阶段或事件计数' }
        if ($family -and ($row.SpeechWorkers -notmatch '^[01]$' -or $row.SpeechWorkingSetBytes -notmatch '^\d+$' -or
            ([int]$row.SpeechWorkers -eq 0) -ne ([long]$row.SpeechWorkingSetBytes -eq 0) -or
            [long]$row.PrivateWorkingSetBytes + [long]$row.SpeechWorkingSetBytes -ne [long]$row.CombinedWorkingSetBytes)) {
            throw "主进程与语音进程计数不符 $($row.Seconds)"
        }
    } elseif ($ResidentStage) {
        if ($row.Stage -cnotmatch '^(ready|icon|window|terminal|dismissed|result_layout|web_idle)\d+$') {
            throw "未知常驻阶段 $($row.Stage)"
        }
    } elseif ($index -lt 0 -or $row.Stage -ne $stages[$index]) {
        $index++
        if ($index -ge $stages.Count -or $row.Stage -ne $stages[$index]) { throw "阶段顺序错误 $($row.Stage)" }
    }
    if ($row.Seconds -notmatch '^\d+(\.\d+)?$' -or $row.CpuSeconds -notmatch '^\d+(\.\d+)?$' -or
        $cores -le 0 -or [int]$row.LogicalProcessors -ne $cores -or
        [double]$row.Seconds -le $lastTime -or [double]$row.CpuSeconds -lt $lastCpu -or
        [long]$row.PrivateWorkingSetBytes -le 0 -or [long]$row.PrivateBytes -le 0 -or
        [int]$row.Handles -le 0 -or [int]$row.Threads -le 0) {
        throw "无效采样 $($row.Seconds)"
    }
    $lastTime = [double]$row.Seconds
    $lastCpu = [double]$row.CpuSeconds
}
foreach ($stage in $stages) {
    # 首条样本可能包含渲染或关闭过程，沿用 P0-1 口径。
    $group = @($rows | Where-Object Stage -EQ $stage)
    if (($ResidentStage -or $Phase2) -and $group.Count -gt 0 -and
        [array]::IndexOf($rows, $group[-1]) - [array]::IndexOf($rows, $group[0]) + 1 -ne $group.Count) {
        throw "常驻阶段不连续 $stage"
    }
    $values = @($group | Select-Object -Skip 1)
    if ($values.Count -lt 2) { throw "阶段有效样本不足 $stage" }
    $first = $values[0]
    $last = $values[-1]
    $elapsed = [double]$last.Seconds - [double]$first.Seconds
    if ($Phase2 -and $family -and ($values.SpeechWorkers -ne '0')) {
        throw "阶段 $stage 空闲期间仍有语音子进程"
    }
    if ($Phase2 -and ($elapsed -lt 60 -or @($values.Events | Select-Object -Unique).Count -ne 1)) {
        throw "阶段 $stage 的有效空闲时长不足 60 秒或期间有应用事件"
    }
    # 长测后段不能仅凭几条开头样本判断驻留趋势。
    if ($Long -and $stage -eq 'idle3' -and $elapsed -lt 50) { throw '末轮空闲有效观测不足 50 秒' }
    $usage = ([double]$last.CpuSeconds - [double]$first.CpuSeconds) / $elapsed
    $meanBytes = ($values | Measure-Object PrivateWorkingSetBytes -Average).Average
    $result = [ordered]@{
        Stage = $stage
        Samples = $values.Count
        DurationSeconds = [math]::Round($elapsed, 3)
        MeanPrivateMB = [math]::Round($meanBytes / 1e6, 2)
        MachineCpuPercent = [math]::Round(100 * $usage / $cores, 3)
        LastWorkingSetMB = [math]::Round([long]$last.PrivateWorkingSetBytes / 1e6, 2)
        LastPrivateMB = [math]::Round([long]$last.PrivateBytes / 1e6, 2)
        LastHandles = [int]$last.Handles
        LastThreads = [int]$last.Threads
    }
    if ($Phase2) {
        $result.StartSeconds = [double]$first.Seconds
        $result.EndSeconds = [double]$last.Seconds
        # Phase 2 沿用历史上限。Phase 3 同时报告旧目标和验收上限，均按未舍入均值判断。
        $target = if ($stage -in $LongTextStage) { 55 } else { 50 }
        if ($TieredIdle) {
            $result.IdleTargetMB = $target
            $result.IdleWithinTarget = $meanBytes -le ($target * 1e6)
        }
        $result.IdleLimitMB = if ($TieredIdle) { 55 } else { $target }
        $result.IdleWithinLimit = $meanBytes -le ($result.IdleLimitMB * 1e6)
    }
    [pscustomobject]$result
}
