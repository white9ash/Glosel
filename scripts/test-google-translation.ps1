#requires -Version 7.2
# 默认仅测试响应判定。显式 -Live 才使用一次性个人密钥请求两个固定公开句子。
[CmdletBinding()]
param([switch]$Live)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Get-TranslationCheck {
    param([int]$Status, [string]$Body, [string]$ExpectedLanguage)
    if ($Status -eq 429) { return 'quota' }
    if ($Status -eq 401) { return 'authentication' }
    if ($Status -eq 403) {
        if ($Body -match 'Daily Limit Exceeded|User Rate Limit Exceeded|quotaExceeded|rateLimitExceeded') {
            return 'quota'
        }
        return 'denied'
    }
    if ($Status -ne 200) { return 'http-failure' }
    try {
        $root = ConvertFrom-Json -InputObject $Body -AsHashtable -Depth 16
        $items = $root['data']['translations']
        if ($items -isnot [array] -or $items.Length -ne 1) { return 'invalid-response' }
        $entry = $items[0]
        if ($entry['detectedSourceLanguage'] -cne $ExpectedLanguage) { return 'unexpected-source' }
        $value = $entry['translatedText']
        if ($value -isnot [string] -or $value -notmatch '[\u4e00-\u9fff]') { return 'missing-chinese' }
        return 'pass'
    } catch {
        return 'invalid-response'
    }
}

if (-not $Live) {
    $valid = '{"data":{"translations":[{"detectedSourceLanguage":"en","translatedText":"你好"}]}}'
    $cases = @(
        ,@(200, $valid, 'pass')
        ,@(200, $valid.Replace('"en"', '"ja"'), 'unexpected-source')
        ,@(200, $valid.Replace('你好', 'Hello'), 'missing-chinese')
        ,@(200, $valid.Replace('你好', ''), 'missing-chinese')
        ,@(200, '{"data":{"translations":[]}}', 'invalid-response')
        ,@(200, '<html>', 'invalid-response')
        ,@(401, '', 'authentication')
        ,@(403, '{"error":{"status":"PERMISSION_DENIED"}}', 'denied')
        ,@(403, '{"error":{"message":"User Rate Limit Exceeded"}}', 'quota')
        ,@(429, '', 'quota')
        ,@(503, $valid, 'http-failure')
    )
    foreach ($case in $cases) {
        if ((Get-TranslationCheck $case[0] $case[1] 'en') -ne $case[2]) {
            throw "离线响应判定异常，预期 $($case[2])"
        }
    }
    Write-Output "Google v2 离线响应判定通过，共 $($cases.Count) 项，未联网。"
    return
}

if (-not $IsWindows -or [Console]::IsInputRedirected) { throw '请在 Windows 交互终端运行。' }
$handler = [System.Net.Http.HttpClientHandler]::new()
$handler.AllowAutoRedirect = $false
$handler.UseCookies = $false
$client = [System.Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromSeconds(10)
$secret = Read-Host '将调用 Google v2，可能计费。输入个人 API Key（留空取消）' -AsSecureString
try {
    if ($secret.Length -eq 0) { return }
    try {
        $client.DefaultRequestHeaders.Add('X-Goog-Api-Key', [System.Net.NetworkCredential]::new('', $secret).Password)
    } catch {
        throw '密钥请求头格式错误。'
    }
    $samples = [ordered]@{
        en = 'Read at your own pace.'
        ja = 'これはペンです。'
    }
    foreach ($lang in $samples.Keys) {
        $payload = @{q = $samples[$lang]; target = 'zh-CN'; format = 'text'} | ConvertTo-Json -Compress
        $content = [System.Net.Http.StringContent]::new($payload, [Text.Encoding]::UTF8, 'application/json')
        $response = $null
        $status = 0
        $timer = [Diagnostics.Stopwatch]::StartNew()
        try {
            $response = $client.PostAsync('https://translation.googleapis.com/language/translate/v2', $content).GetAwaiter().GetResult()
            $status = [int]$response.StatusCode
            $result = Get-TranslationCheck $status $response.Content.ReadAsStringAsync().GetAwaiter().GetResult() $lang
        } catch [OperationCanceledException] {
            $result = 'timeout'
        } catch {
            $result = 'transport-failure'
        } finally {
            $timer.Stop()
            if ($null -ne $response) { $response.Dispose() }
            $content.Dispose()
        }
        Write-Output "source_expected=$lang target=zh-CN http=$status result=$result elapsed_ms=$($timer.ElapsedMilliseconds)"
        if ($result -ne 'pass') { throw '验证未通过，已停止后续请求。' }
    }
} finally {
    $secret.Dispose()
    $client.DefaultRequestHeaders.Clear()
    $client.Dispose()
}
