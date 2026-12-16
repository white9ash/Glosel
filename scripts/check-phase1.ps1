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
    'dictionary::tests::verify_local_p03_dictionary'
    'speech::tests::b08_windows_session_recovers_and_reuses_complete_audio'
    'speech::tests::b08_desktop_english_synthesis_and_cancellation'
    'speech::piper::tests::b08_local_piper_returns_pcm_and_cancels'
    'pronunciation::tests::b07_live_apple_recordings'
    'desktop::tests::clipboard_warning_on_desktop'
    'desktop::tests::hotkey_conflict_on_desktop'
    'desktop::tests::hotkeys_released_on_desktop'
    'desktop::tests::c08_tray_drop_releases_both_hotkeys_before_restart'
    'copy::snapshot::probe::guarded_desktop'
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

# 检查各组的代表用例实际通过。新增常规测试自动运行，不固定工作区总数。
$required = [ordered]@{
    '配置与子进程' = 'config_commands_are_isolated_and_redacted'
    '预览时序' = 'release_deadline_and_read_completion_gate_exactly_one_icon'
    '图标复核' = 'desktop::work::tests::recheck_rejects_changed_text_bounds_source_focus_policy_and_lost_selection'
    '复制恢复' = 'newer_writes_survive_before_copy_and_before_restore'
    '复制外发权限' = 'desktop::work::upload::blocked_unsafe_or_stale_selection_never_reaches_either_service'
    '模拟调度与回退' = 'timeout_then_broken_stream_then_clean_fallback'
    '凭据隔离' = 'desktop::loopback::cloud_credential_failure_prevents_both_clients_from_starting'
    '回环与冷却' = 'desktop::work::queries::submission::both_entries_share_success_and_cooldown_without_cross_service_retries'
    '取消与迟到结果' = 'desktop::work::queries::submission::switching_closing_or_replacing_aborts_http_and_rejects_late_updates'
    '词典、缓存与弹窗' = 'desktop::work::queries::public_samples_reuse_one_popup_across_both_entries_dictionary_and_cache'
    '选区与全文复制' = 'popup::tests::clipboard_receives_only_complete_bodies_or_selected_characters'
    '候选词典分流' = 'dictionary::tests::b02_only_candidates_reach_the_dictionary'
    '精确与原形优先级' = 'tests::prefer_exact_then_unambiguous_lemma'
    '词库校验失败保护' = 'desktop::dictionary_update::tests::b04_bad_digest_schema_and_sample_never_replace_the_previous_release'
    '回环词典失败回退' = 'desktop::work::queries::collins::collins_miss_error_or_timeout_translates_the_original_once'
    '音频缓存隔离' = 'speech::cache::tests::cache_separates_accent_voice_language_and_skips_failed_or_cancelled_playback'
    '预览零请求' = 'desktop::work::tests::preview_never_reaches_copy_dictionary_or_network_and_hotkey_reads_afresh'
    '拒绝先于读取' = 'desktop::work::permissions::deny_before_read_and_reject_mismatched_source_or_changed_identity'
    '文本预处理' = 'text::tests::preserve_paragraphs_indentation_and_utf8_boundaries'
    '词典分类与原文回退' = 'desktop::work::queries::prepared_words_use_local_spelling_and_misses_keep_the_original_selection'
    '结构化词条' = 'dictionary::tests::structured_senses_preserve_optional_fields_and_reject_corrupt_rows'
    '词库升级' = 'desktop::dictionary_update::tests::b04_activate_only_complete_versions_and_refresh_the_reader'
    '回环词典取消' = 'desktop::work::queries::collins::collins_cancel_drops_pending_socket_and_forbids_fallback'
    '三种结果布局' = 'popup::tests::b06_dictionary_headings_are_separate_from_the_selectable_body'
    '六行双入口联测' = 'desktop::work::queries::b06_six_selections_share_layout_and_copy_rules_on_both_paths'
    '下载期间查词' = 'desktop::dictionary_update::tests::b04_queries_keep_old_version_during_partial_download'
    '手动发音请求' = 'popup::tests::b07_only_explicit_actions_on_the_visible_complete_result_can_request_speech'
    '录音口音与来源' = 'pronunciation::tests::b07_denies_before_lookup_and_pins_accent_and_media'
    '录音异常响应' = 'pronunciation::tests::b07_invalid_audio_and_timeout_fail_closed'
    '语音独立配置' = 'speech_worker::tests::b07_speech_settings_are_independent_and_survive_editing'
    '本机语音回退' = 'speech_worker::tests::b08_failure_falls_back_once_but_cancellation_never_does'
    '迟到录音隔离' = 'speech_worker::tests::b09_offline_and_late_recordings_cannot_start_playback_or_fallback'
    '音频管道边界' = 'speech_worker::tests::b09_recording_and_piper_have_separate_bounded_pipe_frames'
    '系统语音口音' = 'speech::tests::match_the_requested_accent_or_original_language_only'
    '桌面英语口音' = 'speech::sapi::tests::b08_desktop_voice_never_substitutes_a_different_accent'
    '桌面音频格式' = 'speech::sapi::tests::b08_pcm_header_requires_complete_samples_and_bounded_duration'
    '本机模型语言' = 'speech::tests::b08_piper_requires_matching_plain_english_and_read_action'
    '音频缓存淘汰' = 'speech::cache::tests::cache_limits_count_and_bytes_and_refreshes_recency'
    '音频原文字节上限' = 'speech::cache::tests::b09_text_limit_counts_utf8_bytes_and_rejected_audio_preserves_other_entries'
    '连续朗读取消' = 'popup::speech::tests::cancellation_stops_current_and_only_the_latest_queued_request_is_played'
    '朗读原文语言' = 'desktop::perf::tests::b08_fixture_reports_original_language_for_public_samples_only'
    '迟到朗读回复' = 'popup::speech::tests::b09_old_speech_cannot_stop_or_overwrite_a_new_accent'
    '重开释放音频' = 'popup::speech::tests::b09_reopening_before_release_is_consumed_still_drops_audio'
    '多服务配置' = 'b10_order_is_explicit_and_round_trips_without_secrets'
    '配置检查脱敏' = 'b10_check_config_reports_counts_without_contacting_or_exposing_services'
    '独立凭据地址' = 'credentials::tests::b10_target_binds_service_and_normalized_endpoint_only'
    '缺失凭据跳过' = 'desktop::services::tests::b10_inspection_skips_missing_keys_in_order_without_expanding_permissions'
    '端点凭据隔离' = 'desktop::services::tests::b10_switching_endpoint_cannot_reuse_or_forward_the_previous_key'
    '主动连接测试' = 'openai::tests::b10_probe_uses_public_input_once_and_redacts_errors'
    '逐字节流式翻译' = 'openai::tests::b11_json_and_bytewise_sse_preserve_identical_text'
    '异常断流' = 'openai::tests::b11_truncated_http_body_preserves_only_provisional_output'
    '整段流超时' = 'openai::tests::b11_slow_stream_does_not_extend_request_deadline'
    '增量交付与取消' = 'openai::tests::b11_session_delivers_before_eof_and_cancels_pending_read'
    '尝试编号隔离' = 'b12_only_newer_resets_switch_attempts_and_stale_events_cannot_finish'
    '回退条件与去重' = 'b12_only_transient_failures_can_advance_to_distinct_authorized_services'
    '按序转交授权' = 'b12_fallback_requires_nonempty_order_and_preserves_copy_permissions'
    '回退来源与正文' = 'desktop::loopback::routing::b12_ordered_stream_switch_clears_partial_source_and_ends_once'
    '跨服务转交限制' = 'desktop::loopback::routing::b12_restrictions_stop_and_google_modes_cannot_bridge_through_ai'
    'AI 译文缓存隔离' = 'openai::tests::cache::b13_complete_results_are_shared_only_within_one_configuration'
    'AI 缓存淘汰与限额' = 'openai::tests::cache::b13_cache_evicts_least_recent_and_never_stores_an_oversized_prefix'
    '弹窗片段合并' = 'desktop::updates::tests::b11_bursts_preserve_text_and_never_merge_across_boundaries'
    '流式来源切换与朗读' = 'desktop::work::queries::streaming::b12_ai_to_google_switch_preserves_only_current_reading_offer'
    '流式查询取消与改选' = 'desktop::work::queries::streaming::b13_stream_cancel_releases_connection_and_rejects_queued_parts'
    '回退服务缓存隔离' = 'desktop::work::queries::streaming::b13_fallback_cache_does_not_replace_primary_or_leak_partial_text'
    'Google 指定连接测试' = 'desktop::loopback::b10_selected_google_probe_reads_only_its_own_credential_and_sends_one_sample'
    '旧配置与显式入口不转交' = 'desktop::work::queries::combinations::b10_legacy_disabled_and_explicit_modes_never_forward_after_failure'
    '多服务复制授权' = 'desktop::work::upload::b10_ordered_services_do_not_expand_copy_upload_permissions'
    'Google 转交与限流边界' = 'desktop::work::queries::combinations::b12_google_can_forward_to_ai_but_limits_block_even_a_warm_backup'
    '生词本结构迁移回滚' = 'vocabulary::store::tests::b14_migration_rolls_back_schema_version_and_data'
    '生词本去重与坏记录' = 'vocabulary::store::tests::b14_import_preserves_first_per_kind_and_counts_rejections'
    '生词本批量写入回滚' = 'vocabulary::store::tests::b14_storage_error_rolls_back_the_entire_batch'
    '生词本重启与词库隔离' = 'b14_snapshots_survive_dictionary_replacement_and_restart'
    '生词本只读保护' = 'b14_read_only_allows_lookup_but_rejects_writes_and_migration'
    '生词本按需自检' = 'b14_check_command_reports_counts_without_reading_settings_or_printing_content'
    '收藏快照与改选隔离' = 'popup::favorite::tests::b14_reselection_keeps_writes_but_discards_old_feedback'
    '收藏来源与结果限制' = 'popup::favorite::tests::b14_only_complete_local_entries_can_be_saved'
    '生词本筛选、排序与删除' = 'vocabulary::store::tests::b15_literal_search_order_and_refresh_follow_the_same_snapshot'
    '生词本末页刷新' = 'vocabulary::store::tests::b15_deleting_last_page_returns_to_the_previous_page'
    '生词本跨格式交换' = 'b16_csv_and_json_preserve_snapshots_and_only_export_public_fields'
    '生词本坏记录和版本检查' = 'b16_invalid_records_are_counted_and_unreadable_files_are_atomic'
    '生词本文件保护和事务回滚' = 'b16_commands_keep_existing_files_and_roll_back_failed_import'
    '生词本收藏到重建检索' = 'b14_to_b16_collect_reopen_export_clear_restore_and_search'
    '首次引导跳过安装与重启' = 'desktop::welcome::tests::b17_first_run_skip_and_restart_without_registration'
    '升级与损坏配置保护' = 'desktop::welcome::tests::b17_upgrade_and_invalid_profiles_never_trigger_setup'
    '引导安装本地词库' = 'desktop::welcome::tests::b17_install_local_package_and_handle_registration_failure'
    '设置权限边界' = 'b18_exclusion_and_deny_are_distinct_and_invalid_copy_is_never_applied'
    '设置服务顺序授权' = 'b18_engine_order_never_implies_permission_to_forward'
    '设置保存失败保护' = 'settings::tests::b18_failed_credential_check_and_stale_editor_preserve_disk'
    '外观配置兼容' = 'config::appearance::tests::b20_appearance_defaults_round_trip_and_invalid_values_are_rejected'
    '主题配色' = 'theme::tests::b20_fixed_themes_override_system_and_keep_text_readable'
    '快捷键默认值和配置校验' = 'config::hotkeys::tests::b19_unbound_book_and_duplicate_or_invalid_combinations'
    '快捷键冲突保护' = 'desktop::b19_conflict_probes_only_new_shortcuts'
    '登录启动项归属' = 'startup::b19_unknown_startup_values_are_never_owned'
    '托盘菜单' = 'desktop::menu::b19_menu_order_toggle_and_cancel'
    '托盘图标和权限' = 'settings::tests::b19_tray_toggle_preserves_exclusions_and_denials'
    '引导与设置跨重启' = 'desktop::welcome::tests::b17_to_b20_install_upgrade_edit_and_restart_keep_access_boundaries'
    '拖动松手后的弹窗边界' = 'desktop::popup::input::tests::c06_drop_keeps_all_edges_inside_the_destination_work_area'
    '大字号与弹窗最小高度' = 'popup::tests::c06_minimum_height_tracks_wrapped_header_and_large_text'
    '引导安装失败后跳过' = 'desktop::welcome::tests::c07_skip_after_failed_install_keeps_offline_choices_on_restart'
    '设置预览与测试权限' = 'desktop::preferences::tests::c07_preview_separates_resident_queries_from_explicit_probes'
    '托管库改写阻止外发' = 'desktop::work::queries::c09_modified_managed_database_never_submits_a_false_miss'
    '等长损坏与更新恢复' = 'desktop::dictionary_update::tests::c09_same_size_damage_stops_routing_until_a_valid_update'
    '网页限流停止样例' = 'desktop::loopback::c10_web_limit_stops_before_second_public_sample'
    '改选与销毁撤销朗读' = 'popup::speech::tests::c11_selection_change_and_popup_drop_cancel_inflight_speech'
    '正文排版排除提示' = 'popup::tests::c12_body_layout_excludes_prompts_errors_and_cleared_chunks'
    '延迟样例命中核验' = 'desktop::perf::tests::c12_accepts_only_the_expected_dictionary_paths'
    '托管库预开后复核' = 'desktop::dictionary_update::tests::c12_preopen_rechecks_manifest_before_first_lookup'
    '流式回环三片段' = 'desktop::popup_check::stream::c12_loopback_matches_fixture_without_cache'
    '预览到期取消' = 'cancellation_wins_at_deadline_and_old_icon_cannot_consume_next_selection'
    '整段过滤' = 'filter::tests::whole_selection_only'
    '禁用复制不取快照' = 'blocked_paths_do_not_even_snapshot'
    '多格式恢复' = 'restores_every_format_before_returning_text_or_error'
    '编辑器空选区' = 'desktop::work::permissions::c02_unreadable_editor_selection_never_submits_or_reuses_previous_text'
    'PDF 全部矩形' = 'selection::tests::c02_pdf_checks_all_rows_in_either_direction'
    '预览取消不启动读取' = 'selection::tests::c03_cancelled_preview_never_starts_com_even_when_measured'
    '阻塞后改选' = 'desktop::work::tests::c03_reselection_discards_blocked_preview_and_verification_before_hotkey'
    '图标排除和拒绝' = 'desktop::work::permissions::c04_icon_exclusion_and_application_denial_gate_reads_independently'
    '空白与受保护选区' = 'desktop::work::permissions::c04_blank_or_protected_selection_never_queues_lookup_on_either_entry'
    '无效复制不查库' = 'desktop::work::upload::c05_unusable_copy_never_reaches_lookup_or_service_even_with_upload_enabled'
    '候选缺失凭据' = 'desktop::loopback::routing::b12_missing_credentials_skip_only_authorized_candidates'
    '配置诊断标记' = 'invalid_data_never_appears_in_diagnostics'
    '转交与日志标记' = 'desktop::work::queries::streaming::c15_stream_failover_and_restricted_copy_leave_no_private_markers'
    '只读配置保护' = 'settings::tests::b18_read_only_config_and_changed_ai_address_do_not_replace_the_original'
    '锁定清单恢复' = 'desktop::dictionary_update::tests::b04_cancel_download_and_retry_after_a_locked_manifest'
    '生词本写锁重试' = 'b14_lock_conflict_can_be_retried'
    '配置与词库重启' = 'c16_restart_preserves_bad_profiles_and_retries_read_only_manifest'
    '迁移中断与新版保护' = 'c16_interrupted_migration_recovers_on_restart_and_rejects_newer_files'
    '便携目录移动与双模式隔离' = 'c18_portable_and_installed_commands_use_separate_roots_across_moves'
    '异常便携目录禁止回退' = 'c18_invalid_portable_layout_never_falls_back_to_installed_data'
    '便携引导不注册' = 'desktop::welcome::tests::c18_portable_setup_never_registers_and_restart_preserves_settings'
    '便携登录项隔离' = 'startup::tests::c18_portable_login_is_blocked_before_registry_access'
    '实例重复与异常释放' = 'startup::tests::duplicate_and_failed_startup_release_instance_handles'
    '工作区与程序版本一致' = 'c21_version_matches_about_and_never_initializes_a_profile'
    '版本优先级' = 'release::tests::c21_compares_numeric_components_and_precedence'
    '正式渠道过滤' = 'release::tests::c21_rejects_drafts_preview_tags_and_invalid_versions'
    '固定仓库与发布页' = 'release::tests::c21_pins_repository_and_tag_page'
    '匿名更新和正式版本判定' = 'update::tests::c22_anonymous_check_only_offers_a_newer_official_page'
    '异常发布信息和重定向' = 'update::tests::c22_rejects_redirects_errors_and_untrusted_metadata'
    '更新超时与连接取消' = 'update::tests::c22_body_timeout_connection_failure_cancel_and_retry'
    '更新重试丢弃迟到结果' = 'desktop::notice::tests::c22_cancel_retry_and_ignore_late_results'
    '取消与关闭中止更新' = 'desktop::notice::tests::c22_cancel_and_window_drop_abort_pending_requests'
    '手动打开当前发布页' = 'desktop::notice::tests::c22_only_an_explicit_click_opens_the_current_release'
    '双模式检查与词库互不干扰' = 'desktop::notice::tests::dual::c22_updates_and_dictionary_are_independent_in_both_profiles'
    '普通翻译与更新请求隔离' = 'desktop::work::queries::submission::c22_translation_and_update_requests_do_not_trigger_each_other'
    '离线导出项目许可和第三方声明' = 'c23_licenses_are_embedded_and_do_not_initialize_a_profile'
}

# 只核对可自动运行的子集。A14、B22、C13、C14 另由后面的归档脚本复算。
$phase1 = [ordered]@{
    A01 = '配置与子进程','快捷键冲突保护'
    A02 = '预览时序','预览到期取消','预览零请求'
    A03 = '整段过滤','图标复核'
    A04 = '拒绝先于读取','图标排除和拒绝','空白与受保护选区'
    A05 = '图标复核','阻塞后改选'
    A06 = '禁用复制不取快照','无效复制不查库'
    A07 = '复制恢复','复制外发权限','多格式恢复'
    A08 = '凭据隔离','托管库改写阻止外发','回环与冷却'
    A09 = '取消与迟到结果'
    A10 = '模拟调度与回退','回环与冷却'
    A11 = '词典、缓存与弹窗'
    A12 = '词典、缓存与弹窗','取消与迟到结果'
    A13 = '选区与全文复制'
}

$phase2 = [ordered]@{
    B01 = '文本预处理'
    B02 = '候选词典分流','词典分类与原文回退'
    B03 = '精确与原形优先级','结构化词条'
    B04 = '词库升级','词库校验失败保护','下载期间查词'
    B05 = '回环词典取消','回环词典失败回退'
    B06 = '三种结果布局','选区与全文复制','六行双入口联测'
    B07 = '手动发音请求','录音口音与来源','语音独立配置','录音异常响应'
    B08 = '系统语音口音','朗读原文语言','桌面英语口音','桌面音频格式','本机模型语言','本机语音回退'
    B09 = '音频缓存淘汰','连续朗读取消','音频缓存隔离','音频原文字节上限','迟到朗读回复','重开释放音频','迟到录音隔离','音频管道边界'
    B10 = '多服务配置','端点凭据隔离','主动连接测试'
    B11 = '逐字节流式翻译','异常断流','整段流超时'
    B12 = '回退条件与去重','按序转交授权','回退来源与正文'
    B13 = '流式查询取消与改选','AI 译文缓存隔离'
    B14 = '生词本去重与坏记录','生词本批量写入回滚'
    B15 = '生词本筛选、排序与删除','生词本末页刷新'
    B16 = '生词本跨格式交换','生词本收藏到重建检索'
    B17 = '升级与损坏配置保护','引导与设置跨重启'
    B18 = '设置权限边界','设置保存失败保护'
    B19 = '快捷键冲突保护','托盘菜单','托盘图标和权限','登录启动项归属'
    B20 = '外观配置兼容','主题配色'
    B21 = '预览零请求','图标复核','复制恢复','复制外发权限','取消与迟到结果','拒绝先于读取'
}

$phase3 = [ordered]@{
    C01 = '预览零请求','词典、缓存与弹窗'
    C02 = '编辑器空选区','PDF 全部矩形'
    C03 = '预览取消不启动读取','阻塞后改选','图标复核'
    C04 = '图标排除和拒绝','空白与受保护选区'
    C05 = '无效复制不查库','多格式恢复','复制恢复','复制外发权限'
    C06 = '拖动松手后的弹窗边界','大字号与弹窗最小高度','选区与全文复制'
    C07 = '引导安装失败后跳过','设置预览与测试权限','引导与设置跨重启'
    C08 = '快捷键冲突保护','托盘菜单','登录启动项归属'
    C09 = '托管库改写阻止外发','等长损坏与更新恢复','回环词典取消'
    C10 = '网页限流停止样例','主动连接测试','流式查询取消与改选'
    C11 = '改选与销毁撤销朗读','本机语音回退','连续朗读取消'
    C12 = '正文排版排除提示','延迟样例命中核验','托管库预开后复核','流式回环三片段'
    C15 = '转交与日志标记','配置诊断标记','配置检查脱敏','候选缺失凭据','端点凭据隔离','旧配置与显式入口不转交','跨服务转交限制','流式查询取消与改选','多服务复制授权'
    C16 = '迁移中断与新版保护','配置与词库重启','只读配置保护','设置保存失败保护','锁定清单恢复','生词本写锁重试','生词本只读保护','生词本结构迁移回滚','生词本批量写入回滚','生词本跨格式交换','生词本收藏到重建检索','生词本坏记录和版本检查'
    C18 = '便携目录移动与双模式隔离','异常便携目录禁止回退','便携引导不注册','便携登录项隔离','登录启动项归属','实例重复与异常释放'
    C21 = '工作区与程序版本一致','版本优先级','正式渠道过滤','固定仓库与发布页'
    C22 = '匿名更新和正式版本判定','异常发布信息和重定向','更新超时与连接取消','更新重试丢弃迟到结果','取消与关闭中止更新','手动打开当前发布页','双模式检查与词库互不干扰','普通翻译与更新请求隔离'
    C23 = '离线导出项目许可和第三方声明'
}

function Assert-GloselCases($Cases, $Prefix, [int[]]$Numbers, $Passed) {
    $expected = $Numbers | ForEach-Object { '{0}{1:D2}' -f $Prefix, $_ }
    if (($Cases.Keys -join ',') -cne ($expected -join ',')) { throw "$Prefix 系列代表用例编号缺失或乱序" }
    foreach ($id in $Cases.Keys) {
        $groups = @($Cases[$id])
        if (!$groups.Count) { throw "$id 没有配置离线用例" }
        foreach ($group in $groups) {
            if (!$required.Contains($group) -or $Passed -cnotcontains $required[$group]) {
                throw "$id 缺少通过记录，请检查 $group"
            }
        }
        Write-Output "$id 离线代表用例通过　$($groups -join '、')"
    }
}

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
    foreach ($group in $required.Keys) {
        if ($passed -cnotcontains $required[$group]) {
            throw "缺少通过记录，$group 需核对 $($required[$group])"
        }
    }
    Assert-GloselCases $phase1 A (1..13) $passed
    Assert-GloselCases $phase2 B (1..21) $passed
    Assert-GloselCases $phase3 C (1..12 + 15,16,18,21,22,23) $passed
    Write-Output "工作区通过 $($passed.Count) 项，覆盖全部 $($required.Count) 组代表用例。"
    & "$PSScriptRoot/check-phase0.ps1"
    & "$PSScriptRoot/check-mvp.ps1"
    & "$PSScriptRoot/check-phase3.ps1"
    # 只复算固定样本，不启动桌面，不以资源达标作为离线检查的通过条件。
    $samples = Join-Path $PSScriptRoot '../docs/archive/phase-2/phase-2-resources.csv'
    $groups = @(& "$PSScriptRoot/summarize-measure.ps1" -Path $samples -Phase2)
    $focus = Join-Path $PSScriptRoot '../docs/archive/phase-2/phase-2-focus-resources.csv'
    $focusRows = @(Import-Csv -LiteralPath $focus)
    if (!($focusRows | Where-Object { $_.Stage -eq 'speech' -and $_.SpeechWorkers -eq '1' }) -or
        ($focusRows | Where-Object { $_.Stage -ne 'speech' -and $_.SpeechWorkers -ne '0' })) {
        throw '图标复核后的同版回归中，语音子进程与播放阶段不符'
    }
    $groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $focus -Phase2 | ForEach-Object {
        $_.Stage = "focus/$($_.Stage)"
        $_
    })
    $speech = Join-Path $PSScriptRoot '../docs/archive/phase-2/phase-2-speech-resources.csv'
    $silent = Join-Path $PSScriptRoot '../docs/archive/phase-2/phase-2-silent-resources.csv'
    $withVoice = @(Import-Csv -LiteralPath $speech)
    $withoutVoice = @(Import-Csv -LiteralPath $silent)
    if (!($withVoice | Where-Object { $_.Stage -eq 'speech' -and $_.SpeechWorkers -eq '1' }) -or
        ($withoutVoice | Where-Object SpeechWorkers -ne '0')) { throw '语音进程采样与对照组不符' }
    $groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $speech -Phase2 -Phase2Stage stream_idle,speech_idle,cancel_idle -LongTextStage cancel_idle)
    $groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $silent -Phase2 -Phase2Stage short_idle,long_idle -LongTextStage long_idle)
    $reuse = Join-Path $PSScriptRoot '../docs/archive/phase-2/phase-2-retention-default.csv'
    $release = Join-Path $PSScriptRoot '../docs/archive/phase-2/phase-2-retention-release.csv'
    $groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $reuse -Phase2 -Phase2Stage short_idle,read_idle,repeat_idle,select_idle,restore_idle -LongTextStage read_idle,repeat_idle,select_idle,restore_idle)
    $groups += @(& "$PSScriptRoot/summarize-measure.ps1" -Path $release -Phase2 -Phase2Stage short_idle,hidden_idle,released_idle -LongTextStage hidden_idle,released_idle)
    foreach ($group in $groups) {
        $status = if ($group.IdleWithinLimit) { '达标' } else { '超限' }
        Write-Output "B22 归档 $($group.Stage)，有效样本 $($group.Samples)，平均专用工作集 $($group.MeanPrivateMB) MB，上限 $($group.IdleLimitMB) MB（$status），整机 CPU $($group.MachineCpuPercent)%"
    }
} finally {
    $env:CARGO_NET_OFFLINE = $offline
    Pop-Location
}
