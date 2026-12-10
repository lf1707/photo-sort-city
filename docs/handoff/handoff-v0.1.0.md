# handoff — photo-sort-city v0.1.0

日期：2026-12-10
状态：**第 28 轮 G40 层叠书签头激活置顶与邻名避让完成；本机验收全绿，改动保留在 dev 工作区待 Claude 提交**
基线：`dev` HEAD `8edd03e`

## 已实现并验证

以下命令在本机 macOS arm64 / rustc 1.100.1 实际运行并看到结果：

| 命令 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | PASS（第 28 轮后复跑） |
| `cargo clippy --offline --all-targets --all-features -- -D warnings` | PASS（第 28 轮后复跑） |
| `cargo clippy --offline --all-targets --no-default-features -- -D warnings` | PASS（第 28 轮后复跑） |
| `cargo test --offline --all-features` | PASS，101 tests / 0 failed / 0 ignored |
| `cargo test --offline --no-default-features` | PASS，68 tests / 0 failed / 0 ignored |
| `cargo build --release --offline` | PASS（第 28 轮后复跑） |
| `HOME=$(mktemp -d) scripts/review/behavior_probe.sh target/release/photo_sort_city` | PASS（第 28 轮后复跑），21 passed / 0 failed |
| `git diff --check` | PASS（第 28 轮后复跑） |

`meta.rs` 的解析逻辑本轮未改动；真实归档库和在线对拍脚本需要 Claude 复跑，Codex 未触碰任何真实照片库。

### GUI 逐条状态

| # | 状态 | 说明与验证边界 |
|---|---|---|
| 1 | 代码已实现，单元验证；桌面验收待 Claude | 归档页有源/目标两个 drop zone，后两种模式只有根目录一个；读取 egui `hovered_files` / `dropped_files`，悬停高亮，只接受文件夹；`rfd::pick_folder` 在后台线程，GUI 用非阻塞 receiver 轮询。 |
| 2 | 已实现 | 归档页调用 `pipeline::build_archive`；去重页调用 `pipeline::build_dedup`；ProRAW 页扫描用 `dtprep::candidates`，确认后调用 `dtprep::prepare`，没有经过去重计划。 |
| 3 | 已实现 | 复制默认开启并持久化；城市反推 / mtime / sidecar / 离线 / 归档后 ProRAW / 去向 / Converter 路径可见。`.photoslibrary` 或只读源强制复制，pipeline 层同样强制，checkbox 禁用并提示。 |
| 4 | 已实现；真实联网按钮结果待 Claude 桌面验收 | 高德 / 天地图 key 用 password 输入；全局代理模式、自定义地址、国内 / Nominatim 覆盖、自动切换可见；测试连接在后台线程分别调用三家；保存走 `config::save_settings`，Unix 权限设为 0600，并有权限测试。 |
| 5 | 已实现 | 状态条分别显示三家可用性 / 无 key / 离线；代理显示 `resolve_route` 的实际路由，不写死；右侧有设置、赞助、关于。 |
| 6 | 已实现 | 汇总卡片、按年 / 城市计数、全部行动明细、动作筛选、大小写不敏感搜索、UTF-8 BOM CSV 导出。CSV 写入在后台线程；没有前 500 条截断。 |
| 7 | 已实现 | 归档 / 清理 / ProRAW 都先确认；确认文案包含移动或复制、项数和重复项去向；原地 / 嵌套目标有额外提示；确认后才启动 worker。 |
| 8 | 已实现；真实窗口交互待 Claude | 执行传入共享 `AtomicBool`，执行器在文件之间检查；进度、当前文件、日志、失败列表、结果统计、打开目标 / 日志目录都在执行窗口；取消后的文案明确说明已完成保留、未处理不动。 |
| 9 | 已实现 | 扫描、哈希 / 元数据 / 地理编码由 pipeline worker，执行、文件夹选择、测试连接、CSV 导出都在后台线程；UI 只非阻塞轮询。 |
| 10 | 已实现 | 启动读取配置；目录、模式、选项在扫描/保存/退出时写入；`save_settings` 已接入。 |
| 11 | 已实现；实际字体渲染待 Claude | macOS 候补包含 `/System/Library/AssetsV2/com_apple_MobileAsset_Font8/*/AssetData/PingFang.ttc`；找不到 CJK 字体显示明确提示；主题跟随系统。 |
| 12 | 已实现；G22 后含 logo 头部，G23 后文字显式配色 | 关于窗口顶部显示 logo、大字加粗程序名和 `v` 版本；下方继续显示 `APP_VERSION` / Cargo 版本、GitHub Sponsors 链接和 MIT。 |

GUI 状态机是纯枚举转换（空闲 / 扫描中 / 计划就绪 / 确认 / 执行中 / 完成 / 已取消 / 失败），有单元测试；CSV、筛选、分组、嵌套目标判断也有单元测试。本沙盒没有打开窗口，未做视觉 / 操作验收。

## 第 5 轮 GUI 处理状态

| # | 状态 | 修法与验证边界 |
|---|---|---|
| G7 | 已实现并单元验证；并排 / 窄窗口视觉复验待 Claude | 归档模式在 `CentralPanel` 可用宽度 >= 700px 时用 `egui::Ui::columns(2, ...)` 同行渲染；左列固定源目录，右列固定目标目录，各自保留「选择…」、路径输入、拖入提示和悬停高亮。可用宽度低于阈值时按原来的上下顺序回落；去重 / ProRAW 仍是单一目录框。drop zone 宽度改为跟随所在容器，不再固定 420px。`directories_side_by_side` 有阈值单元测试。 |
| G8 | 已实现并单元验证；真实桌面勾选 → 扫描计划 → settings.json 复验待 Claude | 新增 `UiArchiveOptions` 作为 GUI 扫描 / 执行 / dt-prep 选项的唯一状态源。启动时由加载并应用 shell key 后的 `Settings.archive` 初始化；copy、infer_city、use_mtime、offline、sidecars、dt_prep、dt_mode、converter 控件全部绑定它。扫描前 `apply_to(&mut Settings.archive)` 持久化，再由 `built_archive_options(&UiArchiveOptions, source)` 构建 `plan::ArchiveOptions`；执行和归档后 dt-prep 也读取同一结构。单元测试覆盖初始值等于加载的 `ArchiveSettings`，以及 copy / infer_city / use_mtime / sidecars / dt_prep 切换后构建结果与待持久化结构同步。 |

移除了 App 里分散的 `copy` / `infer_city` / `use_mtime` / `offline` / `sidecars` 布尔字段；不存在第二条 UI 选项写入路径。

## 第 6 轮 CI 修复状态

| # | 状态 | 修法与验证边界 |
|---|---|---|
| serde_json audit | 已实现并本机验证 | `cargo update -p serde_json` 把 Cargo.lock 从 `1.0.156` 升到 `1.0.157`。本机 `cargo-audit audit` 扫描 483 个依赖：security vulnerabilities 为 0；只剩 4 个 allowed warnings（chrono 与 zbus 系列 unmaintained）。RUSTSEC-2026-0650 / RUSTSEC-2026-0649 不再出现。 |
| Windows readonly 测试 | 已实现并单元验证；Windows 真机验证依赖 CI | `pipeline::build_archive` 现在把两件事分开：`source_is_read_only` 只做文件系统探测，新的 `archive_copies` 只做「复制选项 / 探测结果 → 是否强制复制」决策。决策输入是 `Option<bool>`：`Some(false)` 可写、`Some(true)` 只读、`None` 探测失败或语义未知；`archive_copy_decision_covers_probe_results` 覆盖这三类输入以及显式 `--copy`。只有 `Some(true)` 或 `--copy` 强制复制，`None` 按可写处理。原来的目录权限效果测试改名 `readonly_unix_source_forces_copy_in_archive_plan` 并加 `#[cfg(unix)]`，避免把 Unix mode 位语义硬套到 Windows。 |

Windows 的真机行为没有在本机验证；这次改动在代码层面的保证是：决策逻辑不接触文件系统，可在所有平台运行同一组注入测试；文件系统语义测试只编译和运行在 Unix。Windows CI 会实际编译并运行去掉 Unix 效果测试后的套件。Windows 常规目录不使用 Unix 目录写位，当前探测不能把它识别为只读，因此不强制复制；用户需要显式 `--copy`。

## 第 7 轮界面美化状态（G9–G14）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G9 | 已实现；PNG 生成与缩图验证 | 新增 `assets/generate_icon.py`，用纯 Python 像素数学生成 1024×1024 RGBA PNG：深蓝渐变圆角方形、白色照片圆角框、浅蓝天空、黄色太阳和深蓝城市天际线；`assets/generate_icons.sh` 生成 `assets/icons/icon_16x16.png`、32、128、256、512。已用 `file` 确认尺寸，并查看 1024/16 两级图。GUI 启动时嵌入 256px viewport icon。macOS `.app` 仍由 `scripts/release_package.sh` 的 `make_icns` 从 PNG 生成；本沙盒直接执行打包脚本时 `iconutil` 对多组标准文件持续返回 `Invalid Iconset`（包含现有 RGB 占位图也会失败，已超过三次尝试），因此新增 PNG → `.app` 的 icns 结果必须由 Claude 在桌面/CI 复验。 |
| G10 | 第 7 轮实现；第 11 轮机制替换、第 12 轮启动加载修复，真实码图显示需 Claude 桌面验收 | 赞助渠道保留在 `src/sponsor.rs`，GitHub Sponsors 后新增 PayPal；第 11 轮删除配置目录 `sponsors/` 机制，改为 `include_bytes!` 内嵌两张真实码图。详见下方第 11、12 轮状态。 |
| G11 | 已实现；真实视觉验收待 Claude | 归档 / 去重清理 / ProRAW 预处理改为自绘 tab 头，选中态使用主题 selection 填充和描边；内容包在深色带标题圆角 Frame，计划区单独分组。切换仍先改 `Mode` 再调用 `switch_mode`，继续由第 4 轮 `ModeSwitched` 状态机拒绝扫描/执行中的切换并回滚，同时清空计划、确认、进度和消息。 |
| G12 | 已实现；真实布局验收待 Claude | 归档选项改为两列：复制/城市反推+小时数、mtime/离线、sidecar/归档后 ProRAW；第四行占满宽度显示 ProRAW 去向和 Converter 路径。城市反推小时数用 `DragValue`，只在城市反推开启时可编辑。ProRAW 页签的去向和 Converter 路径也用两列。去重页没有本页专属选项，显示就绪说明。 |
| G13 | 已实现；真实布局验收待 Claude | CentralPanel 顺序为顶栏 → 「扫描并生成计划」按钮区 → tab 头 → 分组框内目录、选项和计划区 → 底部右对齐执行/取消。按钮忙态仍由状态机控制。 |
| G14 | 已实现；真实对话框布局和图片缩放需 Claude | About 保留版本号，依次显示程序简介、四项功能、开发者 lumfrank / lf1707 和开发缘起、MIT，以及 G10 赞助区（链接+内嵌码图入口）。 |

主题改为固定深色底和蓝色 selection；GUI-only `image` 依赖用于读取赞助码图和嵌入窗口 icon。第 11 轮后码图不再读用户配置目录。模式切换状态机测试继续覆盖运行中拒绝切换。`scripts/review/`、`docs/reviews/` 和 `src/meta.rs` 未改。

## 第 11 轮内嵌赞助码状态

按用户裁决，第 7 轮「配置目录 `sponsors/`」机制整体移除。`src/gui/app.rs` 用 `include_bytes!` 编译期内嵌 `assets/sponsor/wechat.png` / `assets/sponsor/alipay.png`，启动时从内存解码成 texture；`sponsor_qr_images_are_embedded_pngs` 覆盖 PNG magic 和两张图映射。About 赞助区保留 GitHub Sponsors / PayPal 链接按钮，新增「显示微信收款码」「显示支付宝收款码」缩略按钮；放大弹层的标注为「微信支付」/「支付宝」，中文标注和入口文案都在 `src/strings.rs`。点击入口弹出独立 egui 窗口并按源图长宽比缩放，最大显示 420×520，`sponsor_zoom_size_stays_inside_max_view` 覆盖竖图 / 横图 / 异常分辨率；点击整图或窗口 × 关闭。README 改为说明程序内 About 扫码赞助和在线链接，不再写配置目录机制。配置目录路径函数、缺失提示函数和对应测试已删除。真实点击、弹层布局和跨平台二进制体积仍需 Claude 验收。

## 第 12 轮 G21 集成修复

根因是 `App::new` 沿 `sponsor::SPONSORS` 加载纹理；该列表只有 GitHub Sponsors / PayPal 链接名，微信和支付宝码名从未进入 `load_sponsor_texture`，因此 About 里的「显示微信收款码」没有可用纹理。现在 `sponsor_texture_names()` 统一返回微信和支付宝两个码名，`load_sponsor_textures()` 统一执行初始化，`App::new` 和测试共用该路径。`sponsor_textures_initialize_for_payment_names` 断言初始化后的 map 恰好包含微信和支付宝两个键。`assets/sponsor/`、`scripts/review/`、`docs/reviews/` 和 `src/meta.rs` 未改。真实 About 点击和码图显示仍需 Claude 桌面验收。

## 第 13 轮 G22 界面 logo

赞助纹理启动加载改为共用 `load_texture_from_bytes()`；`load_sponsor_texture()` 只负责选择赞助码字节并生成带 `sponsor-` 前缀的纹理名，logo 用同一 helper 从 `include_bytes!` 内嵌的 `assets/icons/icon_128x128.png` 解码。顶栏最左侧渲染 28×32 logo，右侧依次是加粗 `strings::APP_NAME`、设置 / 关于按钮和状态；About 顶部渲染 64×64 logo，右侧竖排大字加粗程序名和 `v{version}`。logo 在 `App::new` 启动时加载一次，解码失败返回 `None` 并跳过显示，不 panic、不阻塞。`logo_texture_initializes_from_embedded_icon` 覆盖真实内嵌 PNG 解码，`invalid_texture_bytes_do_not_initialize` 覆盖解码失败容错。深浅主题共用同一深蓝底 logo，未做配色适配。

注意：用户指令写的是 `icon_128x256.png`，但 `assets/icons/` 实际只有 `icon_16x16.png` / `32x32` / `128x128` / `256x256` / `512x512`，且本轮硬约束禁止改 assets。因此在保持 assets 不变的前提下使用 `icon_128x128.png`，顶栏仍按要求的 28×32 显示尺寸缩放；About 使用 64×64。真实显示尺寸、深浅两态清晰度和顶栏顺序需 Claude 桌面验收。

## 第 14 轮 G23 文字颜色全面审计

根因是 egui 0.38 的 `Visuals::strong_text_color()` 直接返回 `widgets.active.text_color()`；本项目把浅色 active 设成蓝底白字，因此没有显式配色的 `RichText::strong()` 会变成白字。主窗口顶栏和 About 头部的 `strings::APP_NAME` 都属于这个路径，浅色面板上自然不可见。现在两处都显式使用 `theme::app_title_text()`：浅色为 `rgb(15,23,42)`，深色继续取深色强文字（白）。About 版本号显式使用 `theme::secondary_text()`：浅色为浅色 noninteractive 文字 `rgb(30,41,59)`，深色为深色 noninteractive 文字 `rgb(140,140,140)`。

本轮还排查了全部显式 `RichText` / 按钮 / 标签调用点。未选中页签不再区分一个对比度只有 3.9:1 的 hover 提亮色，浅色统一用 `field_label_text()` 的 `rgb(51,65,85)`；选中页签复用 `primary_button_text()` 的恒白，且选中填充固定蓝主色。警告 / 错误继续分别走 `status_warning()` / `status_error()`。测试 `light_mode_text_colors_are_explicitly_readable` 覆盖标题、次要文字、页签、字段 / 分组标题、主按钮文字和填充；新增 `status_text_colors_match_theme` 覆盖两种主题的警告 / 错误值。

### G23 文字颜色调用点审计表

行号为本轮修复后的 `src/gui/app.rs` 当前位置。表中“默认 egui”指颜色仍来自本项目安装的 `dark_visuals()` / `light_visuals()`，没有在调用点另写颜色；这是允许的主题派生路径。

| 元素 / 调用点 | 颜色来源 | 浅色值 | 深色值 | 可读性结论 |
|---|---|---|---|---|
| 主窗口顶栏程序名（`app.rs:1136-1140`） | `theme::app_title_text()` | `rgb(15,23,42)` | `strong_text_color()` = `rgb(255,255,255)` | 可读；面板对比约 17.1:1 / 17.9:1 |
| About 程序名大字（`app.rs:1527-1532`） | `theme::app_title_text()` | `rgb(15,23,42)` | `strong_text_color()` = `rgb(255,255,255)` | 可读；同上 |
| About 版本号（`app.rs:1533-1537`） | `theme::secondary_text()` | `rgb(30,41,59)` | `rgb(140,140,140)` | 可读；面板对比约 14.0:1 / 5.3:1 |
| 顶栏 / 底栏 / 中央面板普通状态、摘要、明细、日志标签（`app.rs:1151`、`1183-1213`、`1333-1410`、`1450-1463`、`1488`、`1540-1545`、`1590`、`1652`、`1665`、`1722-1724`、`1842`） | 默认 egui noninteractive | `rgb(30,41,59)` | `rgb(140,140,140)` | 可读；两个方向对比均 ≥5.3:1 |
| 找不到 CJK 字体提示（`app.rs:1155-1158`） | `theme::status_error()` | `rgb(185,28,28)` | `rgb(248,113,113)` | 可读；面板对比约 6.2:1 / 6.5:1 |
| 嵌套目标警告、强制复制警告（`app.rs:1493-1496`、`1807-1810`） | `theme::status_warning()` | `rgb(180,83,9)` | `rgb(255,255,0)` | 可读；面板对比约 4.8:1 / 16.7:1 |
| 主按钮：扫描 / 执行 / 取消（`app.rs:1740-1745`） | `theme::primary_button_text()` + `primary_button_fill()` | 恒白 on `rgb(37,99,235)` | 恒白 on `rgb(37,99,235)` | 可读；白/蓝对比约 5.2:1；这是恒白文字的唯一语义入口 |
| 选中模式页签（`app.rs:1787-1790`） | `theme::tab_text(selected=true)` → `primary_button_text()` | 恒白 | 恒白 | 可读；选中填充蓝主色，对比约 5.2:1 |
| 未选中 / hover 模式页签（`app.rs:1787-1790`） | `theme::tab_text(selected=false)` → `field_label_text()` | `rgb(51,65,85)` | `strong_text_color()` = `rgb(255,255,255)` | 可读；浅色淡底对比约 9.9:1；不再使用 3.9:1 的浅灰 hover 色 |
| 字段标题：源 / 目标 / 目录（`app.rs:1710-1713`） | `theme::field_label_text()` | `rgb(51,65,85)` | `strong_text_color()` = `rgb(255,255,255)` | 可读；约 9.9:1 / 17.9:1 |
| 分组标题：工作区、各模式选项、计划（`app.rs:1765-1768`） | `theme::group_heading_text()` → `field_label_text()` | `rgb(51,65,85)` | `strong_text_color()` = `rgb(255,255,255)` | 可读；约 9.9:1 / 17.9:1 |
| 次级按钮：设置 / 关于 / CSV / 打开 / 确认 / 赞助链接 / 测试连接 / 保存 / 关闭 / 选择（`app.rs:1141`、`1146`、`1384`、`1467`、`1470`、`1499`、`1502`、`1547`、`1644`、`1670`、`1675`、`1720`） | 默认 egui widget styles | inactive `rgb(30,41,59)`；hover 黑；active 恒白 on 蓝 | inactive `rgb(215,215,215)`；hover `rgb(245,245,245)`；active 恒白 on 蓝 | 可读；active 语义与主按钮一致 |
| 赞助码入口图像按钮（`app.rs:1899-1901`） | 默认 egui button text + image | inactive `rgb(30,41,59)`；hover 黑；active 恒白 on 蓝 | inactive `rgb(215,215,215)`；hover `rgb(245,245,245)`；active 恒白 on 蓝 | 可读；无独立文字配色 |
| checkbox / radio-like selectable、combo、DragValue、TextEdit 内文字（`app.rs:1362-1382`、`1611-1641`、`1817-1870`、`1924-1935`） | 默认 egui widget styles | noninteractive / inactive 深 slate，选中为白 on 蓝 | noninteractive `rgb(140,140,140)`；inactive `rgb(215,215,215)`；选中白 on 蓝 | 可读；全部继承同一套 visuals |

审计中没有发现其它未经主题派生的浅色不可读文字调用点。也没有发现写死的浅灰文字。`Color32::WHITE` 只保留在主题常量 `primary_button_text()` 和安装 visuals 的 active / selection stroke 中；文字调用点统一从主题函数取值。`scripts/review/`、`docs/reviews/`、`src/meta.rs` 和 `assets/` 未改。

## 第 15 轮用户验收 UI bug（G24–G26）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G24 | 已实现并单元验证；真实空输入点击复验待 Claude | `scan_input_error()` 在 `App::scan()` 最前面按当前模式检查空白源目录；归档模式额外检查空白目标目录。校验失败只设置顶部消息并立即返回，不发送 `ScanStarted`、不改状态机、不创建 worker channel / 线程。文案为 `GUI_SOURCE_REQUIRED` / `GUI_TARGET_REQUIRED`。新增 `scan_input_validation_keeps_initial_state_idle` 覆盖三种空输入、非空通过和 Idle 保持。 |
| G25 | 已实现并单元验证；真实 × / 点击外部关闭复验待 Claude | `UiState::Failed` 增加 `scan_failed`；`UiEvent::Error` 携带阶段。状态机新增进度窗口的显示 / 标题 / 可关闭谓词。Executing 仍强制显示且不可手动关闭；Finished / Cancelled / 执行 Failed 绑定持久 `progress_window_open`，可由 × 或点击外部关闭。Cancelled 窗口标题改为独立 `GUI_CANCELLED_TITLE`。新增 `progress_window_tracks_state_and_phase` 覆盖 Executing → Cancelled。 |
| G26 | 已实现并单元验证；真实「目录不存在」扫描失败复验待 Claude | 扫描线程的非空 `Worker::Failed` 在状态机仍是 `Scanning` 时标记为 `scan_failed=true`；执行线程的同类错误标记 `scan_failed=false`。扫描失败仍进入 Failed 并更新顶部错误消息，但 `progress_window_visible()==false`，不弹进度窗口；执行失败弹标题「执行失败」且可关闭。原有扫描错误单元测试已改断言不显示窗口，执行错误测试断言显示、标题和可关闭。 |
| 弹窗矩阵 | 已实现并单元验证；真实渲染复验待 Claude | Executing → 「执行中…」 / 显示 / 不可关；Finished → 「执行完成」 / 显示 / 可关；Cancelled → 「已取消」 / 显示 / 可关；执行 Failed → 「执行失败」 / 显示 / 可关；扫描 Failed → 不显示。 |

## 第 16 轮用户验收 UI 调整（G27–G28）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G27 | 已实现并单元验证；真实 hover / 输入目录后按钮恢复待 Claude | 新增 `scan_inputs_ready()` 复用第 15 轮 `scan_input_error()` 语义：归档要求源和目标目录非空白，去重 / ProRAW 只要求单一目录非空白。中央面板的「扫描并生成计划」用 `add_enabled(!busy && scan_inputs_ready(...))`；目录未就绪时按钮不可点并显示 `GUI_SCAN_DISABLED_HINT`，目录就绪后自动恢复。空输入校验仍在 `App::scan()` 保留为防御式兜底。新增 `scan_button_is_disabled_until_mode_directories_are_ready` 覆盖三种模式。 |
| G28 | 已实现并单元验证；真实布局 / 页签点击 / 深浅色截图待 Claude | CentralPanel 顺序改为：常驻扫描按钮行 → 常驻「工作区」目录组 → 常驻「计划」组 → 新增「设置」组。工作区 / 计划 / 设置主体放在 vertical ScrollArea，按钮行保持在滚动区外，窗口高度不足时设置区仍可达。设置组内是归档 / 去重清理 / ProRAW 预处理页签和当前模式选项；模式页签从顶部移到设置区，目录框全部留在工作区。页签仍通过 `requested_mode()` 过滤当前重复点击，并用现有 `ModeSwitched` 状态机清空计划、确认、进度和消息。切换后工作区按模式显示两个目录或单一目录；计划空时沿用 `GUI_PLAN_EMPTY` 占位文案。新增 `settings_tab_click_switches_mode_and_workspace_shape` 强化页签 → 状态机 → 工作区形态断言。 |

第 16 轮可见分组标题、页签和普通文字继续使用 G23 后的主题派色路径：设置组标题走 `theme::group_heading_text()`，选中 / 未选中页签走 `theme::tab_text()`，普通说明和选项文字使用本项目安装的 theme visuals；没有新增写死颜色。

## 第 17 轮用户验收 UI 调整（G29）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G29 | 已实现并单元验证；「选项在上、页签在最底部」的布局已被 G30 按用户更正取代 | 第 17 轮曾把横排 tab 栏放到「设置」组最底部。`mode_tab_bar()` 的均分宽度、点击过滤和状态机路径保留；G30 只调整组内渲染顺序。 |

## 第 18 轮用户验收 UI 调整（G30）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G30 | 已实现并单元验证；真实布局 / 页签点击 / 深浅色截图待 Claude | 「设置」组恢复标准标签页顺序：横排「归档 / 去重清理 / ProRAW」tab 头先渲染，下方是当前模式专属选项；组内页签和选项之间保留间距。设置区整体仍保持在工作区 / 计划之后、底部状态栏之上。`group_frame()` 描边从 1.0px 提升到 1.6px，边框色统一取当前主题 `widgets.active.bg_fill`：浅色主题是深蓝色深线，深色主题是亮蓝色亮线；新增 `theme::frame_stroke()`，三个分组共用同一条高对比描边。计划组和设置组之间增加横向 separator，并在 separator 前后保留间距。`theme::group_frame_border_is_theme_contrast` 断言浅 / 深色边框分别比分组底色更暗 / 更亮且线宽至少 1.5px；页签切换状态机测试继续通过。 |

## 第 19 轮用户验收 UI 调整（G31）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G31 | 已实现并单元验证；真实布局 / 页签点击 / 深浅色截图待 Claude | 「设置」标题移到标签页控件上方；tab 头和当前模式选项改由 `settings_tabbed_frame()` 渲染成同一个经典 tab 控件。外层 frame 用 `theme::frame_stroke()` 画连续一圈边框，tab 头内部水平 / 垂直间距和 tab 头到选项区间距清零；选中 tab 底色与选项区同为 `window_fill`（浅色白色卡片、深色卡片色），选中 tab 自身描边为空，因此底边与内容顶边连成一体。未选中 tab 保留 `theme::frame_stroke()` 下边界线（左右是普通页签分隔线），选项内容仍按模式切换。状态机、重复点击过滤、工作区 / 计划框和切换清空逻辑未改。新增 `selected_settings_tab_matches_tabbed_content_fill_and_has_no_bottom_edge` 覆盖两种主题的选中 / 未选中底色和描边；`theme::tab_text()` 的选中态从白色主按钮文字改为主题标题文字，避免白字落在浅色卡片上。 |

## 第 20 轮用户验收 UI 更正（G32）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G32 | 已实现并单元验证；真实三卡布局 / 卡头点击 / 深浅色截图待 Claude | 用户澄清「标签页」应为书签式卡片；删除 `settings_tabbed_frame()`、共享页签栏和共享页签渲染测试。`settings_mode_cards()` 现在一次渲染三张独立 Frame 卡：归档 / 去重清理 / ProRAW 预处理竖向排列，卡与卡之间显式保留 10px 间距。每张卡在同一个带边框 Frame 内先渲染可点击卡头，再渲染该模式专属选项，不再隐藏另外两张卡的内容。卡头点击返回模式，仍经 `requested_mode()` 过滤重复点击，并沿用现有 `ModeSwitched` 状态机清空计划；工作区形态仍由当前 `Mode` 控制。新增 `theme::mode_card_*` 派色函数：选中卡头用当前主题主按钮蓝底 + 白字、卡边框 2px 蓝主色描边；未选中卡头用主题标题文字 + faint 底色、普通主题描边；卡体用 window_fill，浅 / 深色分别派色。测试覆盖三张卡同时渲染、各卡选项归属、真实 egui 卡头点击进入 Dedup 且状态机清空、以及两种主题的选中 / 未选中卡头和边框配色。 |

## 第 21 轮用户验收 UI 调整（G33）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G33 | 已实现并单元验证；真实手风琴布局 / 卡头点击 / 深浅色截图待 Claude | G32 的「三张卡同时渲染选项」已按用户反馈修正为手风琴行为。三张卡头仍竖向排列，但只有当前 `Mode` 对应的卡展开并调用模式专属选项闭包；收起卡在卡头后直接跳过选项区，不再创建任何选项 Frame / 控件。展开态继续使用 G32 的选中样式（蓝卡头 + 白字 + 蓝色高亮卡描边），收起态继续用普通卡头样式；卡头分别带 `strings.rs` 中的 ▾ / ▸ 视觉提示。点击收起卡头返回新模式，经现有 `requested_mode()` 切换 `App.mode` 并触发现有 `ModeSwitched` 清空流程；点击已展开卡头返回同一模式，被 `requested_mode()` 过滤为无切换，因此选择「保持展开」。删除 `ModeCardContent` 和旧的三卡同时渲染选项测试；新增三种当前模式的唯一展开渲染测试，并新增真实 egui 点击测试：初始仅 Archive 展开且 Dedup / DtPrep 无选项区，点击 Dedup 卡头得到切换请求并验证 `ModeSwitched` 清空计划，下一帧仅 Dedup 展开且另外两张无选项区。全量两 feature 测试与行为探针已复跑；箭头对齐、实际展开高度和深浅色对比仍需 Claude 桌面截图复验。 |

## 第 22 轮用户验收 UI 调整（G34）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G34 | 已实现并单元验证；真实横排布局 / 卡头点击 / 深浅色截图待 Claude | G33 的三卡头竖排布局更正为三等分横排：`settings_mode_cards()` 用 `egui::Ui::columns(3, ...)` 一次渲染归档 / 去重清理 / ProRAW 预处理三个卡头，整行始终可见。卡头保留 ▾ / ▸、选中蓝底白字和 2px 蓝色描边、未选中 faint 底色和普通描边；收起卡头四角圆角，选中卡头只圆上角以便连接下方内容。只有当前 `Mode` 的专属选项渲染在卡头行下方的全宽边框 Frame 内；Frame 使用 `mode_card_fill` + 蓝色选中描边，内边距 10px，收起模式不创建任何选项 Frame / 控件。`ModeCardLayout.rect` 现在记录卡头矩形，仍记录唯一的 `content_rect`，所以唯一展开语义和真实 egui 点击流程保持不变；点击未选中卡头仍返回新模式并走现有 `requested_mode()` / `ModeSwitched` 流程，点击已展开卡头被过滤为保持展开。新增几何测试断言三卡头同行同高且左右相邻、选中内容框在卡头行下方且横向覆盖整行；原有三种唯一展开和卡头点击切换测试继续通过。 |

## 第 23 轮用户验收 UI 调整（G35）

| # | 状态 | 说明与验证边界 |
|---|---|---|
| G35 | 已实现并单元验证；真实 text-fit 布局 / 卡头点击 / 深浅色截图待 Claude | G34 的三等分卡头改为 text-fit / hug：`settings_mode_cards()` 删除 `columns(3)`，改为 `ui.horizontal()` 靠左逐个渲染；右侧剩余空间留白，卡头之间沿用 egui 横向 item spacing。新增 `mode_card_header_size()` 用当前 Button text style 实测 ▾ / ▸ 加模式名的文本宽度，并加上 button padding；`mode_card_header()` 用它设置最小宽度，egui 保留按钮 frame 的自然内边距，卡头高度仍为 34px。选中 / 未选中配色、2px 选中描边、圆角、箭头和点击 / 唯一展开逻辑全部不变；下方选项框仍占整行。几何测试改为用同一实测宽度校验三个卡头，断言卡头宽度大于文本宽度、小于三等分宽度且按三个名字宽度递增；同时断言同行同高、相邻卡头之间有严格水平间隔、选项框仍在卡头行下方并横向覆盖整行。原有三种唯一展开和真实 egui 卡头点击切换测试继续通过。 |

## 第 24 轮用户验收 UI 调整（G36）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G36 | 已实现并单元验证；真实层叠边界 / 被盖区不可选中 / 深浅色截图待 Claude | G35 的自然间隔改为固定比例层叠：`mode_card_header_rects()` 仍按当前 Button text style 实测卡头宽度，但下一个卡头的左边缘推进到上一个卡头左缘加其宽度 70%，因此后一个左边缘盖住前一个右侧约 30%。`mode_card_paint_order()` 保留左到右视觉位置，先按视觉顺序绘制未选卡头，最后绘制选中卡头；这意味着选中卡即使排第一也压在后面卡头上，全部未选卡按自然级联顺序绘制。`mode_card_header()` 改用 `Ui::place()` 放到精确 rect，点击返回按绘制顺序最后命中的模式，因此重叠处后卡 / 选中卡接收点击，未被盖住的可见段仍响应原卡。卡头配色、箭头、圆角、描边、状态机 / 置灰逻辑、唯一展开语义和下方全宽选项框不变；既有 theme 边框在浅 / 深色下仍提供重叠边界。几何测试改为断言相邻物理重叠等于前一宽度 30%（允许 egui 坐标取整误差）、同行同高且选项框全宽；新增 `selected_mode_card_paints_last_even_when_first`，覆盖三种选中态绘制顺序；真实 egui 点击测试增加三例：选中 Archive 与 Dedup 的重叠点仍返回 Archive，Dedup 被 DtPrep 盖住的右侧重叠点返回 DtPrep，Dedup 可见中点返回 Dedup。 |

## 第 25 轮用户验收 UI 调整（G37）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G37 | 已实现并单元验证；真实文字左对齐 / 截断 / 层叠留白 / 深浅色截图待 Claude | 删除三个卡头文字前拼接的 ▾ / ▸，`strings.rs` 中的 `GUI_MODE_CARD_EXPANDED_INDICATOR` 和 `GUI_MODE_CARD_COLLAPSED_INDICATOR` 一并移除；收起 / 展开仍由现有选中蓝底、描边和唯一内容区区分。`mode_card_header_name_width()` 只实测模式名单行 no-wrap 宽度，`mode_card_header_size()` 用 `（名字宽 + 左侧小内边距） / (1 - 30%)` 求总宽，使右侧空白至少覆盖下一步进宽度的 30%。Button 改用 `left_text` 左对齐模式名并启用 `truncate`，名字只保留 button frame 的左侧小内边距，不换行；选中 / 未选中配色、点击、置灰和唯一展开逻辑不变。几何测试改为校验宽度公式、名字左边界 / 左内边距、右侧空白 ≥ 物理重叠宽度；新增卡名无箭头字符测试。`mode_card_header_rects()` 不再依赖选中态计算几何，真实 egui 点击测试继续通过。 |

## 第 26 轮用户验收 UI 调整（G38）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G38 | 已实现并单元验证；真实三种选中组合 / 深浅色截图待 Claude | 更正 G36 的「选中卡最后绘制」方案：`mode_card_paint_order()` 不再接收选中态，恒定返回 `[0, 1, 2]`，三个书签头始终按链条左到右绘制；选中语义只继续由 theme 的蓝底白字 / 加粗描边表达，z 顺序与选择状态解耦。`mode_card_header()` 保持名字 `left_text`、单行 no-wrap 宽度实测和 `truncate`，总宽继续为 `(名字宽 + 左内边距) / 0.7`，使每个头的右侧 30% 是空白预留区。新增任意选中组合的几何测试，用同一 egui UI 中实测的名字宽度和左内边距断言 `next.left >= this.left + 0.7*this.width >= this.name 右缘`（含 0.1px 坐标容差），因此后一个头最多盖住前一个头空白，三个名字在三种选择下都完整可见。真实 egui 点击测试更新为绘制顺序命中：第一 / 第二重叠点属于后画的 Dedup，第二 / 第三重叠点属于后画的 DtPrep；三个卡头各自名字中心（未被后头覆盖）在选中 Archive 时分别命中自身。`cargo fmt/clippy/test/release build` 与 21 项行为探针已复跑通过；本栏按三栏记录，无已知本轮未实现项。 |

## 第 27 轮用户验收 UI 调整（G39）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G39 | 已实现并单元验证；真实三种选中组合 / 深浅色桌面截图待 Claude | 根因是几何测量用 Button text style 的 `layout_no_wrap` 结果，但实际绘制仍交给 Button：Button 自身的 truncate 会在内部空间不足时产出省略号，其内部布局和 padding 与外部几何测量不同源。`mode_card_header()` 不再用 Button text 渲染名字：卡头 rect 先用 `Ui::allocate_rect(rect, Sense::click())` 注册为完整点击目标，背景 / 描边由 painter 绘制；模式名通过新增 `mode_card_header_name_galley()` 用 `Painter::layout_no_wrap()` 生成 renderer-level galley，再由 `Painter::galley()` 在 `rect.left + button_padding.x`、垂直居中处左对齐绘制，因此完全绕开 Button truncate。`mode_card_header_size()` 使用同一个 galley helper 的实测宽度，总宽为 `(renderer 级名字宽 + 左右各一个 button padding) / 0.7`；可见名字右缘因此满足 `rect.left + 0.7*rect.width`，后一个卡头只能覆盖右 padding 加 30% 空白预留区。测试改为使用同一个 `layout_no_wrap` helper 断言三种选中组合下名字右缘不超过 0.7 倍卡头宽，且后头左缘不早于该预留起点；新增渲染调用路径的 galley 测试，断言三个模式名文本一致、只有一行且 `elided == false`（无省略号）。theme、文案、状态机、选中配色、点击命中顺序和唯一展开语义不变；`cargo fmt/clippy/test/release build` 与 21 项行为探针已复跑通过，无已知本轮未实现项。 |

## 第 28 轮用户验收 UI 调整（G40）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G40 | 已实现并单元验证；真实三种选中组合 / 深浅色桌面截图待 Claude | G38/G39 恒定左到右绘制使非选中但排在后面的卡头仍压住前面选中的卡头。`mode_card_paint_order(selected_mode)` 改为未选中头先按链条顺序绘制、当前激活头最后绘制，因此选中头的填充、完整描边和轮廓压顶。`mode_card_header_rects(selected_mode)` 先算基础层叠 rect；若激活头右侧紧邻另一张卡，避让量取 `max(0, selected.right - neighbor.left) + button_padding`。邻卡名字左缘从 `neighbor.left + avoidance` 开始渲染，等于 `selected.right + button_padding`；邻卡宽度改为 `(avoidance + 名字宽 + 右 padding) / 0.7`，其右缘和后续链条按 70% 推进恰好再右移物理重叠量，右侧仍保留 30% 总宽空白加一个 padding 间隙。`ModeCardLayout` 新增实际渲染的 `name_rect`，测试在三种选中组合下断言激活头在 paint order 末位、任意名字 rect 不与绘制顺序更晚的卡头 rect 相交、邻卡避让几何和 30% 空白预留成立；既有 renderer-level galley 测试继续钉住三个名字单行且无省略号。真实重叠 hit-test 更新为激活 Archive 拥有它和 Dedup 的重叠区；层叠重叠量、选项内容框、状态机、选中配色和其余布局不变。 |

## 第 8 轮 G15 处理状态

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G15 | 最终裁决已实现；CLI / GUI 默认值解耦 | `ArchiveSettings::default().copy` 保持 `true`，`archive_defaults_prefer_copying` 继续断言 GUI 默认复制；`UiArchiveOptions::From<&ArchiveSettings>` 仍读取该设置。`cli::parse` 的 `copy` 不再从 `settings.archive.copy` 初始化，固定先为 `false`，`--copy` 仍显式覆盖为 `true`。CLI 帮助写明「--copy 启用复制（默认移动）」。新增 CLI 测试覆盖默认移动和旗标开启复制；配置文件中的 copy 只继续影响 GUI。 |

## 第 9 轮界面反馈处理状态（G16–G19）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G16 | 已实现并单元验证；系统昼夜切换和真实窗口视觉待 Claude | `theme::apply` 回到 `ThemePreference::System`，并用 `set_visuals_of` 分别安装深色 / 浅色两套 visuals，`set_visuals` 不再只改当前选中主题。深色版以 `Visuals::dark()` 为基础；浅色版以 `Visuals::light()` 为基础，浅色面板 `rgb(249,250,251)`、窗口 / 输入底 `rgb(255,255,255)`、浅蓝分组底 `rgb(239,246,255)`、深灰文字、hover `rgb(219,234,254)`，蓝色主色 `rgb(37,99,235)` 保留。分组边框、分组发光、tab 选中 / 未选中描边、目录拖放高亮和警告文字改为按当前 visuals / theme 计算，不再在页签和分组 Frame 中写死深色底。`theme::light_backgrounds_are_brighter_than_dark_backgrounds` 断言四类底色不相等且浅色亮度都更高。 |
| G17 | 已实现；真实窗口交互待 Claude | 「城市反推」checkbox 和小时数 `DragValue` 改为同一 `horizontal` 行；城市反推关闭时 `DragValue` 仍在同一行但被 `add_enabled(false)` 禁用。归档和去重清理共用该控件。 |
| G18 | 已实现并单元验证；真实点击和截图差异待 Claude | 自定义 tab 从 hover-only `Frame` 响应改为 `egui::Button::selectable`，点击响应现在真实来自按钮；点击先经 `requested_mode` 过滤同页签，再改 `Mode` 并走第 4 轮 `ModeSwitched` 状态机。中央内容按当前 `Mode` 只 match 一个分支。新增 `tab_click_switches_content_and_current_mode_only`：模拟非当前页签点击 → 状态机回到 Idle → 渲染状态只含当前页签的目录 / 选项字段；并断言重复点击当前页签不触发切换。 |
| G19 | 已实现；真实布局验收待 Claude | 「工作区」分组只放目录框：归档两目录，去重清理 / ProRAW 单目录。「归档选项」「去重清理选项」「ProRAW 预处理选项」分别在自己的页签渲染；归档不再显示去向和 Converter，去重清理显示自己的离线 + 城市反推 / 小时数，ProRAW 只显示去向 + Converter。归档仍保留「归档后做 ProRAW 预处理」触发项，因为它是归档流水线选项；去向和 Converter 专属于 ProRAW 页签。计划区仍为公共区域，不包含任何模式设置。 |

浅色配色采用白 / 近白底、`slate-800` 级深字、`blue-500` 主色、`blue-50` / `blue-100` 分层与 hover；深色仍保留低亮度蓝黑底和同一蓝色主色。主题偏好不新增持久化配置：本轮要求是跟随系统，egui 会继续接收系统 theme 变化。

## 第 10 轮界面反馈处理状态（G20）

| # | 状态 | 修改点与验证边界 |
|---|---|---|
| G20 | 已实现并单元验证；真实浅色桌面截图复验待 Claude | 浅色未选中页签改为 `rgb(71,85,105)`，hover 提亮一档为 `rgb(100,116,139)`；「扫描并生成计划」按钮文字在浅色 / 深色都恒为白色；浅色分组框标题改为 `rgb(51,65,85)`。深色页签和分组标题继续使用原有强文字色，主按钮仍保持白字。`light_mode_text_colors_are_explicitly_readable` 断言上述 RGB，并断言深色模式取值不变。 |
| G20（浅色复查漏网） | 已实现并单元验证；真实浅色桌面截图复验待 Claude | 新增 `theme::primary_button_fill`，并给「扫描并生成计划」「执行」「取消」统一通过 `primary_button` 显式设置填充，避免浅色下落回 widgets 的浅灰默认样式；浅色填充断言为蓝主色 `rgb(37,99,235)`。新增 `theme::field_label_text`，分组标题统一委托到同一主题文字色；目录输入框标题「源目录」「目标目录」不再用默认 `ui.strong` 弱文字，改为显式应用同一主题文字色。已排查 `Frame` 使用点：「工作区」及各模式选项 / 计划由 `group_frame` 统一渲染，剩余自定义 `Frame` 是目录输入框，其标题也已覆盖；深色文字色继续取 `strong_text_color`。 |

## 第 4 轮 GUI / F27 处理状态

| # | 状态 | 修法与位置 |
|---|---|---|
| G1 | 已实现并单元验证；桌面复验待 Claude | `src/gui/app.rs` 移除旧的 `Phase`，新增不依赖 eframe 的 `GuiStateMachine`。`Worker::Plan` / `Worker::DtPrep` 现在显式发送 `plan_ready`，扫描线程返回后 `busy` 复位；顶栏 / 底栏状态文字、执行按钮、取消按钮全部读取状态机。测试断言 `plan_ready` 后 `is_busy == false`、非空计划执行按钮可见、执行中取消可见且执行按钮隐藏。 |
| G2 | 已实现并单元验证 | `UiEvent::ModeSwitched` 只允许从空闲 / 计划就绪 / 确认 / 三个终态迁移到 Idle；`App::switch_mode` 同时清空计划、ProRAW 预览、待确认计划、确认答案、worker receiver、进度日志和消息。扫描 / 执行中切换会被拒绝并恢复原模式。 |
| G3 | 已实现；视觉复验待 Claude | 三个模式页签仍用 `selectable_value`，选中态直接绑定同一个 `self.mode`；点击后调用 `mode_switched` 并显式 `request_repaint`。单元测试覆盖模式迁移，Claude 需截图复验选中样式。 |
| G4 | 已实现 | 打开「设置」先关「关于」，打开「关于」先关「设置」；两个窗口的 × / 关闭 / 保存关闭路径最终都只更新对应布尔标志，保存仍提交 draft settings。 |
| G5 | 已实现 | 新增 `strings::GUI_DIRECTORY = "目录"`；去重清理 / ProRAW 的单一目录框改用该文案，归档源目录仍保留「源目录」。 |
| G6 / F27 | 已实现并单元验证 | `DngConverter` 新增 `display_path()`，`AdobeDngConverter` 返回用户配置路径；`dtprep::prepare` 在扫描候选后、触碰文件前一次性检查 converter，并将配置完整路径放入错误文案。测试断言错误包含 `/nonexistent/DNG` 且源文件保持原样。 |

### 状态机事件与迁移

- `scan_started`：Idle / Planned / Finished / Cancelled / Failed → Scanning。
- `plan_ready(count)`：Scanning → Planned(count)；这是 G1 的关键复位点。
- `confirm_requested`：Planned(count) → Confirming(count)。
- `confirm_declined`：Confirming(count) → Planned(count)。
- `execute_started`：Confirming(count) → Executing(count, 0, 0)。
- `progress(completed,total,current)`：Executing(count, c, t) → Executing(count, completed, total)。
- `done(completed,total,failed)`：Executing → Finished 或 Failed。
- `cancelled(completed,total)`：Executing → Cancelled。
- `error(reason)`：Scanning / Executing → Failed。
- `mode_switched`：Idle / Planned / Confirming / Finished / Cancelled / Failed → Idle；Scanning / Executing 拒绝迁移。

### 第 5 / 6 轮验证补充

- `cargo build --release --offline` PASS。
- `HOME=$(mktemp -d) scripts/review/behavior_probe.sh target/release/photo_sort_city` PASS，21 passed / 0 failed；只使用脚本生成的临时文件和临时 HOME。
- 第 6 轮复跑：`cargo fmt --all -- --check`、两条 clippy、`cargo test --offline --all-features`（78）和 `cargo test --offline --no-default-features`（66）均 PASS；`git diff --check` PASS。

### 第 2 轮审查项处理

- **F1 已修**：managed directory 用 canonicalize 后的目录包含关系判断；测试覆盖绝对路径、`.`+`Sort`、`./Sort`、`Sort`、`Sort/`。
- **F2 已修**：CLI 非空运行通过 observer 打印失败明细；打印运行日志和 JSON 清单路径；manifest 写失败不再把已经成功的执行整体变成 `Err`。
- **F3 已修**：pipeline 检查 source metadata readonly 后强制 copy；有测试。
- **F4 已修**：replace 后 sidecar 失败计为成功并记录 warning；转换后任何错误路径先清理隐藏临时目录；converter 不存在前置报错，有测试。
- **F5 已修**：复制临时文件在错误时清理；有 unreadable-source / no-leftover 测试。
- **F6 已修**：media 已转移后 sidecar 失败只 warning，action 计成功；有测试。
- **F7 已修**：空城市 / 只剩「市」不再成为成功结果。
- **F8 已修**：天地图限流重试前等待 0.5 秒。
- **F9 已修**：pipeline 前置校验自定义代理地址；无 scheme 报错。
- **F10 已修**：凭据打码使用右侧最后一个 `@`，无 scheme 时整段凭据替换。
- **F11 已修**：`COM1.txt` / `LPT9.dat` 式保留名识别，只剩后缀的城市名清空。
- **F12 已修**：`--infer-city 1.5` 解析为 f64，计划窗口按秒换算；有 CLI 测试。
- **F13 已修**：`--copy` / `--mtime` / `--sidecars` 只限 archive；`--infer-city` 限 archive/dedup；dedup 使用 settings 的反推小时数；有 parser 测试。
- **F14 已修**：有动作的 dry-run 输出移动/复制汇总和两类跳过计数；单行动作契约保持为第一行。
- **F15 已修**：archive 后 `--dt-prep` 结果会打印；source 校验先于后续流程。
- **F16 刻意差异已补记**：见下方差异记录。
- **F17 已修**：dedup 路径不在 root 时报错，不再回退绝对路径；有测试。
- **F18 已修**：walkdir entry 错误上抛；媒体 symlink 按 follow 后的文件处理；有测试。
- **F19 已修**：只有同时有 GPS 和拍摄时间的 entry 才进入地理编码 timeline；cache save 失败不中止运行。
- **F20 已修**：shell key 行在引号外按空白终止，`abc # comment` 不带注释；设置保存 0600；有测试。
- **F21**：审查报告本轮没有列出 F21，无对应修改。
- **F22 已修**：移除 `plan_archive` 未使用的 source 参数，pipeline/测试同步更新。
- **F23 已修**：dry-run 路径尽量 canonicalize 输出绝对路径；canonicalize 失败回退用户原样路径。
- **F24 已修**：converter 不存在在处理前报错，退出非零，不输出「转换 0 项」成功结果；有测试。
- **F25 已修**：下方「已知不工作」已删除不成立的 HDRHeadroom 说明。
- **B47 已修**：`CONTRIBUTING.md` 不再写 `.cargo-home`。

### 刻意差异补记

- **F16**：清理模式对「已在位置上的文件」也登记哈希；Python 不登记。Rust 这样可以让后续重复判定在重扫时保持稳定，执行器仍然不移动 same-file。这是刻意差异，不是缺陷。
- **#12**：CLI 默认移动，GUI 默认复制。两者面向不同用户；CLI 保持 Python 脚本兼容，`settings.archive.copy` 只影响 GUI，CLI 复制必须显式使用 `--copy`。

## 未实现 / 未验证

- GUI 未在本沙盒真实打开窗口；拖拽、系统文件夹选择器、G7 并排布局与窄窗口回落、G8 勾选框到扫描计划和 settings.json 的真实桌面链路、代理测试按钮的真实联网行为都需要 Claude 在桌面逐条验收。
- `compare_meta.py` 和 `parity_dryrun.py` 需要真实照片库 / 在线 key，Codex 未运行。
- Windows / Linux 本机验证未运行，等待三平台 CI。
- macOS 未签名、Release 打包和首开行为不属于本轮改动。

## 已知不工作

- Windows 上常规只读源目录不会强制复制；用户需手动加 `--copy`。这是当前探测语义的平台限制，不是测试或文档遗漏。
- 无显示环境运行 `--gui` 会按 CLI 错误退出，这是预期；不是 GUI 行为验证。
- 本沙盒调用 `scripts/release_package.sh` 在 `make_icns` 处失败；`iconutil` 对标准 iconset 返回 `Invalid Iconset`，且对既有 RGB 占位图同样失败。新增 PNG 和各尺寸 PNG 已实际生成验证，但新增 logo 的 `.app` 内 `icon.icns` 必须在 Claude 环境复验。

## 风险

- GUI 和 egui 0.38 的事件路径改动较大，编译 / 单元测试通过不等于桌面交互全部符合预期；Claude 需重点验收拖拽、确认、取消、G7 宽窄布局、G8 选项持久化、设置保存和 ProRAW 卡片。
- G24–G26 的状态机 / 渲染谓词和关闭布尔已覆盖；egui 真实窗口的 ×、点击外部关闭、空输入消息显示以及扫描失败不出窗仍需 Claude 桌面复验。
- G27 的禁用按钮 hover、目录自动恢复和 G28 的新顺序、页签移动、工作区形态切换、计划占位、窗口高度下的可见性需 Claude 桌面复验。
- G29 的底部横排 tab 均分效果、与分组框内边距对齐、当前模式选项和 tab 栏间距需 Claude 桌面复验。
- G31 的共享页签已被 G32 更正为三张独立书签卡，G33 改为手风琴式，G34 再把三卡头更正为同行横排，G35 改为按名字 text-fit，G36 再把相邻卡头改为 30% 重叠层叠，G37 删除箭头并为重叠预留右侧空白，G38 更正为固定左到右绘制，G39 改为 renderer-level galley 测量并绕开 Button truncate，G40 再把激活头置顶并为右侧邻名避让；卡头贴合宽度、名字左对齐 / 单行完整显示、激活头完整轮廓、重叠区只压空白、真实重叠与名字区 hit-test、卡头到选项框衔接、收起 / 展开切换、选中高亮、唯一选项归属和浅 / 深色下卡片色对比度仍需 Claude 桌面截图复验。
- G9–G14 与 G16–G19 是视觉 / 交互改动；Claude 需截图验收系统深浅两态、tab 选中态和真实点击、当前页签专属选项、归档小时数同行可用性、目录布局、两列选项、按钮位置、分组边框、About 四段、内嵌赞助码入口 / 放大 / 关闭与竖图限制，以及 16px 图标可辨识度。
- G22 的顶栏 logo / 程序名 / 按钮顺序、About logo 头部间距和对齐、28×32 缩放视觉效果，以及深浅两态清晰度需 Claude 桌面截图验收。
- G23 的两处程序名和版本号已用主题函数显式配色；真实浅色 / 深色窗口截图仍需 Claude 复验，特别是标题字号下的实际视觉效果、G35 text-fit 展开卡头白色文字、G40 三种选中组合下激活头置顶、邻名避让与完整名字可见性。
- egui 的系统 theme 事件在本沙盒无法触发；`ThemePreference::System` 和两套 visuals 已通过单元测试，但系统昼夜实时切换、macOS 窗口装饰联动和浅色对比度仍需 Claude 桌面复验。
- `image` 依赖仍用于内存解码内嵌赞助码 PNG、嵌入窗口 icon 和 GUI logo；赞助码体积约 750KB，本机 release 二进制约 11.7 MB。若码图内容本身不可扫码，程序仍会显示图片，这类内容问题需要用户提供新图。logo 加载失败会隐藏窗口内图片，但 viewport / Dock icon 仍沿原有容错路径。
- 地理编码连接测试会发真实请求；失败结果只能区分 Ok / MissingKey / Failed，不暴露 provider 的原始业务错误。
- Unix 只读目录判定依赖 mode 位；Windows 常规目录不能靠同一语义识别，当前会按可写处理并保留源文件路径的移动方案。Windows 用户对只读源需要显式 `--copy`；只读挂载 / ACL 的表达仍需后续观察。
- 上一轮 QuickTime / MakerNote 解析风险未变；因 `meta.rs` 未改，Claude 可继续信任第 2 轮真实库结果，但如需最终发布可复跑。

## 回滚点

- 第 3 至 20 轮改动尚未提交；当前 dev 基线为 `d13fc12`。
- 未移动 tag、未发布 Release；拒绝时丢弃工作区改动即可回到已提交基线。

## 提交 / CI（由 Claude 补）

- 最终 dev SHA：待提交。
- CI run：待推送后填写。
