#requires -Version 7.2
# 只读复核 Phase 0 的固定归档。无需联网、桌面、真实词库或凭据。
[CmdletBinding()]
param([string]$EvidenceDirectory = (Join-Path $PSScriptRoot '../docs/archive/phase-0'))

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# P0-1 早期 CSV 使用中文日志作为阶段名，缺少后续采样中的逻辑处理器数字段。
$rows = @(Import-Csv -LiteralPath (Join-Path $EvidenceDirectory 'window-resources.csv') -Encoding utf8)
$stages = [ordered]@{
    'INFO 测量开始，空闲 10 秒' = 6
    'INFO 开始连续查询' = 7
    'INFO 查询结束，空闲 10 秒' = 6
}
$index = 0
$lastSeconds = 0
$lastCpu = 0
foreach ($stage in $stages.Keys) {
    $count = $stages[$stage]
    $start = $index
    for ($i = 0; $i -lt $count; $i++) {
        $row = $rows[$index++]
        if ($row.Stage.Trim() -cne $stage -or [long]$row.PrivateWorkingSetBytes -le 0 -or
            $row.Seconds -notmatch '^\d+(\.\d+)?$' -or [double]$row.Seconds -le $lastSeconds -or
            $row.CpuSeconds -notmatch '^\d+(\.\d+)?$' -or [double]$row.CpuSeconds -lt $lastCpu) {
            throw "P0-1 第 $index 条采样异常"
        }
        $lastSeconds = [double]$row.Seconds
        $lastCpu = [double]$row.CpuSeconds
    }
    $valid = $rows[($start + 1)..($index - 1)]
    $mean = ($valid | Measure-Object PrivateWorkingSetBytes -Average).Average / 1e6
    $cpu = 100 * ($lastCpu - [double]$valid[0].CpuSeconds) / ($lastSeconds - [double]$valid[0].Seconds) / 8
    Write-Output ('P0-1 {0}，平均专用工作集 {1:F2} MB，整机 CPU {2:F2}%' -f $stage, $mean, $cpu)
}
if ($index -ne $rows.Count) { throw 'P0-1 采样文件存在额外记录' }

& "$PSScriptRoot/check-p02.ps1" -EvidenceDirectory $EvidenceDirectory
foreach ($file in 'dictionary-timings.csv', 'phase-0-dictionary.csv') {
    Write-Output $file
    & "$PSScriptRoot/check-p03.ps1" -Path (Join-Path $EvidenceDirectory $file) |
        Where-Object Route -EQ 'all' | Format-List | Out-String
}
& "$PSScriptRoot/check-p031.ps1" -Path (Join-Path $EvidenceDirectory 'default-translation-local.csv') |
    Format-List | Out-String
& "$PSScriptRoot/test-google-translation.ps1"

foreach ($file in 'scheduling-before.csv', 'scheduling-after.csv', 'scheduling-short.csv', 'phase-0-resources.csv') {
    $long = $file -ne 'scheduling-short.csv'
    $summary = & "$PSScriptRoot/summarize-measure.ps1" -Path (Join-Path $EvidenceDirectory $file) -Long:$long
    foreach ($stage in $summary) {
        Write-Output ('{0} {1}，有效样本 {2}，平均专用工作集 {3:F2} MB，整机 CPU {4:F3}%' -f
            $file, $stage.Stage, $stage.Samples, $stage.MeanPrivateMB, $stage.MachineCpuPercent)
    }
}
