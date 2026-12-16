# 从归档复算独立进程的英译中耗时，无需模型或网络。
param([string]$Path = (Join-Path $PSScriptRoot '../docs/archive/phase-0/default-translation-local.csv'))

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$samples = @('greeting', 'reading', 'negation', 'number', 'condition', 'technical', 'passive', 'ambiguity')
$rows = @(Import-Csv -LiteralPath $Path)
if ($rows.Count -ne 11 * $samples.Count) { throw '英译中轮次不完整' }
$times = for ($i = 0; $i -lt $rows.Count; $i++) {
    $row = $rows[$i]
    if ($row.round -cne [string][Math]::Floor($i / $samples.Count) -or
        $row.case -cne $samples[$i % $samples.Count] -or $row.han -cne '1' -or
        [long]$row.rss_bytes -le 0 -or [long]$row.elapsed_ns -le 0) {
        throw "样本顺序、输出或计时异常，数据行 $($i + 1)"
    }
    if ($i -ge $samples.Count) { [long]$row.elapsed_ns }
}
$ordered = @($times | Sort-Object)
[pscustomobject]@{
    WarmCount = $ordered.Count
    FirstMs = [long]$rows[0].elapsed_ns / 1e6
    MedianMs = ($ordered[39] + $ordered[40]) / 2e6
    P95Ms = $ordered[[Math]::Ceiling(0.95 * $ordered.Count) - 1] / 1e6
    MaxMs = $ordered[-1] / 1e6
}
