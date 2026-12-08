# Photo Sort City

Photo Sort City archives photos and videos into `year/date_city` folders, deduplicates them by SHA-256, and prepares Apple ProRAW files for darktable. It is a cross-platform Rust/egui desktop app with the same binary usable from the command line.

把照片和视频按 `年/日期_城市` 归档、按内容去重，并可对 Apple ProRAW 做预处理。同一份程序提供桌面 GUI 与命令行模式，支持 macOS、Windows、Linux。

## 功能

- **归档**：扫描源目录，读取拍摄时间与 GPS，反推城市，生成行动预览后移动/复制到 `目标/年/日期_城市`。
- **去重清理**：检查已有归档树，把内容重复或放错位置的文件移动到 `_deleted_dups/`，永不直接删除。
- **ProRAW 预处理**：识别 Apple ProRAW DNG，调用 Adobe DNG Converter，写入 darktable +3.7EV sidecar。
- 中文界面；可拖入或选择文件夹；执行前确认；执行中显示进度、当前文件、实时日志并可取消。
- 计划明细可按动作筛选、搜索，并导出 UTF-8 BOM CSV；命令行模式输出运行日志与 JSON 运行清单。
- 城市反推链路：高德 → 天地图 → Nominatim，支持持久缓存、代理直连分组与自动切换。

## 下载

发布版在 GitHub Releases 提供 macOS（arm64 / x86_64）、Windows、Linux 压缩包和 `SHA256SUMS.txt`。

### 首次打开

程序目前未签名：

- **macOS 15 及以后**：系统设置 → 隐私与安全性 → 找到被拦截的程序 → 「仍要打开」。  
  也可在终端执行 `xattr -dr com.apple.quarantine <路径>`。
- **较早 macOS**：右键程序 → 「打开」，再确认。
- **Windows**：SmartScreen 提示时点「更多信息」→「仍要运行」。
- **Linux**：给可执行文件加 `chmod +x` 后运行；GUI 需要 Wayland 或 X11。

## 命令行

```sh
photo_sort_city <源> <目标> [--dry-run] [--copy] [--infer-city [小时]] [--mtime] [--offline] [--dt-prep] [--dt-prep-mode replace|dt_ready]
photo_sort_city dedup <根目录> [--dry-run]
photo_sort_city dt-prep <根目录> [--dt-prep-mode replace|dt_ready]
photo_sort_city meta-dump <目录>
photo_sort_city --gui
photo_sort_city --version
```

命令行会按计划执行；`--dry-run` 先输出 `[动作] 源 -> 目标`，末尾输出汇总，不会改文件。
源目录在 `.photoslibrary` 内或所在卷只读时，程序强制使用复制模式，不从资料库或只读卷删除原件。

## 配置与隐私

配置文件位于系统配置目录（应用名 `photo-sort-city`），保存上一次目录、模式、选项和代理设置；GUI 退出时自动保存。设置对话框可保存地理编码 key，类 Unix 下含 key 的配置文件权限为 0600。也可以手动编辑配置文件。

地理编码 key 可写入配置文件、环境变量（`AMAP_KEY`、`TIANDITU_KEY`）或 shell 配置文件中的 `export ...=...`。高德与天地图需要各自申请 key；没有 key 时会尝试 Nominatim。

> **隐私提示**：开启地理编码时，照片中的 GPS 坐标会发送给高德、天地图或 Nominatim。天地图当前使用明文 HTTP，`tk` 和坐标不会在链路上加密。若不希望联网，请使用「离线模式」；程序仍会按日期归档。代理地址中的凭据不会写入日志或错误信息。

## 系统字体

GUI 优先使用 PingFang、Microsoft YaHei、Noto Sans CJK、文泉驿等系统中文字体。若全部找不到，界面会明确提示「未找到中文字体」。

## 赞助

- [GitHub Sponsors](https://github.com/sponsors/lf1707)
- [PayPal](https://paypal.me/lf1707)

「关于」对话框底部也会显示赞助入口。微信和支付宝收款码**不会打包进程序，也不会提交到仓库**。如果想在界面中显示收款码，请把以下两个图片文件放到系统配置目录的 `sponsors/` 子目录，然后重新启动应用：

- `wechat.png`
- `alipay.png`

常见路径：

- macOS：`~/Library/Application Support/lf1707.Photo-Sort-City/sponsors`
- Windows：`%APPDATA%\lf1707\Photo Sort City\config\sponsors`
- Linux：`~/.config/photosortcity/sponsors`

没有找到图片时，「关于」对话框会显示完整目录提示；图片存在时会显示缩略图，点击可放大。

## 许可证

[MIT](LICENSE)
