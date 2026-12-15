#requires -Version 7.4
# C12 桌面专项。两次启动相同的 Release 测试程序，不操作键鼠、系统剪贴板或真实服务。
param([Parameter(Mandatory)][ValidatePattern('^[a-zA-Z0-9_-]{1,40}$')][string]$RunLabel)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw '需要 Windows 桌面' }
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $dir = Join-Path $PWD "target/c12-stream-$RunLabel"
    $null = New-Item -ItemType Directory -Path $dir
    $artifacts = @(cargo test --offline --locked --release -p glosel --bin glosel --no-run --message-format=json |
        ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.executable -and $_.profile.test })
    if ($LASTEXITCODE -or $artifacts.Count -ne 1) { throw '未取得唯一的 Release 测试程序' }
    $exe = $artifacts[0].executable
    $hash = (Get-FileHash -LiteralPath $exe).Hash
    $hash | Set-Content -LiteralPath "$dir/sha256.txt"
    $series = foreach ($kind in 'builtin','http') {
        $log = "$dir/$kind.log"
        $name = "desktop::popup_check::stream::c12_$($kind)_stream"
        $process = Start-Process -FilePath $exe -ArgumentList @('--exact',$name,'--ignored','--nocapture','--test-threads=1') -WindowStyle Hidden -Wait -PassThru -Environment @{GLOSEL_PERF='1';APPDATA=$dir} -RedirectStandardOutput $log -RedirectStandardError "$dir/$kind.err"
        if ($process.ExitCode -or (Get-FileHash -LiteralPath $exe).Hash -ne $hash) {
            throw "$kind 专项失败或程序已变化，请检查 $dir"
        }
        $rows = @(& "$PSScriptRoot/export-phase3-timing.ps1" -Log $log -RunId ([guid]::NewGuid().ToString('N')))
        $checks = @(Get-Content -LiteralPath $log | Where-Object { $_ -cmatch ' stage="stream_sample"' })
        if ($rows.Count -ne 20 -or $checks.Count -ne 20) { throw "$kind 流式计时或正文核验缺失" }
        $http = if ($kind -eq 'http') { 'true' } else { 'false' }
        for ($i = 0; $i -lt 20; $i++) {
            $row = $rows[$i]
            $id = $i + 1
            if ($row.Query -ne "$id" -or $row.Via -ne 'demo' -or $row.Ok -ne 'true' -or
                !$checks[$i].EndsWith("id=RequestId($id) http=$http chunks=3 partial=true")) {
                throw "$kind 请求 $id 的入口、终态或分段显示不符"
            }
            $row | Select-Object @{Name='Mode';Expression={$kind}},Query,StartUs,FirstLayoutUs,FirstChunkUs,BodyLayoutUs,TerminalUs,AfterTerminalUs
        }
    }
    $series | Export-Csv -LiteralPath "$dir/stream.csv" -NoTypeInformation -UseQuotes AsNeeded
    Write-Host "流式采样已保存到 $dir，测试程序 SHA-256 $hash"
    & "$PSScriptRoot/summarize-latency.ps1" -Stream -Directory $dir
} finally {
    Pop-Location
}
