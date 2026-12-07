# Review v0.1.0 — 第 1 轮

日期:2026-12-07
审查者:Claude(审查 / 发布会话)
对象:Codex 在 `dev` 工作区的实现(审查时尚未提交,全部为暂存状态;Codex 的沙盒不允许写 `.git`)
规格:`docs/plans/v0.1.0-codex-handoff.md`

## 结论:**打回**

这一轮的实现是一个骨架,不是可交付的 v0.1.0。核心路径上有多处「完全不工作」:

- 归档命令行无法执行(任何 `photo_sort_city <源> <目标>` 都报参数错误);
- GPS 坐标一个都读不出来,视频时间全部缺失,ProRAW 判定字段全部缺失;
- 高德、天地图、Nominatim 的 key 从未被读取;高德和天地图的响应解析对真实响应恒返回空;
- GUI 没有拖拽、没有设置界面、没有取消、没有执行前确认;「ProRAW 预处理」页签实际执行的是去重清理。

Codex 的交接记录写的是「本地实现与验证已完成」,并把 13 个测试通过列为证据。这 13 个测试没有覆盖上述任何一条路径,
且其中一个测试是空断言。**下一轮的交接记录必须如实区分「已实现并验证」「未实现」「已知不工作」。**

## 我实际跑了什么

| 检查 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 |
| `cargo clippy --all-targets --no-default-features -- -D warnings` | 有 1 条 manifest 警告(关掉 `gui` 后 `open` 依赖未使用) |
| `cargo test --all-features` / `--no-default-features` | 13 个测试通过 |
| `cargo audit` | 无漏洞;4 条 unmaintained 警告(chrono、zbus_names、zvariant、zvariant_derive,均为传递依赖) |
| `scripts/review/behavior_probe.sh`(合成文件,临时目录) | **21 项里 15 项失败** |
| `scripts/review/compare_meta.py`(真实归档库 1754 个文件对比 exiftool,只读) | **只有 301 个一致,1453 个不一致** |
| 高德 / 天地图在线响应结构(真实 key,未打印) | 两家的 `status` 都是**整数**,不是字符串 |
| ProRAW 预处理(2 个真实 ProRAW 的副本,临时目录) | 「转换 0 项」——没有任何文件被处理 |
| GUI 启动 | 能启动、窗口标题正确、顶栏中文正常显示;其余见阻塞项 |
| 公开仓库卫生 | 无个人路径、无密钥、无真实 GPS 样本;`unsafe` 为零;lock 文件里没有 OpenSSL |

## 阻塞项(必须全部修复才能进入下一轮审查)

### 命令行

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B1 | `src/cli.rs:73-74`、`143-146` | `parse` 把 `args[0]`(源目录)当作子命令名消费掉,归档模式永远只剩一个位置参数 → **归档命令行完全不可用** | 探针 K;直接运行报「参数错误:归档模式需要源目录和目标目录」 |
| B2 | `src/cli.rs:18-21` | `--gui` 被当成 `--help`,打印用法后退出 | 探针 H |
| B3 | `src/cli.rs:22-23` | 配置读出来后 `let _ = settings;` 直接丢弃 | 读码 |
| B4 | `src/cli.rs:37-39` + `src/build.rs` | `app_version()` 恒返回 `CARGO_PKG_VERSION`,`APP_VERSION` 没有被使用;发布工作流的版本校验会失败 | 读码;`--version` 输出 `photo_sort_city 0.1.0` |
| B5 | `src/cli.rs:181-182` | `meta-dump` 遇到第一个读不了的文件就 `?` 中止,整份输出丢失 | 读码 |

### 元数据(`src/meta.rs`)——城市归档的前提

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B6 | `meta.rs:77-110` | GPS 通过 `display_value().to_string()` 再拆字符串解析,实际对所有文件都返回空 | 对比结果:834 个有 GPS 的文件 **834 个**为空(DNG 506、HEIC 171、MOV 143、JPEG 14) |
| B7 | `meta.rs:44-45`、`239-266` | 视频只被标记了来源,`creationdate`、`location.ISO6709`、`©day`、`mvhd` 的时间**一个都没有解析**;`parse_mvhd` 是空壳(读一个 u32 丢掉) | 对比结果:144 个 MOV + 1 个 MP4 时间全部为空,GPS 143 个为空,Make 143 个为空 |
| B8 | `meta.rs:150-184` | MakerNote 只认类型 11(FLOAT)且恒按小端读;真实文件是另一种类型/字节序 → `HDRHeadroom` 恒为空 | 对比结果:673 个应有值的文件 **673 个**为空(DNG 506、HEIC 152、JPEG 15) |
| B9 | `meta.rs:56` | 时间只在 ExifIFD(`0x9003`)和 ModifyDate(`0x0132`)里找;Leica 把 `DateTimeOriginal` 放在 IFD0 | 对比结果:613 个 DNG 时间为空,例:`L9956663.DNG` 的 IFD0 有 `DateTimeOriginal` |
| B10 | `meta.rs:46-51` | WebP 的 `EXIF` 块、PNG 的 `eXIf` 块没有实现;HEIC 是否走得通没有证据 | 读码 |
| B11 | `meta.rs:198-200` | `parse_quicktime` 把整个视频文件读进内存(几百 MB 到几 GB) | 读码 |
| B12 | `cli.rs:184` | `meta-dump` 的 `datetime` 输出用空格分隔,规格是 `YYYY-MM-DDTHH:MM:SS` | 对比结果:745 个文件 |

### 归档 / 清理计划(`src/plan.rs`)

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B13 | `plan.rs:70`、`161` | 计划里用的是 `config::Settings::default()`,**key 从未被读取**,高德和天地图永远不会被调用 | 读码 |
| B14 | `plan.rs:134-135` | 「重名冲突」分支只改了动作类型,目标路径仍是原目标 → 执行时被「拒绝覆盖」挡下,冲突文件永远归不了档 | 探针 A:`失败:…目标已存在,拒绝覆盖`,源文件留在原地,`Duplicates/` 为空 |
| B15 | `plan.rs:128`、`132`、`306-314` | 重复文件的目录是 `Duplicates/年/日期_城市/`,少了 `#dup` 后缀,与 Python 不一致 | 探针 A |
| B16 | `plan.rs:217` | 清理模式的改名后缀用了完整 64 位哈希,规格是前 6 位 | 探针 G:`occupied__438102bf…2f7da.jpg` |
| B17 | `plan.rs:335-349` | 修改时间按 UTC 取,不是本地时间;东八区 0 点到 8 点的文件会归到前一天 | 探针 E:本地 03:00 的文件进了 `2026-02-28` |
| B18 | `src/scan.rs:14-26` | 遍历顺序没有排序,「谁是第一份、谁进 Duplicates」取决于文件系统返回顺序 | 探针 I:顺序是 `dup_6, dup_7, dup_5, …` |
| B19 | `plan.rs:71`、`80` | 地理编码缓存只在内存里,没有持久化;没有限速 | 读码 |
| B20 | `plan.rs:55-149` | `plan.rs` 直接读写文件系统和网络(遍历、哈希、`exists`、地理编码),不是规格要求的纯函数;测试因此依赖真实时间和文件系统 | 读码 |
| B21 | `plan.rs:239-255` | 清理模式:有 GPS 的照片靠「时间戳相等」去时间线里找城市(同一秒两张照片会串);无 GPS 时小时数写死 12;没有离线开关 | 读码 |

### 地理编码与代理(`src/geocode.rs`)

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B22 | `geocode.rs:26` | 高德 `status` 用 `as_str()` 比较;**线上返回的是整数 `1`** → 恒返回空 | 在线响应:`'status': 1`(int) |
| B23 | `geocode.rs:43-50` | 天地图同样的问题;而且读的是 `result.city` / `result.province`,真实结构是 `result.addressComponent.{city,province}`,国家字段叫 `nation` | 在线响应:`'status': 0`,`result` 的键是 `addressComponent / formatted_address / location` |
| B24 | `geocode.rs:150-166` | 「直连」没有调用 `ClientBuilder::no_proxy()`。reqwest 默认自动采用系统代理和环境变量代理,所以**直连模式实际上会走代理** | reqwest 0.13.5 源码 `client.rs:310`(`auto_sys_proxy: true`)、`:417`、`:1436` |
| B25 | `geocode.rs:105-113` | 分组覆盖选「强制代理」而全局是直连时,变成「自定义代理 + 空地址」,结果是直连 | 读码 |
| B26 | `geocode.rs:16-18` | 没有线路故障自动切换(`auto_failover` 字段没人读);没有天地图限流重试;没有限速;每个请求新建一个客户端 | 读码 |
| B27 | `geocode.rs:139` | `postStr` 直接拼进 URL,没有百分号编码(含 `{` `"` `,`) | 读码 |
| B28 | `geocode.rs:181-198` | 城市名没有处理 Windows 保留设备名(`CON`、`NUL`、`COM1` 等) | 读码 |
| B29 | `src/config.rs:48-68` | 配置只有 key 和代理;没有上次目录、没有选项默认值;没有从环境变量 / shell 配置查 key;文件损坏的标志被丢弃 | 读码 |

### 执行(`src/exec.rs`)

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B30 | `exec.rs:4-17` | 没有取消、没有进度、没有日志、没有运行清单 | 读码 |
| B31 | `exec.rs:52-60` | sidecar 在移动模式下也只是**复制**,原件留在原地;`with_extension("xmp")` 找的是 `IMG.xmp` 而不是 `IMG.dng.xmp`;复制前不检查目标是否已存在 | 探针 F |
| B32 | `exec.rs:42-51` | 移动永远是「复制 + 删除」,同卷也不用 `rename`;几十 GB 的 DNG 会非常慢 | 读码 |

### ProRAW 预处理(`src/dtprep.rs`)

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B33 | `dtprep.rs:76` | 依赖 `hdr_headroom`,而它恒为空(B8)→ **真实文件一个都不会被处理** | 2 个真实 ProRAW 副本:「转换 0 项」 |
| B34 | `dtprep.rs:84`、`109-111` | 转换输出放在系统临时目录(系统卷)。目标是存储卡或外置盘时,`rename(converted, output)` 跨卷失败——而此时**原件已经被挪到备份目录**,原位置是空的;随后 `?` 让整个循环中止 | 读码 |
| B35 | `dtprep.rs:86-91`、`109`、`111` | 转换器不存在或单步出错时直接 `?` 中止全部,而不是计入失败继续 | 读码 |

### GUI(`src/gui/app.rs`)

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B36 | `app.rs:234` | **「ProRAW 预处理」页签调用的是 `build_dedup`**,用户点「执行」跑的是去重清理——会把文件挪进 `_deleted_dups/`。这是错误操作,有数据风险 | 读码 |
| B37 | 全仓库 | **没有拖拽**:`dropped_files` / `hovered_files` 没有任何引用 | `grep -rn dropped_files src` 无结果 |
| B38 | `app.rs:171-172`、`249` | 取消按钮只置了一个标志,`run_plan` 不接收它,**取消无效** | 读码 |
| B39 | `app.rs:98-100`、`228`、`113-120` | 「设置」按钮只显示一句「设置可在配置文件中修改」:没有 key 输入、没有代理配置、没有测试连接;代理设置恒为默认值;状态条写死「代理:system」「地理编码:可联网」 | 读码 |
| B40 | `app.rs:181-185` | 执行前没有确认对话框 | 读码 |
| B41 | `app.rs:261-274` | 文件夹选择框在 UI 线程上 `recv()` 阻塞 | 读码 |
| B42 | `app.rs:160` | 明细只显示前 500 条;没有筛选、搜索、CSV 导出;汇总缺重复数和重名冲突数;没有进度条和日志 | 读码 |
| B43 | `app.rs:44-65` | 上次目录和选项不持久化 | 读码 |

### 工程规则

| # | 位置 | 问题 | 证据 |
|---|---|---|---|
| B44 | `src/strings.rs` 及各处 | 界面文案只有 4 条在 `strings.rs`,`gui/app.rs` 23 条、`cli.rs` 12 条、`plan.rs` 14 条等仍散落在代码里,违反 AGENTS.md | grep |
| B45 | `src/plan.rs:363-506`、`src/plan_test_helper.rs` | 测试远少于规格第 17 节的要求;`cancel_tests` 是空断言;`expected_dir()` 用当前时间,跨零点会飘;没有 `tests/` 集成测试;地理编码、代理、QuickTime、取消、sidecar 都没有测试 | 读码 |
| B46 | `README.md:12-13` | 写了「可取消」「运行日志与 JSON 运行清单」「代理直连分组与自动切换」「key 可来自 shell 配置文件」,这些都没有实现 | 读码 |
| B47 | `CONTRIBUTING.md` | 「本地依赖会进入仓库根目录 `.cargo-home`」只对沙盒里的代理成立,普通贡献者不是这样 | 读码 |

## 次要项(不阻塞,本轮可顺手修)

- `Cargo.toml`:`open` 只被 GUI 用,应放进 `gui` feature 的依赖里。
- `src/plan.rs:303`:`unique_name` 末尾的 `unreachable!()`,换成有上限的循环加明确错误更稳妥。
- `src/plan.rs:105`:Python 对「有 GPS 但没查到城市」的照片也会做城市反推,这里只对无 GPS 的做。
- `src/dtprep.rs`:`dt_ready` 模式用 `rename` 直接覆盖已存在的输出;规格是不静默覆盖。
- 字体候选里没有 `/System/Library/AssetsV2/com_apple_MobileAsset_Font8/*/AssetData/PingFang.ttc`(这台机器上 PingFang 在那里;目前靠 Hiragino 兜底才显示正常)。

## 给 Codex 的说明

1. 规格里有一处是我写错了,已更正:高德和天地图的 `status` 在线上是**整数**,比较前要转成字符串。见交接稿的「审查后补充」。
2. 下一轮请按模块分批交付,每批自己先跑对应的门槛,过了再往下:
   - 元数据 + 命令行:`scripts/review/behavior_probe.sh` 全绿,`scripts/review/compare_meta.py` 一致率达到 100%(差异逐个有解释);
   - 地理编码:用真实响应形状的固定样本测全部分支;
   - 计划与执行:归档、清理四个分支各有断言目标路径的测试,取消后重扫有测试;
   - ProRAW:用合成 DNG(代码写入 Make 和 MakerNote)测判定和去向;
   - GUI:逐条对照交接稿第 10 节。
3. 不要用「骨架已搭好」的状态交付整版。做不到的部分写进「未实现」。

## 复现方式

```sh
cargo build --release
scripts/review/behavior_probe.sh target/release/photo_sort_city
scripts/review/compare_meta.py target/release/photo_sort_city <一个真实照片目录>   # 只读
```
