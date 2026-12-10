#![cfg_attr(not(feature = "gui"), allow(dead_code))]

pub const APP_NAME: &str = "Photo Sort City";

// Action names are part of the command-line output contract.
pub const ACTION_ARCHIVE: &str = "归档";
pub const ACTION_DUPLICATE: &str = "重复";
pub const ACTION_CONFLICT: &str = "重名冲突";
pub const ACTION_SKIP: &str = "跳过";
pub const ACTION_RECYCLE: &str = "清理";
pub const ACTION_RENAME: &str = "改名";
pub const SKIP_HASH_FAILED: &str = "读取/哈希失败";
pub const SKIP_NO_TIME: &str = "无拍摄时间";

// GUI labels.
pub const GUI_SOURCE_DIRECTORY: &str = "源目录";
pub const GUI_DIRECTORY: &str = "目录";
pub const GUI_TARGET_DIRECTORY: &str = "目标目录";
pub const GUI_PICK: &str = "选择…";
pub const GUI_SETTINGS: &str = "设置";
pub const GUI_MODE_ARCHIVE: &str = "归档";
pub const GUI_MODE_DEDUP: &str = "去重清理";
pub const GUI_MODE_DTPREP: &str = "ProRAW 预处理";
pub const GUI_MODE_CARD_EXPANDED_INDICATOR: &str = "▾";
pub const GUI_MODE_CARD_COLLAPSED_INDICATOR: &str = "▸";
pub const GUI_OPTION_COPY: &str = "复制模式";
pub const GUI_OPTION_INFER_CITY: &str = "城市反推";
pub const GUI_OPTION_INFER_HOURS: &str = "小时";
pub const GUI_OPTION_MTIME: &str = "无拍摄时间用修改时间";
pub const GUI_OPTION_OFFLINE: &str = "离线模式";
pub const GUI_OPTION_SIDECARS: &str = "sidecar 随迁";
pub const GUI_DONE: &str = "执行完成";
#[cfg(not(feature = "gui"))]
pub const GUI_NOT_COMPILED: &str = "GUI 未编译；请使用命令行模式。";
pub const GUI_HEADLESS: &str = "--gui 需要在交互式终端中运行；无参数启动仍会打开 GUI。";
pub const MISSING_CJK_FONT: &str = "未找到中文字体";

// CLI labels and errors.
pub const CLI_HELP: &str = "用法:\n  photo_sort_city <源> <目标> [选项]\n  photo_sort_city dedup <根目录> [--dry-run] [--offline]\n  photo_sort_city dt-prep <根目录> [--dt-prep-mode replace|dt_ready]\n  photo_sort_city meta-dump <目录>\n  photo_sort_city --gui\n  photo_sort_city --version\n\n选项:\n  --copy 启用复制（默认移动）";
pub const CLI_MISSING_COMMAND: &str = "缺少命令";
pub const CLI_ARCHIVE_PATHS: &str = "归档模式需要源目录和目标目录";
pub const CLI_ONE_DIRECTORY: &str = "需要且只允许一个目录";
pub const CLI_DIRECTORY_NOT_FOUND: &str = "目录不存在";
pub const CLI_MISSING_DTPREP_MODE: &str = "缺少去向";
pub const CLI_INVALID_DTPREP_MODE: &str = "无效的 ProRAW 预处理去向";
pub const CLI_MISSING_CONVERTER: &str = "缺少转换器路径";
pub const CLI_INVALID_PROXY_MODE: &str = "无效代理模式";
pub const CLI_MISSING_PROXY_MODE: &str = "缺少代理模式";
pub const CLI_MISSING_PROXY_URL: &str = "缺少代理地址";
pub const PLAN_PATH_OUTSIDE_ROOT: &str = "源路径不在清理根目录内";
pub const DTPREP_CONVERTER_NOT_FOUND: &str = "Adobe DNG Converter 路径不存在";
pub const INVALID_PROXY_ADDRESS: &str = "无效代理地址（需要 http、https、socks5 或 socks5h）";

pub fn cli_error(error: &dyn std::fmt::Display) -> String {
    format!("错误：{error}")
}

pub fn cli_parameter_error(error: &dyn std::fmt::Display) -> String {
    format!("参数错误：{error}")
}

pub fn cli_unknown_option(option: &str) -> String {
    format!("未知选项：{option}")
}

pub fn cli_option_not_supported(option: &str, command: &str) -> String {
    format!("选项 {option} 不支持 {command} 命令")
}

pub fn cli_failure(message: &str) -> String {
    format!("失败：{message}")
}

pub fn cli_path_label(label: &'static str, path: &std::path::Path) -> String {
    format!("{label}：{}", path.display())
}

pub fn cli_dtprep_result(processed: usize, skipped: usize, failed: usize) -> String {
    format!("转换 {processed} 项，跳过 {skipped} 项，失败 {failed} 项")
}

pub fn cli_plan_summary(
    total: usize,
    skipped: usize,
    inferred: usize,
    copy: bool,
    hash_failed: usize,
    no_time: usize,
) -> String {
    format!(
        "计划 {total} 项，{}，跳过 {skipped}（{SKIP_HASH_FAILED} {hash_failed}，{SKIP_NO_TIME} {no_time}），城市反推 {inferred}",
        if copy { "复制" } else { "移动" }
    )
}

pub fn gui_execute_with_count(label: &str, count: usize) -> String {
    format!("{label}（{count} 项）")
}

pub fn gui_start_failed(error: &dyn std::fmt::Display) -> String {
    format!("GUI 启动失败：{error}")
}
pub const CLI_CONFIG_CORRUPT: &str = "配置文件损坏，已使用默认设置。";

// Planning and execution messages.
pub const PLAN_INVALID_PATH: &str = "无效路径";
pub const PLAN_TOO_MANY_NAME_CONFLICTS: &str = "目标名称冲突次数过多，拒绝继续生成名字";
pub const EXEC_MISSING_PARENT: &str = "目标缺少父目录";
pub const EXEC_TARGET_EXISTS: &str = "目标已存在，拒绝覆盖";
pub const EXEC_INVALID_SIDECAR: &str = "sidecar 文件名与照片文件名不匹配";
pub const EXEC_SIDECAR_FAILED: &str = "sidecar 随迁失败";
pub const MANIFEST_WRITE_FAILED: &str = "运行清单写入失败";
pub const RUN_STARTED: &str = "运行开始，共";
pub const RUN_CANCELLED: &str = "已取消；已完成文件保留，未处理文件不再动";
pub const RUN_FINISHED: &str = "运行完成：完成";
pub const RUN_FAILED_COUNT: &str = "失败";
pub const RUN_LOG: &str = "运行日志";
pub const RUN_MANIFEST: &str = "运行清单";

// ProRAW preprocessing.
pub const DTPREP_CONVERTER_FAILED: &str = "Adobe DNG Converter 转换失败";
pub const DTPREP_CONVERTER_NO_OUTPUT: &str = "转换器没有生成输出文件";
pub const DTPREP_OUTPUT_PARENT_MISSING: &str = "输出缺少父目录";
pub const DTPREP_BACKUP_PARENT_MISSING: &str = "备份缺少父目录";
pub const DTPREP_RESTORE_FAILED: &str = "转换失败且原件恢复失败，请立即检查备份";
pub const DTPREP_PROCESSED: &str = "ProRAW 已处理";
pub const DTPREP_FAILED: &str = "ProRAW 处理失败";

// Metadata parser safety messages.
pub const META_BAD_QUICKTIME_BOX: &str = "QuickTime atom 结构无效";
pub const META_QUICKTIME_BOX_TOO_LARGE: &str = "QuickTime metadata atom 过大";

// Configuration messages.
pub const CONFIG_DIR_UNAVAILABLE: &str = "无法确定配置目录";

// Proxy labels.
pub const PROXY_DIRECT: &str = "直连";
pub const PROXY_SYSTEM: &str = "跟随系统";
pub const PROXY_CUSTOM: &str = "自定义";

pub const SCAN_AND_PLAN: &str = "扫描并生成计划";
pub const EXECUTE: &str = "执行";
pub const CANCEL: &str = "取消";

// GUI state and dialogs.
pub const GUI_IDLE_STATUS: &str = "就绪";
pub const GUI_SCANNING_STATUS: &str = "扫描中…";
pub const GUI_PLAN_READY_STATUS: &str = "计划就绪";
pub const GUI_CONFIRM_STATUS: &str = "等待确认";
pub const GUI_EXECUTING_STATUS: &str = "执行中…";
pub const GUI_CANCELLED_STATUS: &str = "已取消；已完成文件保留，未处理文件不再动";
pub const GUI_FAILED_STATUS: &str = "执行失败";
pub const GUI_CANCELLED_TITLE: &str = "已取消";
pub const GUI_SOURCE_REQUIRED: &str = "请先选择源目录";
pub const GUI_TARGET_REQUIRED: &str = "请先选择目标目录";
pub const GUI_SCAN_DISABLED_HINT: &str = "请先选择源目录和目标目录";
pub const GUI_DROP_SOURCE: &str = "拖入源文件夹，或点击「选择…」";
pub const GUI_DROP_TARGET: &str = "拖入目标文件夹，或点击「选择…」";
pub const GUI_DROP_ACTIVE: &str = "放开以使用此文件夹";
pub const GUI_OPTION_DTPREP_AFTER_ARCHIVE: &str = "归档后做 ProRAW 预处理";
pub const GUI_OPTION_DTPREP_MODE: &str = "ProRAW 去向";
pub const GUI_OPTION_CONVERTER: &str = "Adobe DNG Converter 路径";
pub const GUI_FORCED_COPY: &str = "源在 Photos 资料库内或只读，已强制复制";
pub const GUI_SUMMARY_ARCHIVE: &str = "归档";
pub const GUI_SUMMARY_DUPLICATE: &str = "重复";
pub const GUI_SUMMARY_CONFLICT: &str = "重名冲突";
pub const GUI_SUMMARY_SKIP: &str = "跳过";
pub const GUI_SUMMARY_INFERRED: &str = "城市反推";
pub const GUI_GROUP_YEAR: &str = "年";
pub const GUI_GROUP_CITY: &str = "城市";
pub const GUI_FILTER_ALL: &str = "全部动作";
pub const GUI_SEARCH: &str = "搜索";
pub const GUI_EXPORT_CSV: &str = "导出 CSV";
pub const GUI_SOURCE_COLUMN: &str = "来源";
pub const GUI_TARGET_COLUMN: &str = "目标";
pub const GUI_ACTION_COLUMN: &str = "动作";
pub const GUI_CONFIRM_TITLE: &str = "确认执行";
pub const GUI_CONFIRM_MOVE: &str = "将移动文件";
pub const GUI_CONFIRM_COPY: &str = "将复制文件";
pub const GUI_CONFIRM_COUNT_PREFIX: &str = "涉及文件";
pub const GUI_DUPLICATES_TO: &str = "重复项将进入";
pub const GUI_CONFIRM_NESTED_WARNING: &str = "目标目录与源目录相同，或位于源目录内。";
pub const GUI_CONFIRM_YES: &str = "确认执行";
pub const GUI_CONFIRM_NO: &str = "取消";
pub const GUI_CURRENT_FILE: &str = "当前文件";
pub const GUI_COMPLETED: &str = "已完成";
pub const GUI_RESULT_FAILED: &str = "失败";
pub const GUI_OPEN_TARGET: &str = "打开目标目录";
pub const GUI_OPEN_LOGS: &str = "打开日志目录";
pub const GUI_AMAP_KEY: &str = "高德 key";
pub const GUI_TIANDITU_KEY: &str = "天地图 key";
pub const GUI_PROXY_MODE: &str = "代理模式";
pub const GUI_PROXY_CUSTOM_URL: &str = "自定义代理地址";
pub const GUI_DOMESTIC_OVERRIDE: &str = "国内服务覆盖";
pub const GUI_NOMINATIM_OVERRIDE: &str = "Nominatim 覆盖";
pub const GUI_PROXY_INHERIT: &str = "跟随全局";
pub const GUI_PROXY_FORCED_DIRECT: &str = "强制直连";
pub const GUI_PROXY_FORCED_PROXY: &str = "强制代理";
pub const GUI_PROXY_AUTO_FAILOVER: &str = "线路故障自动切换";
pub const GUI_TEST_CONNECTION: &str = "测试连接";
pub const GUI_CONNECTION_OK: &str = "成功";
pub const GUI_CONNECTION_MISSING_KEY: &str = "无 key";
pub const GUI_CONNECTION_FAILED: &str = "失败";
pub const GUI_TESTING_CONNECTION: &str = "测试中…";
pub const GUI_CLOSE: &str = "关闭";
pub const GUI_SAVE: &str = "保存";
pub const GUI_ABOUT: &str = "关于";
pub const GUI_LICENSE: &str = "许可证：MIT";
pub const GUI_WORKSPACE_GROUP: &str = "工作区";
pub const GUI_SETTINGS_GROUP: &str = "设置";
pub const GUI_PLAN_GROUP: &str = "计划";
pub const GUI_PLAN_EMPTY: &str = "扫描后会在这里显示计划。";
pub const GUI_ABOUT_INTRO: &str =
    "Photo Sort City 是一款本地照片整理工具，在生成计划并确认后才移动文件。";
pub const GUI_ABOUT_FEATURES: &str = "功能：归档 / 去重清理 / ProRAW 预处理 / 命令行";
pub const GUI_ABOUT_DEVELOPER: &str =
    "开发者：lumfrank / lf1707。开发缘起：把多年积累的照片按地点整理清楚，同时不删除任何原件。";
pub const GUI_SPONSOR_GITHUB: &str = "GitHub Sponsors";
pub const GUI_SPONSOR_PAYPAL: &str = "PayPal";
pub const GUI_SPONSOR_WECHAT: &str = "微信收款码";
pub const GUI_SPONSOR_ALIPAY: &str = "支付宝收款码";
pub const GUI_SPONSOR_WECHAT_LABEL: &str = "微信支付";
pub const GUI_SPONSOR_ALIPAY_LABEL: &str = "支付宝";
pub const GUI_SPONSOR_SHOW_WECHAT: &str = "显示微信收款码";
pub const GUI_SPONSOR_SHOW_ALIPAY: &str = "显示支付宝收款码";
pub const GUI_SPONSOR_INTRO: &str = "如果这个工具帮你节省了整理照片的时间，欢迎赞助开发。";
pub const GUI_SPONSOR_QR_HINT: &str = "点击收款码可放大";
pub const GUI_SPONSOR_QR_ZOOM_HINT: &str = "点击图片关闭";
pub const GUI_GEO_AMAP: &str = "高德";
pub const GUI_GEO_TIANDITU: &str = "天地图";
pub const GUI_GEO_NOMINATIM: &str = "Nominatim";
pub const GUI_GEO_AVAILABLE: &str = "有 key";
pub const GUI_GEO_NO_KEY: &str = "无 key";
pub const GUI_GEO_OFFLINE: &str = "离线";

pub fn gui_progress(completed: usize, total: usize) -> String {
    format!("{completed}/{total}")
}

pub fn gui_confirm_message(move_mode: bool, count: usize, duplicates: &std::path::Path) -> String {
    format!(
        "{}；{GUI_CONFIRM_COUNT_PREFIX} {count} 项；{GUI_DUPLICATES_TO} {}。",
        if move_mode {
            GUI_CONFIRM_MOVE
        } else {
            GUI_CONFIRM_COPY
        },
        duplicates.display()
    )
}

pub fn gui_summary_card(label: &'static str, count: usize) -> String {
    format!("{label} {count}")
}

pub fn gui_group_count(year: &str, city: &str, count: usize) -> String {
    format!("{GUI_GROUP_YEAR} {year} / {GUI_GROUP_CITY} {city}: {count}")
}

pub fn gui_provider_status(provider: &'static str, status: &'static str) -> String {
    format!("{provider}: {status}")
}

pub fn gui_test_result(provider: &'static str, status: &'static str) -> String {
    format!("{provider}: {status}")
}

pub fn gui_execute_finished(completed: usize, failed: usize, cancelled: bool) -> String {
    if cancelled {
        format!("已取消；{GUI_COMPLETED} {completed}，{GUI_RESULT_FAILED} {failed}")
    } else {
        format!("{GUI_DONE}；{GUI_COMPLETED} {completed}，{GUI_RESULT_FAILED} {failed}")
    }
}

pub fn gui_dt_preview(count: usize) -> String {
    format!("ProRAW 计划：{count} 项")
}

pub fn gui_config_saved(path: &std::path::Path) -> String {
    format!("设置已保存：{}", path.display())
}
