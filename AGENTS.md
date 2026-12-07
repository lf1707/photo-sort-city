# AGENTS.md — photo-sort-city 代理协作边界

本文件对在此 repo 工作的所有 AI 会话(Codex / Claude Code)生效,冲突时以本文件为准。
完整流程见 `docs/development-release-workflow.md`;实现规格见 `docs/plans/`。

## 项目一句话

把照片/视频按 `年/日期_城市` 归档并按 SHA256 去重的跨平台桌面程序(Rust + egui),
同一二进制带命令行模式。macOS / Windows / Linux,GitHub 公开仓库,MIT。

## 分工(不可协商)

| | Codex — 开发会话 | Claude — 审查 / 发布会话 |
|---|---|---|
| 写代码 | ✅ | ❌ 不改应用源码、测试、依赖 |
| 审查 | ❌ 不自批 | ✅ 独立审查 + 自己跑验证 |
| `dev` 上的内容 | ✅ 独占:所有代码和文档改动都由 Codex 写 | ❌ 不改内容 |
| 提交 / 推送 `dev` | 手动会话:✅ 自己提交<br>沙盒里的自动会话:❌ 做不到(沙盒不许写 `.git`) | 自动会话:✅ **代为执行**纯机械的 `git add` / `git commit` / `git push origin dev`,并把 CI 结果反馈给 Codex |
| 推 `main` / 打 tag / 发 Release | ❌ | ✅ 独占 |
| 发布闸门 | — | **必须拿到用户的验收授权**才能打正式 tag |

### Codex 可以写

`src/` `tests/` `Cargo.toml` `Cargo.lock` `build.rs` `rust-toolchain.toml` `rustfmt.toml`
`assets/` `README.md` `SECURITY.md` `CONTRIBUTING.md`,以及自己的交接记录
`docs/handoff/handoff-vX.Y.Z.md`。

### Claude 可以写

`AGENTS.md` `LICENSE` `.github/` `scripts/release_*` `scripts/review/` `packaging/` `reference/`
`docs/`(交接稿、审查报告、发布记录)。

`scripts/review/` 里的脚本是审查用的行为探针,Codex 交付前也要自己跑(见交接稿「审查后补充」)。

超出各自范围的改动需要先在 issue/交接记录里提出,由对方落地。

## Codex 的工作流

1. 从 `dev` 开始工作(`git switch dev`;首次则 `git switch -c dev`)。
2. 按 `docs/plans/v0.1.0-codex-handoff.md` 实现,每个逻辑单元一个 commit,带测试
   (沙盒里的自动会话无法 commit,则按逻辑单元整理好改动,由 Claude 代为提交)。
3. 交付前先跑 `scripts/review/behavior_probe.sh`,全绿才算做完。
4. 本地验证矩阵全绿(见交接稿「验证矩阵」)。
5. 把改动留在 `dev` 工作区。
   - 手动会话(能写 `.git`):自己 `git commit`、`git push origin dev`,等 `dev` 上的 CI 全绿。
   - 自动会话(`codex exec`,沙盒不许写 `.git`):**不要尝试提交或推送**,也不要反复申请提权。
     写完交接记录后停下;Claude 代为提交、推送并把 CI 结果反馈给你,CI 红了就修到绿。
6. 写 `docs/handoff/handoff-vX.Y.Z.md`:改动摘要、测试证据、已知差距、风险、回滚点
   (dev SHA 和 CI 链接由提交的人补)。
7. 停下,通知 Claude。**到此为止。**

### Codex 禁止

- `git push origin main`、创建/移动/删除 tag、创建 GitHub Release、改分支保护。
- 在 CI 红的情况下声明完成;`test.skip`、`#[ignore]`、`todo!()`、`unimplemented!()`、
  占位实现当作进度。
- 把没真正运行过的路径写成「已实现」。交接记录必须分三栏:**已实现并验证 / 未实现 / 已知不工作**;
  「验证」指实际跑过命令并看到结果,不是编译通过。
- 为了让测试过而改小断言或删测试;测试坏了修测试来源,不 skip。
- 提交任何密钥、真实照片、真实 GPS 坐标、个人绝对路径(见下「公开仓库卫生」)。
- 任何会触碰到用户真实照片库的操作:测试和示例只准用临时目录里代码合成的文件。
- 在日志、panic 信息、错误信息里输出 key 或代理地址里的凭据。

## Claude 的工作流

1. 收到 handoff 后独立审查:规格逐条对照 diff + 自己跑全部验证(不信自述)。
2. 审查结论写 `docs/reviews/review-vX.Y.Z-N.md`,阻塞项打回 Codex(附 file:line 依据)。
3. 通过后本机构建 RC 交给用户验收。
4. **用户明确授权后**:`dev` fast-forward 到 `main` → 推 → main CI 绿 →
   打不可变 tag → 等 `release` 工作流 → 核对产物与校验和 → 发 Release → 写发布记录。

## 公开仓库卫生(硬性要求)

这是公开仓库,推送前自查:

- 不出现个人绝对路径(如 `/Users/<name>/...`)、主机名、内网地址;测试用 `tempfile`。
- 不提交照片、视频、真实 GPS 坐标样本;EXIF/QuickTime 夹具一律代码合成。
- 不提交 key。地理编码 key 只从本机配置文件、环境变量或 shell 配置读取。
- 代码标识符与注释用英文;界面文案用中文并集中在 `src/strings.rs`。

## 工程规则

- 验证后再声称完成;提交信息说清「为什么」。
- `cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings`、
  `cargo test` 在 macOS / Linux / Windows 上都要过(以 CI 三平台为准)。
- 不引入 OpenSSL(用 rustls),不写 `unsafe`(确需时先在交接记录里说明理由)。
- GUI 在 `gui` feature 后面(默认开启);核心逻辑不依赖 GUI,关掉 feature 仍可
  编译并跑命令行。单元测试不得需要显示器或网络。
- 依赖尽量少而主流;`Cargo.lock` 必须提交。

## 版本与发布物

- 版本号 = tag(`vX.Y.Z`)。`build.rs` 读环境变量 `APP_VERSION`,没有则回退到
  `Cargo.toml` 的版本;`--version` 和「关于」对话框都要能看到。
- 发布物由 `.github/workflows/release.yml` 产出:macOS(arm64 / x86_64)、Windows、
  Linux 三平台压缩包 + `SHA256SUMS.txt`。不签名(首版),README 写明首次打开方法。
- 已发布的 tag 不移动、不复用;有问题出新 patch。
