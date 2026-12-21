# OFDRW-Viewer — Rust Windows 原生版

本分支（`feat/rust-windows-native`）参考原仓库的 TypeScript 实现（GB/T 33190-2016《电子文件存储与交换格式 版式文档》），使用纯 **Rust** 重写为原生 **Windows 桌面应用** 与命令行工具。零 Node.js / Electron / WebView2 依赖，编译产物为独立单二进制 `.exe`。

> 原仓库 `packages/` 下的 TypeScript 代码在本分支中完整保留，便于对照行为与回归验证。

## 目录

- [Workspace 结构](#workspace-结构)
- [核心功能](#核心功能)
- [快捷键](#快捷键)
- [下载与自动发布（GitHub Actions）](#下载与自动发布github-actions)
- [本地构建](#本地构建)
- [CLI 命令示例](#cli-命令示例)
- [许可证](#许可证)

## Workspace 结构

| Crate | 对标原包 | 职责 |
| --- | --- | --- |
| `crates/ofdrw-crypto` | `packages/ofdrw-viewer-crypto` | 加密文档检测（`Encryptions.xml`）、轻量 ASN.1 DER 解析、SES 电子印章图片提取、`Signature.xml` 解析与 SM3 / SHA-1 / SHA-256 引用摘要校验 |
| `crates/ofdrw-engine` | `packages/ofdrw-viewer-engine` | 安全包内路径与 ZIP 容器、`OFD.xml` / `Document.xml` / 资源 / 模板 / 注释 / 大纲 / 书签 / 附件解析、`AbbreviatedData` 路径（含椭圆弧转三次贝塞尔）、`ttf-parser` 矢量字形轮廓渲染（内嵌字体 + Windows / Linux 系统回退）、`tiny-skia` 2D 渲染器、文本提取与全文检索 |
| `crates/ofdrw-cli` | `packages/ofdrw-viewer-cli` | 命令行工具：`info` / `render` / `text` / `verify` |
| `crates/ofdrw-viewer-app` | `packages/ofdrw-viewer-ui` | 基于 `eframe` / `egui` 的 Windows 原生桌面阅读器（`ofdrw-viewer.exe`） |

## 核心功能

### 桌面阅读器（`ofdrw-viewer.exe`）

- **原生 Windows 体验**：Release 模式启用 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`，启动无控制台黑框；内嵌多尺寸应用图标（`assets/icon.ico` + `icon.png`）；默认窗口尺寸 `1020×640`，兼容高分屏缩放不遮挡任务栏；使用 `rfd` 调用系统原生文件打开/保存对话框
- **多种打开方式**：点击「打开」、拖拽 `.ofd` 文件到窗口、或通过命令行参数直接打开（`ofdrw-viewer.exe path\to\file.ofd`，便于关联 `.ofd` 文件类型）
- **中文字体支持**：UI 自动加载 Windows 系统字体（微软雅黑 / 宋体 / 黑体）及 Linux CJK 字体回退；全部按钮采用自绘矢量图标（避免 Windows 字体缺字方框）
- **浏览与工具栏**：
  - 上一页 / 下一页 / 页码直达
  - 缩放（缩小 / 放大 / `100%` / 适应宽度）
  - 顺时针旋转 90°
  - 单页 / 连续滚动模式切换
  - **导出下拉菜单**：**另存为 PDF**（纯 Rust 多页 PDF 1.4 导出，保留精确毫米尺寸）、导出当前页 PNG、批量导出全部页面 PNG
  - **签章** / **信息** 按钮移至顶栏右侧（签章按钮带绿/橙校验状态角标），点击弹出独立详情窗口
  - 浅色 / 深色主题切换
- **左侧边栏（单行 4 等宽标签页，绝不换行）**：
  - **缩略图**：页面缩略图浏览与高亮当前页，点击跳转
  - **大纲**：支持树形 `Outlines` 与 `Bookmarks` 书签跳转
  - **图层**：按层开关模板层、背景层、正文层、前景层、注释层、电子签章层
  - **附件**：列出文档内嵌附件并支持一键「另存为」
- **全文检索**：`Ctrl+F` 打开查找栏，跨页搜索并在页面上绘制高亮框

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Ctrl+O` | 打开 `.ofd` 文件 |
| `Ctrl+S` | 另存为 PDF |
| `Ctrl+F` | 打开 / 关闭查找栏 |
| `Ctrl++` / `Ctrl+=` | 放大 |
| `Ctrl+-` | 缩小 |
| `Ctrl+0` | 重置缩放为 100% |
| `PageUp` / `←` | 上一页 |
| `PageDown` / `→` | 下一页 |
| `Home` / `End` | 跳到首页 / 末页 |

## 下载与自动发布（GitHub Actions）

工作流文件位于 [`.github/workflows/rust-windows.yml`](.github/workflows/rust-windows.yml)，在 `windows-latest`（`x86_64-pc-windows-msvc`）上自动执行：

1. `cargo test --workspace --locked` — 运行全工作区单元测试
2. `cargo build --release --workspace --locked` — 编译 Release 版 `ofdrw-viewer.exe` 与 `ofdrw-cli.exe`
3. 使用仓库内置样例 `demo/public/samples/*.ofd` 进行 CLI 冒烟测试（`info`、`verify`、`render`）
4. 打包生成 `ofdrw-viewer-windows-x86_64.zip`（含双可执行文件、README 与 LICENSE）及 `ofdrw-viewer-windows-x86_64.zip.sha256` 校验文件，并上传为 Workflow Artifact
5. **自动发布 Release**：当推送 `rust-v*` 标签（例如 `git tag rust-v0.1.0 && git push origin rust-v0.1.0`），或在 GitHub Actions 页面手动触发并勾选 `create_release` 时，自动创建 / 更新 GitHub Release 并附上压缩包与 SHA-256 校验文件

### 手动触发构建 / 发布

1. 打开仓库 **Actions** → **Rust Windows Build, Test & Release** → **Run workflow**
2. 仅编译测试：直接运行即可，完成后在页面底部 **Artifacts** 下载 `ofdrw-viewer-windows-x86_64`
3. 同时发布 Release：勾选 `create_release` 并填入 `release_tag`（如 `rust-v0.1.0`）

## 本地构建

### Windows（MSVC）

安装 [Rust](https://rustup.rs) 与 Visual Studio Build Tools（勾选「使用 C++ 的桌面开发」），然后执行：

```powershell
cargo test --workspace
cargo build --release --workspace
```

产物位于：
- `target\release\ofdrw-viewer.exe` — 原生桌面阅读器
- `target\release\ofdrw-cli.exe` — 命令行工具

### Linux（开发调试 / 交叉构建）

```bash
# 本地编译与测试
cargo test --workspace
cargo build --release --workspace

# 交叉编译 Windows（需先安装 mingw-w64）
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu -p ofdrw-viewer-app -p ofdrw-cli
```

## CLI 命令示例

```bash
# 查看文档信息、页数与页面尺寸（JSON 输出）
ofdrw-cli info demo/public/samples/doc1File.ofd

# 将第 1、2 页渲染为 150 DPI PNG
ofdrw-cli render demo/public/samples/ofd-viewer-ui-showcase.ofd --out output_png --pages 1,2 --dpi 150

# 提取第 1 页纯文本（省略 --page 提取全部）
ofdrw-cli text demo/public/samples/doc1File.ofd --page 1

# 验证电子签章引用文件摘要（SM3 / SHA-1 / SHA-256）
ofdrw-cli verify demo/public/samples/ofd-viewer-ui-showcase.ofd
```

## 许可证

遵循原仓库的 [MIT License](LICENSE)。
