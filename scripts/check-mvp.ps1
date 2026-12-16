#requires -Version 7.2
# 只读复核 2026-12-14 的固定归档，保留已知限制。不会启动实机验收。
param([string]$EvidenceDirectory = (Join-Path $PSScriptRoot '../docs/archive/phase-1'))
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$rows = @(Import-Csv -LiteralPath (Join-Path $EvidenceDirectory 'phase-1-desktop.csv') -Encoding utf8)
if ($rows.Count -ne 55) { throw '桌面记录数与 P1-7.2 不符' }
$counts = @{ match = 0; rejected = 0; limitation = 0 }
$rejections = 'pdf_unavailable', 'protected', 'unsupported', 'changed', 'denied'
for ($i = 0; $i -lt $rows.Count; $i++) {
    $row = $rows[$i]
    $id = $i + 1
    if ($row.id -cne "$id" -or !$row.app -or !$row.case -or !$row.expected -or !$row.actual) {
        throw "桌面记录编号或结果缺失 $id"
    }
    $verdict = if ($id -in 15, 16) {
        $expected = if ($id -eq 15) { 'a' } else { 'lines' }
        if ($row.app -cne 'vscode' -or $row.expected -cne $expected -or $row.actual -cne 'empty') {
            throw "VS Code 限制记录不符 $id"
        }
        'limitation'
    } elseif ($row.expected -cne $row.actual) {
        throw "未登记的桌面差异 $id"
    } elseif ($row.actual -cin $rejections) { 'rejected' } else { 'match' }
    if ($row.verdict -cne $verdict) { throw "结果分类不符 $id" }
    $counts[$verdict]++

    $focus = if ($id -in 37, 46) { 'false' } else { 'true' }
    if ($row.focus_unchanged -cne $focus) { throw "焦点记录不符 $id" }
    $clipboard = if ($id -le 20) { 'off' } elseif ($id -le 39) { 'unchanged' }
        elseif ($id -le 52) { 'restored' } else { 'no_copy' }
    if ($row.clipboard -cne $clipboard) { throw "剪贴板记录不符 $id" }
    if ($clipboard -eq 'restored') {
        $app = if ($id -in 40, 41, 52) { 'edge' } else { 'classic_edit' }
        if ($row.app -cne $app) { throw "受限复制应用不符 $id" }
    }
}
if ($counts.match -ne 34 -or $counts.rejected -ne 19 -or $counts.limitation -ne 2) {
    throw '桌面分类总数与移交报告不符'
}
if ($rows[39].actual -cne 'right_missing_last' -or $rows[51].source -cne 'EdgePdfNoRangeCopy' -or
    $rows[51].actual -cne 'local_only') { throw 'Edge PDF 边界或外发限制记录不符' }
Write-Output 'MVP 桌面归档 55 条，34 条符合预期，19 条预期拒绝，2 条已知限制，13 条有恢复记录。'

& "$PSScriptRoot/check-p173.ps1" -EvidenceDirectory $EvidenceDirectory | ForEach-Object {
    Write-Output ("A14 {0}，有效样本 {1}，平均专用工作集 {2} MB，整机 CPU {3}%" -f
        $_.Stage, $_.Samples, $_.MeanPrivateMB, $_.MachineCpuPercent)
}
