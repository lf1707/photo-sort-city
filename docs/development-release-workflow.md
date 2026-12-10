# Development, Review, and Release Workflow

权威流程文档。摘要与硬约束在 `AGENTS.md`,冲突时以 `AGENTS.md` 为准。
本流程由 nurse-scheduler 的分权发布流程改造而来:没有服务器部署,「发布」=
构建三平台安装包并发 GitHub Release;另外多一道**用户验收授权**闸门。

## 角色

| 角色 | 职责 |
|---|---|
| **Codex**(开发会话) | 实现规格、写测试、本地验证、推 `dev`、等 dev CI 绿、写交接记录,然后停 |
| **Claude**(审查 / 发布会话) | 独立审查、自己跑验证、打回或放行、出 RC、在用户授权后 tag + 发布 + 写发布记录 |
| **用户** | 验收测试 RC,**明确授权**后才能正式发布 |

## 分支与引用所有权

Git 引用是单一所有者的动作:

- **`dev` 上的内容**:Codex 独占(所有代码和文档改动都由 Codex 写;Claude 不改内容)。
- **`dev` 的提交与推送**:手动 Codex 会话自己提交推送。`codex exec` 自动会话运行在沙盒里,
  沙盒不允许写 `.git`,所以由 Claude **代为执行纯机械的** `git add` / `git commit` /
  `git push origin dev`(不改任何内容),并把 CI 结果反馈给 Codex。这是一条成文的例外,
  不改变「内容归 Codex」的所有权。
- **`main`、所有 tag、GitHub Release**:Claude 独占。Codex 不得推送、创建、移动、删除。
- Claude 不修改应用源码;审查发现的问题一律打回 Codex 修。

## 开发流程(Codex)

1. 在 `dev` 上按 `docs/plans/<version>-codex-handoff.md` 实现,每个逻辑单元一个 commit,带测试。
2. 本地验证矩阵(见交接稿)全绿;`scripts/review/behavior_probe.sh` 全绿。
3. 手动会话:`git push origin dev`,等 `ci` 工作流在 `dev` 上全绿。红了就修,不绕过。
   自动会话(`codex exec`,沙盒内):改动留在工作区,由 Claude 代为提交推送并回报 CI 结果。
4. 写 `docs/handoff/handoff-vX.Y.Z.md` 并推到 `dev`。
5. 通知 Claude,停止。

## 审查流程(Claude)

收到交接记录后,Claude 独立完成以下各项,**不采信 Codex 的自述**:

1. **规格对照**:逐条核对 `dev` 相对 `main` 的 diff 是否符合交接稿。
2. **机械检查**:`fmt --check`、`clippy -D warnings`、全量测试(本机 + CI 三平台)、
   `cargo audit`、Gitleaks。
3. **独立验证**(按交接稿列出的事项自己跑):
   - `meta-dump` 与 exiftool 对一个真实归档库逐文件比对时间、GPS、Make、HDRHeadroom;
   - 把含重复与同名冲突的样本拷到临时目录,Python `--dry-run` 与 Rust `--dry-run` 逐行对拍;
   - 在临时目录里跑执行测试(移动 / 复制 / 取消后重扫 / ProRAW 替换),做哈希对账;
   - 地理编码三家在线冒烟与代理模式切换;
   - GUI 实际拖入目录、出计划、执行、取消、重启后配置仍在。
4. **公开仓库卫生**:无个人路径、无真实照片或 GPS 样本、无 key;`unsafe` 为零;
   无 TODO / stub / 被 ignore 的测试。
5. 结论写入 `docs/reviews/review-vX.Y.Z-N.md`,每条发现带 `file:line` 依据和严重级别。

审查与实现分开:审查结论来自独立上下文,不在实现它的同一个会话里自批。

### 审查结论的处理

- **阻塞项**:写进审查报告,连同报告再交给 Codex 修;修完重新走一遍审查,报告编号 +1。
- **非阻塞项**:记录在案,可延到下一版;是否阻塞由 Claude 判断并在报告里写明理由。
- Codex 不认同某条发现时,在交接记录里写明理由,由 Claude 复核;仍有分歧交给用户裁决。

## 验收与授权(用户)

审查通过后:

1. Claude 在本机从 `dev` 构建 release 候选版(RC),装到用户机器上,附验收清单。
2. **用户验收测试**。测试范围建议覆盖:三个模式、拖拽与选择目录、移动与复制、取消后重扫、
   重启后配置仍在、代理设置生效、ProRAW 替换与备份、赞助入口。
3. 用户**明确授权**发布,并确认版本号。

没有授权时不打正式 tag。RC 只在本机使用,不对外分发。

## 发布流程(Claude,已获授权)

```sh
git switch main
git merge --ff-only dev
git push origin main        # 等 main 上的 ci 全绿
git tag -a vX.Y.Z -m "Release vX.Y.Z"
git push origin vX.Y.Z      # 等 release 工作流全绿
```

规则:

- `main` 只接受 `dev` 的 fast-forward;发布通道版本顺序 `dev >= main >= 已发布`。
- tag 一经推送不移动、不复用。发布出问题就停止并出新 patch tag。
- `release` 工作流先复用完整的 `checks`,再构建 macOS(arm64 / x86_64)、Windows、Linux
  产物和 `SHA256SUMS.txt`,最后创建 GitHub Release。
- Claude 核对:tag 指向的 commit = 交接记录里的 commit;`release` run 成功;
  产物齐全;校验和与下载到的一致;`--version` 输出 = tag。
- 全部核对通过后,发布记录写入本文档末尾的「Post-Release Record」。

### 发布演练

`release` 工作流支持手动触发(`workflow_dispatch`)。演练模式下产物只作为工作流产物上传,
**不会创建 GitHub Release**。用于验证打包流程,或给用户提供 CI 构建的 RC。

## 发布记录格式

每次发布在本文档末尾追加一节:

```
### vX.Y.Z(YYYY-MM-DD,by Claude)

- Tag / commit / release run 链接
- 交接记录与审查报告的路径
- 用户验收授权的时间与方式
- 产物清单与 SHA256SUMS
- 遗留的非阻塞项
- 回滚方式
```

## 回滚

- 发布前发现问题:不打 tag 或撤下 GitHub Release 的草稿,没有回滚概念。
- 发布后发现问题:不发新版本删除旧产物;保留旧 tag,发 patch 版本,并在 Release 说明里
  写明受影响版本。已发布产物不重写。

## 公开仓库规则

- 推送前自查:无密钥、无个人路径、无真实照片/GPS 样本。
- CI 里跑 Gitleaks;首次推送前在本机对完整历史跑一次。
- 外部贡献走 PR 到 `dev`,需要 CI 绿 + Claude 审查。
- `mirror` 工作流把 `main`、`dev` 和 tag 单向备份到 GitLab;没配置镜像 token 时自动跳过。
  GitLab 只是备份,任何发布判定以 GitHub 为准。

## Post-Release Record

(尚无发布)

## Post-Release Record

### v0.1.0(2026-12-10,by Claude)

- Tag `v0.1.0` → commit `c1d18d2`(dev 81d1960 + CI 钉版修复,fast-forward main)。
- Release:https://github.com/lf1707/photo-sort-city/releases/tag/v0.1.0
- 产物:macOS arm64/x86_64、Windows x86_64、Linux x86_64 + SHA256SUMS(共 5 份)。
- main/tag CI 全绿;release run 全绿。
- 交付过程:27 轮 Codex 开发(27 次 Claude 审查循环),用户验收发现的每个问题均闭环。
- 已知边界:未签名(macOS 首次打开需右键;Windows SmartScreen 提示);天地图明文 HTTP;Windows 只读源不自动强制复制;macOS x86_64 构建为转译验证(Intel 机器未实测)。
