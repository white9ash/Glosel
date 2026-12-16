#requires -Version 7.2
# C24 只构建和解包，从不运行安装器或发布文件。
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Join-Path $PSScriptRoot '..')
if (-not $IsWindows) { throw '候选包需要 Windows x64' }

function Get-CandidateSource {
    $head = git rev-parse --verify HEAD
    if ($LASTEXITCODE -or $head -cnotmatch '^[a-f0-9]{40}$') { throw '无法识别提交' }
    $changed = git status --porcelain
    if ($LASTEXITCODE) { throw '无法检查工作区' }
    if ($env:GITHUB_ACTIONS -and ($head -cne $env:GITHUB_SHA -or $changed)) {
        throw '工作区有变更或检出的提交与本次运行不一致'
    }
    if ($changed) { Write-Warning '本地有未提交改动，本轮仅供演练' }
    return @{ commit = $head; dirty = [bool]$changed }
}

$source = Get-CandidateSource
$metadata = cargo metadata --locked --offline --no-deps --format-version=1
if ($LASTEXITCODE) { throw '读取工作区失败' }
$version = (($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'glosel').version
$tag = "v$version"
foreach ($script in 'build-portable.py', 'build-installer.py') {
    python -I -X utf8 "scripts/$script" --release-tag $tag
    if ($LASTEXITCODE) { throw "$script 构建失败" }
}
$json = python -I -X utf8 scripts/windows_candidate.py $tag
if ($LASTEXITCODE) { throw '分发文件复核失败' }
$report = $json | ConvertFrom-Json -AsHashtable
if ($report.version -cne $version) { throw '分发版本不符' }

# 独立复算两份落盘文件、校验文件及 ZIP 内主程序，避免只信任打包脚本的输出。
foreach ($item in $report.portable, $report.installer) {
    $file = Get-Item -LiteralPath (Join-Path target/dist $item.name)
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $line = [IO.File]::ReadAllText($file.FullName + '.sha256')
    if ($item.bytes -ne $file.Length -or $hash -cne $item.sha256 -or
        $line -cne "$hash  $($item.name)`n") { throw "大小或摘要不符 $($item.name)" }
}
$info = (Get-Item -LiteralPath (Join-Path target/dist $report.installer.name)).VersionInfo
$numeric = $info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart, $info.FilePrivatePart -join '.'
if ($info.ProductName -cne 'Glosel' -or $info.ProductVersion -cne $version -or
    $info.FileVersion -cne $version -or $numeric -cne "$version.0") { throw '安装器版本资源不符' }

$zip = [IO.Compression.ZipFile]::OpenRead((Get-Item -LiteralPath (Join-Path target/dist $report.portable.name)).FullName)
try {
    $entry = $zip.GetEntry('Glosel/glosel.exe')
    $stream = $entry.Open()
    try { $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant() }
    finally { $stream.Dispose() }
    if ($hash -cne $report.executable.sha256 -or $entry.Length -ne $report.executable.bytes) {
        throw '解压后的主程序不符'
    }
} finally { $zip.Dispose() }

$report.rustc = rustc --version
if ($LASTEXITCODE) { throw '无法核对 rustc' }
$report.cargo = cargo --version
if ($LASTEXITCODE) { throw '无法核对 Cargo' }
$report.python = python -I --version
if ($LASTEXITCODE) { throw '无法核对 Python' }
$report.nsis = 'NSIS-Tool 3.13.0'
$report.nsis_sha256 = (Get-FileHash -LiteralPath target/nsis-tool.3.13.0.nupkg).Hash.ToLowerInvariant()
$report.lock_sha256 = (Get-FileHash -LiteralPath Cargo.lock).Hash.ToLowerInvariant()
$after = Get-CandidateSource
if ($source.commit -cne $after.commit) { throw '构建期间提交发生变化' }
$report.commit = $source.commit
$report.dirty = $source.dirty -or $after.dirty
$report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath target/dist/candidate.json -Encoding utf8NoBOM

$summary = @(
    "### Glosel $tag · Windows x64 候选包核验"
    "$($report.commit) · $($report.rustc) · $($report.cargo)"
    ''
    '| 文件 | 字节 | 超出 30 MB 的字节数 | SHA-256 |'
    '| --- | ---: | ---: | --- |'
    foreach ($item in $report.portable, $report.installer, $report.executable) {
        "| $($item.name) | $($item.bytes) | $($item.over_target_bytes) | $($item.sha256) |"
    }
    ''
    '未附词库。仅保留核验报告，未签名或发布。'
)
$summary
if ($env:GITHUB_STEP_SUMMARY) {
    $summary | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Encoding utf8NoBOM
    foreach ($item in $report.portable, $report.installer, $report.executable) {
        Write-Host "::notice title=C24::$($item.name) $($item.bytes) bytes SHA-256 $($item.sha256)"
    }
}
