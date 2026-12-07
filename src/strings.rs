#![cfg_attr(not(feature = "gui"), allow(dead_code))]

pub const APP_NAME: &str = "Photo Sort City";

// Action names are part of the command-line output contract.
pub const ACTION_ARCHIVE: &str = "归档";
pub const ACTION_DUPLICATE: &str = "重复";
pub const ACTION_CONFLICT: &str = "重名冲突";
pub const ACTION_SKIP: &str = "跳过";
pub const ACTION_RECYCLE: &str = "清理";
pub const ACTION_RENAME: &str = "改名";

// GUI labels.
pub const GUI_SOURCE_DIRECTORY: &str = "源目录";
pub const GUI_TARGET_DIRECTORY: &str = "目标目录";
pub const GUI_PICK: &str = "选择…";
pub const GUI_SETTINGS: &str = "设置";
pub const GUI_SPONSOR: &str = "赞助";
pub const GUI_SETTINGS_NEXT_ROUND: &str =
    "设置界面将在下一轮实现；当前可使用命令行参数和配置文件。";
pub const GUI_GEOCODING_OFFLINE: &str = "地理编码：离线模式";
pub const GUI_GEOCODING_ONLINE: &str = "地理编码：可联网";
pub const GUI_PROXY: &str = "代理";
pub const GUI_MODE_ARCHIVE: &str = "归档";
pub const GUI_MODE_DEDUP: &str = "去重清理";
pub const GUI_MODE_DTPREP: &str = "ProRAW 预处理";
pub const GUI_OPTION_COPY: &str = "复制模式";
pub const GUI_OPTION_INFER_CITY: &str = "城市反推";
pub const GUI_OPTION_MTIME: &str = "无拍摄时间用修改时间";
pub const GUI_OPTION_OFFLINE: &str = "离线模式";
pub const GUI_OPTION_SIDECARS: &str = "sidecar 随迁";
pub const GUI_DTPREP_NEXT_ROUND: &str =
    "ProRAW 预处理页签将在下一轮接入执行器；本轮不会执行任何操作。";
pub const GUI_DONE: &str = "执行完成";
#[cfg(not(feature = "gui"))]
pub const GUI_NOT_COMPILED: &str = "GUI 未编译；请使用命令行模式。";
pub const GUI_HEADLESS: &str = "--gui 需要在交互式终端中运行；无参数启动仍会打开 GUI。";
pub const MISSING_CJK_FONT: &str = "未找到中文字体";

// CLI labels and errors.
pub const CLI_HELP: &str = "用法:\n  photo_sort_city <源> <目标> [选项]\n  photo_sort_city dedup <根目录> [--dry-run] [--offline]\n  photo_sort_city dt-prep <根目录> [--dt-prep-mode replace|dt_ready]\n  photo_sort_city meta-dump <目录>\n  photo_sort_city --gui\n  photo_sort_city --version";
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

pub fn cli_error(error: &dyn std::fmt::Display) -> String {
    format!("错误：{error}")
}

pub fn cli_parameter_error(error: &dyn std::fmt::Display) -> String {
    format!("参数错误：{error}")
}

pub fn cli_unknown_option(option: &str) -> String {
    format!("未知选项：{option}")
}

pub fn cli_dtprep_result(processed: usize, skipped: usize, failed: usize) -> String {
    format!("转换 {processed} 项，跳过 {skipped} 项，失败 {failed} 项")
}

pub fn gui_plan_summary(total: usize, skipped: usize, inferred: usize) -> String {
    format!("计划 {total} 项，跳过 {skipped}，城市反推 {inferred}")
}

pub fn gui_execute_with_count(label: &str, count: usize) -> String {
    format!("{label}（{count} 项）")
}

pub fn gui_done_with_failures(failures: usize) -> String {
    format!("执行完成，{failures} 项失败")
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
pub const RUN_STARTED: &str = "运行开始，共";
pub const RUN_CANCELLED: &str = "已取消；已完成文件保留，未处理文件不再动";
pub const RUN_FINISHED: &str = "运行完成：完成";
pub const RUN_FAILED_COUNT: &str = "失败";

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
