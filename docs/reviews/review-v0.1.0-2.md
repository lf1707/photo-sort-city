# Review v0.1.0 — 第 2 轮

日期:2026-12-07
审查者:Claude(审查 / 发布会话);另有一个独立审查 agent 通读了非 GUI 模块,其结论经 Claude 复核后并入本报告
对象:Codex 在 `dev` 工作区的实现(第 1 轮打回后,经 4 次续跑;Codex 的沙盒不允许写 `.git`,由 Claude 代为提交)
范围:除 GUI 外的全部模块。GUI 的 B37–B43 按约定留到第 3 轮。

## 结论:**通过本轮,进入第 3 轮(GUI)**

没有发现会丢文件、覆盖文件或泄漏密钥的路径。两个重要缺陷(F1、F2)和下面的次要项并入第 3 轮一起修。

## 我实际跑了什么

| 检查 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo clippy --all-targets --no-default-features -- -D warnings` | 通过 |
| `cargo test --all-features` / `--no-default-features` | 50 个测试通过 |
| `scripts/review/behavior_probe.sh` | 21 项全过(第 1 轮:15 项失败) |
| **`scripts/review/compare_meta.py`**(真实归档库,只读) | **1957 个文件全部一致**:主树 1754 个 + `Duplicates/` 下 203 个。第 1 轮只有 301 个一致 |
| **`scripts/review/parity_dryrun.py`**(与 Python 脚本对拍,在线地理编码) | **系统代理、直连两种模式都逐条一致**。覆盖带 GPS 的照片和视频、同名不同内容、同名同内容、内容重复、无拍摄时间;城市名与 Python 相同 |
| ProRAW 预处理(真实副本,临时目录) | 替换模式 3 个文件转换成功,原件进 `ProRAW_originals/`,结果可解码,sidecar 已写;再跑一次全部跳过;`dt_ready` 模式原树不动;转换器缺失时不动文件 |
| `APP_VERSION=v0.1.0-test` 构建 | `--version` 输出 `photo_sort_city v0.1.0-test` |
| Gitleaks(将要提交的 31 个文件) | 无泄漏 |
| `cargo audit` | 无漏洞 |

对拍过程中的两点说明:

- Rust 在**计划阶段**就给重复文件避让名字(`IMG_0694_1.HEIC`),Python 的 dry-run 会把两个源文件计划到同一路径(执行时才在磁盘上避让)。Rust 的做法更对,对拍脚本对此做了归一化。
- 我的对拍脚本自己出过几次错(路径解析),其中一次把临时文件建到了草稿目录,已清理,没有进入仓库。

## 第 1 轮阻塞项的状态

B1–B35、B44:**已修复**(B33 已由真实副本实测确认)。B45(测试):部分——单元测试已覆盖主要分支,仍没有 `tests/` 集成测试、中文/空格/长路径用例、完整的代理矩阵。B46(README):部分——仍写着「可保存上一次目录」,实际还没有任何地方保存。B47:**未修**(`CONTRIBUTING.md:12` 仍写 `.cargo-home`)。B29:部分——配置字段齐全,但 `save_settings` 没有调用方,属于 GUI 轮。

## 第 3 轮必须处理

### 重要

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| F1 | `src/scan.rs:48-68`(`skip_dir`) | 「跳过目标根下本工具管理的目录」靠 `path.starts_with(target)` 的**字符串比较**,目标路径写法不同就失效。原地整理时若目标写成 `Sort` 而不是 `./Sort`,`ProRAW_originals/`、`dt_ready/`、`Duplicates/` 里的文件会被当成普通照片重新归档——备份被打散,「已转换」的判定下一次也失效 | Claude 复现:`photo_sort_city . Sort --dry-run --offline --mtime` 把三个管理目录下的文件全部列为 `[归档]`;写成 `./Sort` 则正常跳过 |
| F2 | `src/cli.rs:306-331`、`47-50` | 非 dry-run 的命令行运行**不输出任何失败明细**:逐文件失败只写进日志文件,而日志路径不打印。移动 1000 个文件失败 3 个时,终端什么都不显示,退出码 1。另外所有文件都已移动后,若运行清单写失败,`run_plan` 返回 `Err`,用户看到的是一次「失败」的运行 | 读码 |

### 次要

| # | 位置 | 问题 |
|---|---|---|
| F3 | `src/exec.rs:250-266`、`src/plan.rs:104` | 规格要求的「源在只读卷时强制复制」没有实现:锁定 SD 卡上移动会复制成功后删源失败,再把副本删掉,每个文件都计为失败。不丢数据,但归档结果为空 |
| F4 | `src/dtprep.rs` | (a) 替换已成功但 sidecar 写失败时计为「失败」;(b) `?` 出错路径会把装有完整转换结果的隐藏临时目录留在输出目录里;(c) 转换器不存在时没有前置检查,每个文件各报一次 `No such file or directory`,不提转换器路径 |
| F5 | `src/exec.rs:269-289` | 复制中途出错(磁盘满等)或 Ctrl-C 时,目标旁的 `photo_sort_city.tmp-<pid>-<n>` 不会被清理 |
| F6 | `src/exec.rs:226-233` | 照片已移动后 sidecar 出错,整个动作被标为失败 |
| F7 | `src/geocode.rs:334-357` | Nominatim 的 `"city": ""` 会让 `Some("")` 短路整条键名链,并把空城市缓存为成功 |
| F8 | `src/geocode.rs:223-229` | 天地图限流重试前应等 0.5 秒,现在是 0.3 秒 |
| F9 | `src/geocode.rs:83-109` | 代理地址格式错误(如缺 scheme)被当成传输失败静默吞掉,用户得不到任何提示 |
| F10 | `src/geocode.rs:472-482` | `mask_proxy` 只处理带 scheme 的地址;`user:pass@host` 会显示成 `***@pass@host` |
| F11 | `src/geocode.rs:496-541` | 只剩后缀的城市名(「市」)被保留;`COM1.txt` 式保留名未识别(实际因为城市名总跟在日期后面,这两条基本走不到) |
| F12 | `src/cli.rs:131-139` | `--infer-city 1.5` 不再被接受(Python 允许小数),会变成位置参数报错 |
| F13 | `src/cli.rs`、`src/pipeline.rs:38-49` | `--sidecars`、`--copy`、`--mtime`、`--infer-city N` 在 `dedup`、`dt-prep`、`meta-dump` 上被接受但无效;清理模式的反推小时数写死 12 |
| F14 | `src/cli.rs:374-383` | dry-run 输出没有汇总计数,不说明是移动还是复制,`[跳过]` 不区分「无拍摄时间」和「读取/哈希失败」 |
| F15 | `src/cli.rs:281-287` | 归档后 `--dt-prep` 的结果不打印;源为空且目标不存在时报「目录不存在」 |
| F16 | `src/plan.rs:238-242` | 清理模式对「已在位置上的文件」也登记哈希(Python 不登记)。Rust 的行为更好,但不在规格的刻意差异表里,要补记 |
| F17 | `src/plan.rs:332-335` | `strip_prefix` 失败时回退成绝对路径,会变成一次「成功的空操作」;应改成报错 |
| F18 | `src/scan.rs:22-25` | 读不了的子目录被静默跳过;符号链接的媒体文件被跳过(Python 会跟随) |
| F19 | `src/pipeline.rs:102-120` | 有 GPS 但无时间的照片也会被拿去地理编码(Python 会跳过);缓存目录不可写时整个运行中止 |
| F20 | `src/config.rs:152-163`、`206-228` | (a) `save_settings` 没有调用方;接上之后要给含 key 的文件设 0600;(b) `export AMAP_KEY=abc # comment` 会把注释一起当成 key |
| F22 | `src/plan.rs:104` | `plan_archive` 的 `_source` 参数从未使用 |

Claude 在对拍时另外发现的:

| # | 位置 | 问题 |
|---|---|---|
| F23 | `src/cli.rs`(`print_plan`) | 输出里的路径是相对「源和目标的公共父目录」的相对路径,不是相对当前目录。脚本消费这份输出时无法解析。应输出绝对路径,或用户给出的原样路径 |
| F24 | `src/dtprep.rs:58-66` | 转换器路径不存在时输出「转换 0 项,跳过 N 项」且退出码 0(Claude 实测) |
| F25 | `docs/handoff/handoff-v0.1.0.md`「已知不工作」 | 「HDRHeadroom 为 0 的 Apple DNG 每次运行都会被再次转换」**不成立**:实测转换后该值消失,第二次运行全部跳过。请删掉这条 |
| B47 | `CONTRIBUTING.md:12` | 仍写着依赖会进仓库根目录的 `.cargo-home`,第 1 轮就指出过 |

### 观察到的行为(不算缺陷,验收时知道即可)

- 地理编码服务不可用(或离线模式)时做原地重跑,会把照片从 `日期_城市/` 挪到 `日期/`。Python 也一样。
- 天地图是明文 HTTP,`tk` 和坐标在链路上不加密(规格和 Python 都是这个地址)。README 的隐私说明应提一句。
- Windows 上 `fs::rename` 会替换已存在的目标,所以执行器和 dtprep 里的 `exists()` 检查是那边唯一的防覆盖保障——它们在每条路径上都在。

## 给 Codex 的说明(第 3 轮)

1. 本轮的主任务是 GUI(第 1 轮报告的 B37–B43,规格见交接稿第 10 节),同时把上面 F1–F25 和 B47 修掉。F1、F2、F23、F24 优先。
2. F1 的修法:把目标目录规范化后按目录身份比较(`same-file` 或 `fs::canonicalize` 后比较路径组件),不要比字符串。配一个测试:源和目标写成不同形式(`.` + `Sort`、`./Sort`、绝对路径、带尾斜杠)时管理目录都必须被跳过。
3. 修完后自己跑 `scripts/review/` 下的三个脚本(`behavior_probe.sh`、`compare_meta.py`、`parity_dryrun.py`)。后两个需要真实照片库,Codex 不能碰,所以只需保证 `behavior_probe.sh` 全绿、并且不要改动 `meta.rs` 的解析逻辑。
