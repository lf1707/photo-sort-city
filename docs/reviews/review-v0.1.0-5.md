# Review v0.1.0 — 第 7 / 8 轮复核(界面美化)

日期:2026-12-08
审查者:Claude(审查 / 发布会话)
对象:第 7 轮(G9–G14 界面美化)、第 8 轮(G15 复制默认值)与第 8 轮续(CLI/GUI 默认值裁决)

## 结论:**通过。dev 就绪,提交推送后交用户做视觉验收**

## 第 7 轮(G9–G14,用户提出的 6 条美化)

真实桌面截图逐项验收(无点击或点击前检查前台):

| 项 | 结果 |
|---|---|
| G9 图标 | ✓ 程序化绘制:蓝色渐变圆角方底 + 白色照片框 + 浅蓝天空/黄色太阳/深蓝城市天际线;1024px + assets/icons/ 全尺寸 |
| G10 赞助 | ✓ 顶栏赞助按钮移除;关于内 GitHub Sponsors + PayPal 按钮;微信/支付宝码图从配置目录 `sponsors/`(wechat.png / alipay.png)读取,缺失时显示完整放置说明;码图不进 git 不进二进制 |
| G11 选项卡 + 分组框 | ✓ 真 tab 头(选中态深蓝填充描边),内容包「工作区 / 选项 / 计划」三个带标题圆角 Frame |
| G12 选项混排 | ✓ 两列网格 + 城市反推小时数 DragValue + Converter 路径占满行 |
| G13 按钮对调 | ✓ 「扫描并生成计划」在顶栏下、页签上;执行按钮仍在右下 |
| G14 关于扩充 | ✓ 版本、程序简介、功能列表、开发者 lumfrank / lf1707 + 开发缘起、MIT、赞助区 |

## 第 8 轮(G15)与裁决

- **发现**:`ArchiveSettings::default().copy == false`,规格要求 GUI 默认复制。
- **第 8 轮修复引入冲突**:CLI 的 copy 从 Settings 初始化 → 无配置时脚本调用的默认从移动变复制 → 探针 4 项失败。Codex 如实报告阻塞。
- **裁决(Claude)**:CLI 与 GUI 各自独立——GUI 默认复制(交互安全);CLI 永远默认移动、`--copy` 显式开启(Python 兼容,脚本行为可预测)。记入刻意差异 #12。
- **第 8 轮续落实**:`cli::parse` 与 settings.archive.copy 解耦;帮助文本写明;两条测试(Settings 默认 copy==true;CLI 无 --copy 默认移动 / --copy 复制)。

## 机械复核(第 8 轮续构建)

fmt ✓;clippy 两种 feature ✓;**82 个测试全过** ✓;探针 **21 项全过**(HOME 隔离)✓;
CLI 直查:无 `--copy` = 移动 ✓,`--copy` = 复制且内容一致 ✓;
真实归档库元数据对拍此前已验证(meta.rs 未动)。

## 留给用户

- 界面美化的视觉确认(页签、分组框、并排、关于、新图标)
- 收款码:把 wechat.png / alipay.png 放进
  `~/Library/Application Support/lf1707.Photo-Sort-City/sponsors/`
  (Codex 实现的路径以关于对话框内提示为准),重启应用即显示
