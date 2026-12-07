# handoff — photo-sort-city v0.1.0

日期：2026-12-07
状态：**第 2 轮第四次续跑完成，等待 Claude 提交 `dev`、推送并复审**

## 已实现并验证

以下命令都在本机 macOS arm64 / rustc 1.100.1 实际运行并看到结果：

| 命令 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --offline --all-targets --all-features -- -D warnings` | PASS |
| `cargo clippy --offline --all-targets --no-default-features -- -D warnings` | PASS |
| `cargo test --offline --all-features` | PASS，49 tests / 0 failed / 0 ignored |
| `cargo test --offline --no-default-features` | PASS，49 tests / 0 failed / 0 ignored |
| `cargo build --release --offline --no-default-features` | PASS |
| `cargo build --release --offline` | PASS |
| `APP_VERSION=0.1.0-rc1 cargo build --release --offline && ./target/release/photo_sort_city --version` | PASS，输出 `photo_sort_city 0.1.0-rc1`；随后重建默认版输出 `photo_sort_city 0.1.0` |
| `./target/release/photo_sort_city --help` | PASS，输出三种子命令用法 |
| `scripts/review/behavior_probe.sh target/release/photo_sort_city` | PASS，21 passed / 0 failed；仅使用脚本生成的临时文件 |
| `git diff --check` | PASS |

实现内容：

- CLI：无参数进 GUI、`--gui` 不再被当作 `--help`；归档位置参数解析正确；配置、环境变量与 shell 配置里的 key 会生效；`APP_VERSION` 覆盖版本；`meta-dump` 逐文件容错且时间输出 `YYYY-MM-DDTHH:MM:SS`。
- 元数据：EXIF 时间 / GPS / Make；IFD0 中的 Leica `DateTimeOriginal`；PNG `eXIf` 与 WebP `EXIF`；Apple MakerNote 的无 TIFF 头布局（`Apple iOS\0` + 私有 2 字节 + 字节序 + IFD，`HDRHeadroom` 为 tag `0x0021` / SRATIONAL / out-of-line 偏移）；Adobe DNG Converter 产物中 IFD0 `DNGPrivateData`（tag `0xc634`，type BYTE/UNDEFINED）内的 `Adobe\0` + `MakN` 块；`MakN` 内容先有 8 字节 Adobe 头，解析时在前 16 字节内查找 `Apple iOS\0` 起点后复用同一 Apple MakerNote 解析函数；QuickTime 非 FullBox `meta`、`keys` / `ilst`（真实 `mdta` 条目没有键名长度字段）、64 位 `mdat` 跳过、`creationdate` / ISO6709 / Make / Model；非 Apple MP4 的 `mvhd` v0/v1 与 `©day` UTC 转本机时间，`mvhd` 的 1904 epoch 转换为减去 2,082,844,800 秒。
- 归档 / 清理：配置化 key；持久化地理编码缓存；`Duplicates/年/日期_城市#dup`；重名冲突不覆盖；清理重名使用哈希前 6 位；mtime 使用本地时间；扫描顺序稳定；计划核心通过 `PlanFileStore` 注入，离线开关生效。
- 地理编码 / 代理：高德与天地图 status 整数；天地图 `result.addressComponent` 与 `nation`；直连调用 `no_proxy()`；分组覆盖、自动切换、限速、重试、客户端复用；`postStr` 百分号编码；城市名与 Windows 保留名清理。
- 执行：文件间取消、进度回调、日志与 JSON 运行清单；同卷优先 `rename`；复制保留 mtime；不静默覆盖；sidecar 按完整文件名随迁且不覆盖已有文件。日志目录不可写时回退临时目录，避免运行前失败。
- ProRAW：按 Apple Make + `HDRHeadroom` 判定，同时覆盖原始 ProRAW 的 MakerNote 与 Adobe 转换后 DNG 的 `DNGPrivateData` 来源；转换临时目录放在输出父目录，避免跨卷；replace 模式先备份原件、失败时尝试恢复；单个失败计数并继续；测试夹具按真实 MakN 布局包含 8 字节 Adobe 头，覆盖 MM / II 与截断、越界长度，并把 SRATIONAL 值放在相对 `Apple iOS\0` 起点的偏移处。
- 文档：README 只描述当前已实现行为；CONTRIBUTING 不再描述沙盒专属 `.cargo-home` 路径。

## 未实现

- GUI 设置界面：key 输入、代理配置、测试连接、选项持久化写入。
- GUI 拖拽、执行前确认、明细筛选 / 搜索 / CSV 导出、执行进度条与日志区。
- GUI 文件夹选择仍在 UI 线程等待返回，存在阻塞风险。
- GUI ProRAW 页签按约定显示「下一轮」，本轮不执行任何操作。
- Codex 本轮仍未接触真实归档库；Claude 已完成真实库对拍，视频与 HEIC/JPEG 均一致，本轮按 Claude 逐字节核实的配方修正 Adobe 转换 DNG 的 `DNGPrivateData` `MakN` 布局，最终仍需 Claude 复跑 `scripts/review/compare_meta.py` 确认。
- Windows / Linux 本机验证未运行，等待三平台 CI。

## 已知不工作

- `HDRHeadroom` 为 0 的 Apple DNG 每次运行都会被再次转换（与 Python 行为相同）；是否继续按现有去重流程留给验收时决定。
- GUI ProRAW 页签不调用预处理执行器；这是本轮明确的下一轮项，不是静默失败。
- GUI 设置按钮只显示下一轮说明，没有可编辑设置表单。
- GUI 未持久化用户修改后的目录与选项；目前只读取配置。
- 无显示环境运行 `--gui` 会返回错误并提示需要交互式终端；这不是本轮可验证的 GUI 行为。

## 风险

- QuickTime `keys` 条目、`mvhd` 1904 epoch 换算与 Apple MakerNote / `DNGPrivateData` `HDRHeadroom` 布局已按 Claude 逐字节核实的真实样例修正，并用合成夹具覆盖；最终一致性仍依赖 Claude 复跑真实归档库对拍。
- `©day` / `mvhd` 按规格使用本机时区换算，跨时区机器上的期望值会随系统时区变化。
- GUI 文件选择阻塞和设置缺失是下一轮必须处理的风险；命令行路径不受影响。

## 回滚点

- 本轮改动尚未提交；当前 `dev` 基线为 `422632426c3f8f6e80d6adc6f664e59895915e28`。
- 未发布 tag，未创建 Release；如本轮被拒绝，回滚方式是丢弃本轮未提交改动，不移动任何已发布对象。

## 提交 / CI（由 Claude 补）

- 最终 dev SHA：待提交。
- CI run：待推送后填写。
