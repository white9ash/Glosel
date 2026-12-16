# 离线复算词典探针的固定公开样例。无网络、密钥或词库依赖。
param([string]$Path = (Join-Path $PSScriptRoot '../docs/archive/phase-0/dictionary-timings.csv'))
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$expected = [ordered]@{
    'hello' = 'exact'
    'BILINGUAL' = 'exact'
    'running' = 'exact'
    'went' = 'exact'
    'state-of-the-art' = 'exact'
    "don't" = 'exact'
    'take into account' = 'exact'
    'user name' = 'exact'
    'actioned' = 'lemma'
    'get User Name' = 'miss'
    'GloselAlpha' = 'miss'
}
$keys = @($expected.Keys)
$rows = @(Import-Csv -LiteralPath $Path -Encoding utf8)
if ($rows.Count -ne 110 * $keys.Count) { throw '词典样本总数异常' }
foreach ($mode in 'reopen', 'warm') {
    $rounds = if ($mode -eq 'reopen') { 10 } else { 100 }
    $group = @($rows | Where-Object mode -CEQ $mode)
    if ($group.Count -ne $rounds * $keys.Count) { throw "阶段样本数异常 $mode" }
    for ($i = 0; $i -lt $group.Count; $i++) {
        $row = $group[$i]
        $key = $keys[$i % $keys.Count]
        if ($row.index -cne "$i" -or $row.sample -cne $key -or
            $row.route -cne $expected[$key] -or $row.elapsed_ns -notmatch '^[1-9][0-9]*$') {
            throw "词典样本不匹配 $mode $i"
        }
    }
    foreach ($kind in 'all', 'exact', 'lemma', 'miss') {
        $ns = @($group | Where-Object { $kind -eq 'all' -or $_.route -eq $kind } |
            ForEach-Object { [long]$_.elapsed_ns } | Sort-Object)
        $n = $ns.Count
        $median = ($ns[[math]::Floor(($n - 1) / 2)] + $ns[[math]::Floor($n / 2)]) / 2
        [pscustomobject]@{
            Mode = $mode
            Route = $kind
            Count = $n
            MedianMs = [math]::Round($median / 1e6, 5)
            P95Ms = $ns[[math]::Ceiling($n * 0.95) - 1] / 1e6
            MaxMs = $ns[-1] / 1e6
        }
    }
}
