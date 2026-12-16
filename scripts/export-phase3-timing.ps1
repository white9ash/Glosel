# 从本机日志中仅提取固定枚举、请求序号和计时。保留取消、缺少排版及只显示图标的行。
param(
    [Parameter(Mandatory)][string]$Log,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{32}$')][string]$RunId,
    [switch]$RequireCleanExit
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$columns = [ordered]@{
    icon = 'IconUs'
    query_start = 'StartUs'
    resolve = 'ResolveUs'
    lookup_return = 'LookupUs'
    first_chunk = 'FirstChunkUs'
    terminal = 'TerminalUs'
    first_layout = 'FirstLayoutUs'
    first_body_layout = 'BodyLayoutUs'
    result_layout = 'AfterTerminalUs'
}
$queries = [ordered]@{}
$exits = 0
foreach ($line in [IO.File]::ReadLines((Resolve-Path -LiteralPath $Log).Path)) {
    # 退出标记早于 GPUI 消息循环结束，必须检查到进程日志末尾。
    if ($RequireCleanExit) {
        if ($line -cmatch '退出原型 completed=[1-9]\d*$') { $exits++ }
        if ($line -cmatch '^\s*ERROR\b|退出时未能收起弹窗') {
            throw '窗口或运行时错误，请检查本机日志'
        }
    }
    if ($line -cnotmatch ' stage="([a-z_]+)" id=RequestId\(([0-9]+)\)' -or !$columns.Contains($Matches[1])) { continue }
    $stage = $Matches[1]
    $id = $Matches[2]
    if (!$queries.Contains($id)) {
        $record = [ordered]@{ RunId = $RunId; Query = $id; Via = ''; Hit = ''; Ok = '' }
        foreach ($key in $columns.Values) { $record[$key] = $null }
        $queries[$id] = $record
    }
    $row = $queries[$id]
    $column = $columns[$stage]
    if ($null -ne $row[$column] -or $line -cnotmatch ' elapsed_us=(\d+)$') {
        throw "请求 $id 的 $stage 重复或缺少耗时"
    }
    $row[$column] = [long]$Matches[1]
    if ($stage -eq 'query_start' -and $line -cmatch ' via="(demo|icon|hotkey)" ') { $row.Via = $Matches[1] }
    if ($stage -eq 'lookup_return' -and $line -cmatch ' hit=(true|false) ') { $row.Hit = $Matches[1] }
    if ($stage -eq 'terminal' -and $line -cmatch ' ok=(true|false) ') { $row.Ok = $Matches[1] }
}
if (!$queries.Count) { throw '没有可关联的计时事件' }
if ($RequireCleanExit -and $exits -ne 1) { throw '缺少唯一的退出标记' }
foreach ($record in $queries.Values) { [pscustomobject]$record }
