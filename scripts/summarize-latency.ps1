# 复算 C12 词库或流式归档。只检查记录完整性，超出目标的测量仍保留。
param(
    [string]$Directory = (Join-Path $PSScriptRoot '../docs/archive/phase-3/phase-3-latency'),
    [switch]$Preopened,
    [switch]$Stream
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Test-GloselDurations($row, [bool]$verified, [bool]$desktopRow) {
    $fields = @('ResolveUs')
    if ($verified) { $fields += 'VerifyUs' }
    elseif ($row.VerifyUs) { throw '查询阶段出现额外摘要校验' }
    if ($desktopRow) {
        $fields += 'StartUs','ReadUs','LookupUs','TerminalUs','FirstLayoutUs','BodyLayoutUs','AfterTerminalUs'
        if ($row.Via -eq 'icon') { $fields += 'IconUs' }
        elseif ($row.IconUs) { throw '快捷键混入图标耗时' }
    }
    foreach ($field in $fields) {
        if ($row.$field -notmatch '^[0-9]+$') { throw "缺失或非法耗时 $field" }
    }
    if ([long]$row.VerifyUs -gt [long]$row.ResolveUs) { throw '校验超过解析耗时' }
    if ($desktopRow -and (
        [long]$row.ResolveUs -gt [long]$row.LookupUs -or
        [long]$row.LookupUs -gt [long]$row.TerminalUs -or
        [long]$row.FirstLayoutUs -gt [long]$row.BodyLayoutUs -or
        ([long]$row.BodyLayoutUs - [long]$row.TerminalUs - [long]$row.AfterTerminalUs) -notin 0,1
    )) { throw '本地词典事件计时不一致' }
}

function Measure-GloselLatency($group, $values, [bool]$lookup = $false) {
    $sorted = @($values | ForEach-Object { [long]$_ } | Sort-Object)
    $n = $sorted.Count
    $mid = [math]::Floor($n / 2)
    $p95 = $sorted[[math]::Ceiling(0.95 * $n) - 1]
    [pscustomobject]@{
        Group = $group
        Samples = $n
        MedianUs = ($sorted[$mid] + $sorted[$n-1-$mid]) / 2
        P95Us = $p95
        MaxUs = $sorted[-1]
        P95DeltaUs = if ($lookup) { $p95 - 30000 }
        Over30ms = if ($lookup) { @($sorted -gt 30000).Count }
    }
}

if ($Stream) {
    if ($Preopened) { throw '请分开复算流式和预开归档' }
    $series = @(Import-Csv -LiteralPath (Join-Path $Directory 'stream.csv'))
    if ($series.Count -ne 40) { throw '流式归档行数不符' }
    $fields = 'StartUs','FirstLayoutUs','FirstChunkUs','BodyLayoutUs','TerminalUs','AfterTerminalUs'
    foreach ($kind in 'builtin','http') {
        $rows = @($series | Where-Object Mode -CEQ $kind)
        if ($rows.Count -ne 20) { throw "$kind 样本数不符" }
        for ($i = 0; $i -lt 20; $i++) {
            $row = $rows[$i]
            if ($row.Query -ne "$($i+1)") { throw "$kind 请求序号不连续" }
            foreach ($field in $fields) {
                if ($row.$field -notmatch '^[0-9]+$') { throw "缺失或非法流式耗时 $field" }
            }
            if ([long]$row.StartUs -gt [long]$row.FirstLayoutUs -or
                [long]$row.StartUs -gt [long]$row.FirstChunkUs -or
                [long]$row.FirstLayoutUs -gt [long]$row.BodyLayoutUs -or
                [long]$row.FirstChunkUs -gt [long]$row.BodyLayoutUs -or
                [long]$row.BodyLayoutUs -ge [long]$row.TerminalUs) {
                throw "$kind 请求 $($row.Query) 缺少有效的流式排版时序"
            }
        }
        foreach ($field in $fields) { Measure-GloselLatency "$kind $field" $rows.$field }
        # 对每次请求先求差或和，再排序。分位数不能直接相减或相加。
        Measure-GloselLatency "$kind ChunkToBodyUs" ($rows | ForEach-Object { [long]$_.BodyLayoutUs - [long]$_.FirstChunkUs })
        Measure-GloselLatency "$kind FinalLayoutUs" ($rows | ForEach-Object { [long]$_.TerminalUs + [long]$_.AfterTerminalUs })
    }
    return
}

if ($Preopened) { $Directory = Join-Path $Directory 'preopen' }
$probe = @(Import-Csv -LiteralPath (Join-Path $Directory 'probe.csv'))
$desktop = @(Import-Csv -LiteralPath (Join-Path $Directory 'desktop.csv'))
$expectedDesktop = if ($Preopened) { 80 } else { 160 }
if ($probe.Count -ne 260 -or $desktop.Count -ne $expectedDesktop) { throw 'C12 归档行数不符' }
if ($Preopened) {
    $startup = @(Import-Csv -LiteralPath (Join-Path $Directory 'startup.csv'))
    if ($startup.Count -ne 20) { throw '预开进程数不符' }
    $timings = 'BaselineReadyUs','ReadyUs','VerifyUs','PreopenUs'
    for ($i = 0; $i -lt $startup.Count; $i++) {
        $row = $startup[$i]
        if ($row.Run -ne "$($i+1)" -or $row.ExitWindowError -notmatch '^[01]$' -or
            $row.CpuMs -notmatch '^[0-9]+(\.[0-9]+)?$') { throw '启动记录不完整' }
        foreach ($field in $timings + 'WorkingSetBytes','PrivateBytes') {
            if ($row.$field -notmatch '^[1-9][0-9]*$') { throw "启动数据缺失 $field" }
        }
        if ([long]$row.VerifyUs -gt [long]$row.PreopenUs) { throw '校验超过预开耗时' }
    }
    foreach ($field in $timings) { Measure-GloselLatency "startup $field" $startup.$field }
}

foreach ($kind in 'manual','managed') {
    foreach ($mode in 'reopen','warm') {
        $rows = @($probe | Where-Object { $_.Dictionary -ceq $kind -and $_.Mode -ceq $mode })
        $expected = if ($mode -eq 'reopen') { 30 } else { 100 }
        if ($rows.Count -ne $expected) { throw "探针组数量不符 $kind $mode" }
        $verified = $kind -eq 'managed' -and $mode -eq 'reopen'
        for ($i = 0; $i -lt $expected; $i++) {
            if ($rows[$i].Index -cne "$i") { throw '探针序号不连续' }
            Test-GloselDurations $rows[$i] $verified $false
        }
        Measure-GloselLatency "$kind $mode probe" $rows.ResolveUs $true
        if ($verified) { Measure-GloselLatency "$kind $mode verify" $rows.VerifyUs }
    }
    # 新版只复测了托管库的桌面路径。摘要校验已单列在启动阶段。
    if ($Preopened -and $kind -eq 'manual') { continue }
    $verifyOnFirst = $kind -eq 'managed' -and !$Preopened
    $sessions = @($desktop | Where-Object Dictionary -CEQ $kind)
    foreach ($run in 1..20) {
        $rows = @($sessions | Where-Object Run -CEQ "$run")
        $order = if ($run % 2) { 'icon hotkey hotkey icon' } else { 'hotkey icon icon hotkey' }
        if ($rows.Count -ne 4 -or ($rows.Via -join ' ') -cne $order) { throw "入口或数量不符 $kind $run" }
        # 预览失败也会消耗请求编号。只要求首次为 1，后续严格递增。
        $last = 0
        foreach ($row in $rows) {
            if ($row.Query -notmatch '^[1-9][0-9]*$' -or [int]$row.Query -le $last -or
                (!$last -and $row.Query -ne '1')) { throw "请求编号异常 $kind $run" }
            Test-GloselDurations $row ($verifyOnFirst -and !$last) $true
            $last = [int]$row.Query
        }
    }
    foreach ($via in 'icon','hotkey') {
        foreach ($mode in 'first','warm') {
            $rows = @($sessions | Where-Object { $_.Via -eq $via -and ($_.Query -eq '1') -eq ($mode -eq 'first') })
            $group = "$kind $via $mode"
            Measure-GloselLatency "$group lookup" $rows.LookupUs $true
            foreach ($field in 'ReadUs','ResolveUs','TerminalUs','FirstLayoutUs','BodyLayoutUs','AfterTerminalUs') {
                Measure-GloselLatency "$group $field" $rows.$field
            }
            if ($verifyOnFirst -and $mode -eq 'first') {
                Measure-GloselLatency "$group verify" $rows.VerifyUs
            }
        }
    }
}
Measure-GloselLatency 'icon' ($desktop | Where-Object Via -eq 'icon').IconUs
