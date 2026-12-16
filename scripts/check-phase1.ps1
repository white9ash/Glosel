#requires -Version 7.2
# 保留旧文档中的全量回归入口。日常开发直接运行 check.ps1。
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/check.ps1"
& "$PSScriptRoot/check-archives.ps1"
