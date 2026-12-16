# 只读复核 P1-7.3 归档，不启动桌面程序或请求翻译。
param([string]$EvidenceDirectory = (Join-Path $PSScriptRoot '../docs/archive/phase-1'))
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$summarize = Join-Path $PSScriptRoot 'summarize-measure.ps1'
& $summarize -Path (Join-Path $EvidenceDirectory 'phase-1-resources.csv') -Long
& $summarize -Path (Join-Path $EvidenceDirectory 'phase-1-web.csv') -ResidentStage ready0,result_layout1,result_layout2,result_layout3,web_idle3
& $summarize -Path (Join-Path $EvidenceDirectory 'phase-1-local.csv') -ResidentStage ready0,icon0,dismissed1,dismissed3
& "$PSScriptRoot/check-p03.ps1" -Path (Join-Path $EvidenceDirectory 'phase-1-dictionary.csv') |
    Where-Object Route -eq 'all' | ForEach-Object {
        Write-Host "$($_.Mode) $($_.Count) 次，中位 $($_.MedianMs) ms，P95 $($_.P95Ms) ms"
    }

$rows = @(Import-Csv -LiteralPath (Join-Path $EvidenceDirectory 'phase-1-latency.csv') -Encoding utf8)
if ($rows.Count -ne 6) { throw '须有三次本地和三次网页入口记录' }
for ($i = 0; $i -lt $rows.Count; $i++) {
    $row = $rows[$i]
    $expected = if ($i -lt 3) { 'local' } else { 'web' }
    $number = 1 + $i % 3
    if ($row.Group -cne $expected -or $row.Query -cne "$number" -or $row.VisibleFrameUs) {
        throw "记录顺序或首帧证据不符 $expected $number"
    }
    $required = @('QueueUs', 'ReadUs', 'UiaUs', 'ResolveUs', 'TerminalUs', 'FirstLayoutUs', 'ResultLayoutUs')
    if ($number -eq 1) { $required += 'ReadyUs' }
    if ($i -lt 3) {
        $required += 'IconUs', 'PreviewMs'
    } elseif ($i -lt 5) {
        $required += 'NetworkUs'
    } else {
        $required += 'CacheHitUs'
    }
    foreach ($field in $row.PSObject.Properties) {
        if ($field.Name -notin 'Group', 'Query' -and $field.Name -notin $required -and $field.Value) {
            throw "意外计时 $expected $number $($field.Name)"
        }
    }
    foreach ($name in $required) {
        if ($row.$name -notmatch '^\d+$') { throw "无效计时 $name" }
    }
    if (($row.IconUs -and [long]$row.IconUs -lt 200000) -or
        [long]$row.UiaUs -gt [long]$row.ReadUs -or
        [long]$row.ReadUs + [long]$row.ResolveUs + [long]$row.NetworkUs + [long]$row.CacheHitUs -gt [long]$row.TerminalUs -or
        [long]$row.FirstLayoutUs -gt [long]$row.TerminalUs + [long]$row.ResultLayoutUs + 1) {
        throw "分段时序不符 $expected $number"
    }
}
Write-Host '已核对 6 次查询、两次网络处理和一次缓存命中。'
