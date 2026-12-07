# Contributing

## 分支约定

- 功能与修复请从 `dev` 切出分支，PR 目标也是 `dev`。
- `main` 由维护者用于发布；请不要直接向 `main` 提 PR。

## 开发环境

- Rust stable（macOS / Windows / Linux）
- Linux GUI 构建依赖：GTK3 / X11 / xkbcommon / Mesa 等开发包
- 依赖由 Cargo 按你的环境正常管理；`Cargo.lock` 必须提交。

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
```

## 规则

- 不要提交真实照片、视频、真实 GPS 样本、个人绝对路径或密钥；测试一律使用 `tempfile` 与代码合成文件。
- 不要删除或绕过测试；CI 红时先修来源。
- GUI 放在 `gui` feature 后面（默认开启）；`--no-default-features` 必须保留可用的 CLI。
- 界面中文文案集中在 `src/strings.rs`；代码标识符与注释使用英文。
- 提交信息请说明「为什么」，不只描述改了哪些文件。
