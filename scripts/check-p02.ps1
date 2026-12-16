# 离线核对 P0-2 归档。禁止启动桌面程序或访问剪贴板。
[CmdletBinding()]
param([string]$EvidenceDirectory = (Join-Path $PSScriptRoot '../docs/archive/phase-0'))

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Read-SelectionEvidence([string]$Name, [int]$Count, [string]$TimeColumn, [string[]]$Keys) {
    $rows = @(Import-Csv -LiteralPath (Join-Path $EvidenceDirectory $Name) -Encoding utf8)
    if ($rows.Count -ne $Count) { throw "$Name 记录数应为 $Count，实际为 $($rows.Count)" }
    foreach ($row in $rows) {
        if ($row.$TimeColumn -notmatch '^\d+$' -or $row.index -notmatch '^\d+$') {
            throw "$Name 存在无效时间或索引"
        }
    }
    # Chrome 按每个选区重新编号，Edge 在同一批次内连续编号。
    if ($Name -eq 'pdf-selection-timings.csv') {
        $groups = $rows | Group-Object { if ($_.batch -like 'c26_*') { "$($_.batch)/$($_.case)" } else { $_.batch } }
    } else {
        $groups = $rows | Group-Object -Property $Keys
    }
    foreach ($group in $groups) {
        # VS Code 空选区对照沿用相邻热键序列的下一个编号。
        $first = if ($Name -eq 'real-app-timings.csv' -and $group.Group[0].scope -eq 'control') { 11 } else { 0 }
        $indices = @($group.Group | ForEach-Object { [int]$_.index } | Sort-Object)
        for ($i = 0; $i -lt $indices.Count; $i++) {
            if ($indices[$i] -ne ($first + $i)) { throw "$Name 组 $($group.Name) 索引重复或缺失" }
        }
    }
    return $rows
}

function Assert-SelectionCount([string]$Name, [array]$Rows, [int]$Count) {
    if ($Rows.Count -ne $Count) { throw "$Name 应为 $Count，实际为 $($Rows.Count)" }
    Write-Output "$Name $Count"
}

$platform = Read-SelectionEvidence 'selection-timings.csv' 56 total_us group,pump
$apps = Read-SelectionEvidence 'real-app-timings.csv' 188 total_us scope,group,path,case
$pdf = Read-SelectionEvidence 'pdf-selection-timings.csv' 73 total_us batch
$history = Read-SelectionEvidence 'selection-stability.csv' 156 elapsed_us suite
$release = Read-SelectionEvidence 'selection-acceptance.csv' 139 elapsed_us suite

Assert-SelectionCount '经典 Edit 消息唤醒且四轮校验' @($platform | Where-Object {
    $_.group -eq 'edit' -and $_.pump -eq 'event' -and $_.checks -eq '4'
}) 11
Assert-SelectionCount '网页和 Word 只读匹配' @($apps | Where-Object {
    $_.scope -eq 'series' -and $_.group -in 'chrome','edge','word' -and $_.path -eq 'uia' -and
    $_.status -eq $_.case -and $_.focus_stable -eq 'true' -and $_.clipboard_stable -eq 'true'
}) 66
Assert-SelectionCount 'VS Code 回退匹配并恢复' @($apps | Where-Object {
    $_.group -eq 'vscode' -and $_.source -eq 'VsCodeCopy' -and $_.status -eq $_.case -and $_.restored -eq 'true'
}) 22
Assert-SelectionCount 'Chrome PDF 修复后只读匹配' @($pdf | Where-Object {
    $_.batch -in 'c26_single','c26_columns' -and $_.status -eq $_.case -and
    $_.source -eq 'Focused' -and $_.clipboard -eq 'unchanged' -and $_.focus_stable -eq 'true'
}) 44
$copies = @($pdf | Where-Object source -eq 'EdgePdfCopy')
Assert-SelectionCount 'Edge PDF 回退记录恢复' @($copies | Where-Object clipboard -eq 'restored') 12
Assert-SelectionCount 'Edge PDF 回退预置分类一致' @($copies | Where-Object { $_.status -eq $_.case }) 11
Assert-SelectionCount 'Edge PDF 需单独目视核对的部分选区' @($copies | Where-Object {
    $_.case -eq 'right_missing_last' -and $_.status -eq 'other'
}) 1
Assert-SelectionCount '经典 Edit 迟到写入且恢复未确认' @($history | Where-Object {
    $_.case -eq 'edit_late' -and $_.outcome -eq 'restore_unconfirmed' -and $_.clipboard -eq 'late_write'
}) 1

$baseline = @($history | Where-Object suite -in 'native_selection','uia_stability','rapid')
$diff = Compare-Object $baseline $release -Property suite,index,case,outcome,clipboard
if ($diff) { throw '发布版与 P0-2.7 只读对照的用例、响应或剪贴板标记不同' }
$rapid = @($release | Where-Object suite -eq 'rapid')
$times = @($rapid | Where-Object outcome -eq 'matched' | ForEach-Object { [int]$_.elapsed_us } | Sort-Object)
Assert-SelectionCount '连续组正文匹配' $times 60
Assert-SelectionCount '连续组空白或折叠' @($rapid | Where-Object outcome -eq 'empty') 40
Assert-SelectionCount '连续组取消' @($rapid | Where-Object outcome -eq 'cancelled') 20
$middle = [int]($times.Count / 2)
$median = ($times[$middle - 1] + $times[$middle]) / 2000
$p95 = $times[[math]::Ceiling($times.Count * 0.95) - 1] / 1000
Write-Output "连续组有效取词中位数 $median ms，P95 $p95 ms"
