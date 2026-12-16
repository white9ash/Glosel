#requires -Version 7.2
# 独立复算历史数据，无需构建应用或准备词库。
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

& "$PSScriptRoot/check-phase0.ps1"
& "$PSScriptRoot/check-mvp.ps1"

$phase2 = Join-Path $PSScriptRoot '../docs/archive/phase-2'
# 只复算固定样本，不启动桌面，不以资源达标作为离线检查的通过条件。
$samples = Join-Path $phase2 'phase-2-resources.csv'
$groups = @(& "$PSScriptRoot/summarize-measure.ps1" -Path $samples -Phase2)
$focus = Join-Path $phase2 'phase-2-focus-resources.csv'
$focusRows = @(Import-Csv -LiteralPath $focus)
if (!($focusRows | Where-Object { $_.Stage -eq 'speech' -and $_.SpeechWorkers -eq '1' }) -or
    ($focusRows | Where-Object { $_.Stage -ne 'speech' -and $_.SpeechWorkers -ne '0' })) {
    throw '图标复核后的同版回归中，语音子进程与播放阶段不符'
}
$groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $focus -Phase2 | ForEach-Object {
    $_.Stage = "focus/$($_.Stage)"
    $_
})
$speech = Join-Path $phase2 'phase-2-speech-resources.csv'
$silent = Join-Path $phase2 'phase-2-silent-resources.csv'
$withVoice = @(Import-Csv -LiteralPath $speech)
$withoutVoice = @(Import-Csv -LiteralPath $silent)
if (!($withVoice | Where-Object { $_.Stage -eq 'speech' -and $_.SpeechWorkers -eq '1' }) -or
    ($withoutVoice | Where-Object SpeechWorkers -ne '0')) { throw '语音进程采样与对照组不符' }
$groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $speech -Phase2 -Phase2Stage stream_idle,speech_idle,cancel_idle -LongTextStage cancel_idle)
$groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $silent -Phase2 -Phase2Stage short_idle,long_idle -LongTextStage long_idle)
$reuse = Join-Path $phase2 'phase-2-retention-default.csv'
$release = Join-Path $phase2 'phase-2-retention-release.csv'
$groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $reuse -Phase2 -Phase2Stage short_idle,read_idle,repeat_idle,select_idle,restore_idle -LongTextStage read_idle,repeat_idle,select_idle,restore_idle)
$groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $release -Phase2 -Phase2Stage short_idle,hidden_idle,released_idle -LongTextStage hidden_idle,released_idle)
foreach ($group in $groups) {
    $status = if ($group.IdleWithinLimit) { '达标' } else { '超限' }
    Write-Output "B22 归档 $($group.Stage)，有效样本 $($group.Samples)，平均专用工作集 $($group.MeanPrivateMB) MB，上限 $($group.IdleLimitMB) MB（$status），整机 CPU $($group.MachineCpuPercent)%"
}

& "$PSScriptRoot/check-phase3.ps1"
