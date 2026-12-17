#requires -Version 7.2
# 与 Windows CI 共用。依赖须已按 Cargo.lock 准备好，本脚本不下载依赖或启动交互验收。
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw '请在 Windows 上运行，其他平台会跳过桌面模块的离线测试。' }

# 运行前先让 libtest 只列出默认跳过项。移除 #[ignore] 时必须先停下来，避免误启动实机操作。
$manual = @(
    'a01_desktop'
    'desktop::popup_check::drag_before_async_resize'
    'desktop::popup_check::c06_corners_reuse_one_popup_for_each_layout_and_font'
    'desktop::popup_check::b07_to_b09_public_playback'
    'desktop::popup_check::c11_public_playback_from_popup'
    'desktop::popup_check::stream::c12_builtin_stream'
    'desktop::popup_check::stream::c12_http_stream'
    'speech_worker::tests::b08_missing_model_and_bad_recording_use_system'
    'speech_worker::tests::b09_stop_local_model_does_not_restart_with_system'
    'desktop::popup_check::copy_loopback_result_on_desktop'
    'desktop::work::upload::c05_desktop_edit_local_only'
    'dictionary::tests::verify_local_p03_dictionary'
    'desktop::welcome::tests::c07_local_csv_first_word_and_restart'
    'speech::tests::b08_windows_session_recovers_and_reuses_complete_audio'
    'speech::tests::b08_desktop_english_synthesis_and_cancellation'
    'speech::piper::tests::b08_local_piper_returns_pcm_and_cancels'
    'pronunciation::tests::b07_live_apple_recordings'
    'desktop::tests::clipboard_warning_on_desktop'
    'desktop::tests::hotkey_conflict_on_desktop'
    'desktop::tests::hotkeys_released_on_desktop'
    'desktop::tests::c08_tray_drop_releases_both_hotkeys_before_restart'
    'copy::snapshot::probe::guarded_desktop'
    'copy::snapshot::probe::compare_desktop_snapshot'
    'copy::snapshot::probe::notepad_rewrite'
    'copy::snapshot::station::isolated_clipboard'
    'classic_edit_copy'
    'classic_edit_hotkey'
    'classic_edit_late'
    'native_selection'
    'perf::edit_performance'
    'perf::rapid_selection'
    'perf::uia_performance'
    'uia_stability'
)

$offline = $env:CARGO_NET_OFFLINE
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $env:CARGO_NET_OFFLINE = 'true'
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw 'Rust 格式检查失败' }
    cargo clippy --workspace --all-targets --locked --offline -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Clippy 检查失败' }

    $tests = @('test', '--workspace', '--locked', '--offline', '--')
    $ignored = @(cargo @tests --list --ignored --format terse | ForEach-Object {
        if ($_ -cmatch '^(.+): test$') { $Matches[1] }
    })
    if ($LASTEXITCODE -ne 0) { throw '无法列出默认跳过的测试' }
    $changes = Compare-Object -ReferenceObject $manual -DifferenceObject $ignored -CaseSensitive
    if ($changes) {
        throw "默认跳过清单变化，已停止执行。请核对 #[ignore] 和脚本清单。$($changes.InputObject -join ', ')"
    }
    Write-Output "已确认 $($ignored.Count) 项专项测试默认跳过。"

    $passed = @(cargo @tests --format pretty --color never | ForEach-Object {
        Write-Host $_
        if ($_ -cmatch '^test (.+) \.\.\. ok$') { $Matches[1] }
    })
    if ($LASTEXITCODE -ne 0) { throw '工作区测试失败' }
    # 每个代表测试只登记一次。Cases 可留空，表示独立必跑项。
    $required = @(Import-Csv -LiteralPath "$PSScriptRoot/regression-cases.csv")
    foreach ($row in $required) {
        if ($passed -cnotcontains $row.Test) {
            throw "缺少通过记录 $($row.Cases) $($row.Group) $($row.Test)"
        }
    }
    $expected = @(
        1..13 | ForEach-Object { 'A{0:D2}' -f $_ }
        1..21 | ForEach-Object { 'B{0:D2}' -f $_ }
        (1..12 + 15,16,18,21,22,23) | ForEach-Object { 'C{0:D2}' -f $_ }
    )
    $covered = @($required.Cases -split ' ' | Where-Object { $_ } | Sort-Object -Unique -CaseSensitive)
    $changes = Compare-Object $expected $covered -CaseSensitive
    if ($changes) { throw "离线验收编号缺失或未知 $($changes.InputObject -join ', ')" }
    Write-Output "工作区通过 $($passed.Count) 项，覆盖 $($required.Count) 组代表用例和 $($covered.Count) 个验收编号。"
} finally {
    $env:CARGO_NET_OFFLINE = $offline
    Pop-Location
}
