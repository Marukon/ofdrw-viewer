# OFDRW-Viewer — Rust Windows 原生重写版

本分支 (`feat/rust-windows-native`) 参考原仓库的 TypeScript 实现（GB/T 33190-2016），使用纯 Rust 语言将核心引擎、密码/签章校验、CLI 工具与桌面阅读器重写为原生 Windows 应用（零 Node.js / WebView2 依赖，单二进制可执行文件）。

## Workspace 结构

| Crate | 对标原包 | 说明 |
| --- | --- | --- |
| `crates/ofdrw-crypto` | `packages/ofdrw-viewer-crypto` | 加密文档检测（`Encryptions.xml`）、ASN.1 DER 解析、SES 电子印章图片提取、SM3/SHA-1/SHA-256 签名引用摘要校验 |
| `crates/ofdrw-engine` | `packages/ofdrw-viewer-engine` | OFD ZIP 安全路径与容器解析、`OFD.xml`/`Document.xml`/资源/模板/注释/大纲/书签/附件解析、`AbbreviatedData` 路径（含椭圆弧转三次贝塞尔）、`ttf-parser` 矢量字形轮廓渲染（内嵌字体 + Windows/Linux 系统回退）、`tiny-skia` 2D 渲染器、文本提取与全文检索 |
| `crates/ofdrw-cli` | `packages/ofdrw-viewer-cli` | 命令行工具：`info` / `render` / `text` / `verify` |
| `crates/ofdrw-viewer-app` | `packages/ofdrw-viewer-ui` | 基于 `eframe` / `egui` 的 Windows 原生桌面阅读器（`ofdrw-viewer.exe`） |

## 桌面阅读器功能

- 原生文件打开对话框（`rfd`）、拖拽 `.ofd` 到窗口、命令行参数直接打开（支持关联 `.ofd` 文件类型）
- 启用 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`，Windows 发布版无黑框控制台
- 自动加载 Windows 中文字体（微软雅黑 / 宋体 / 黑体）及 Linux CJK 字体回退
- 工具栏：打开、侧栏开关、上一页/下一页/页码跳转、缩放（±、100%、适应宽度）、旋转 90°、单页/连续滚动、查找、导出当前页 PNG / 批量导出全部页面 PNG、浅色/深色主题
- 左侧边栏：缩略图、大纲与书签、图层显隐（模板/背景/正文/前景/注释/电子签章）、签章验证结果、附件（支持另存为）、文档信息与警告
- `Ctrl+F` 全文搜索与页面高亮框
- 快捷键：`Ctrl+O`、`Ctrl+F`、`Ctrl++`/`Ctrl+-`/`Ctrl+0`、`PageUp`/`PageDown`、`Left`/`Right`、`Home`/`End`

## 在 Windows 上构建原生 `.exe`

```powershell
# 需安装 Rust (https://rustup.rs) 与 Visual Studio C++ 生成工具 (MSVC)
cargo build --release --workspace

# 可执行文件输出位置：
#   target\release\ofdrw-viewer.exe   (Windows 原生桌面阅读器)
#   target\release\ofdrw-cli.exe      (命令行工具)
```

### 在 Linux 上交叉检查/构建 Windows 目标

```bash
rustup target add x86_64-pc-windows-gnu
# 若已安装 mingw-w64:
cargo build --release --target x86_64-pc-windows-gnu -p ofdrw-viewer-app -p ofdrw-cli
```

## CLI 示例

```bash
cargo run --release -p ofdrw-cli -- info demo/public/samples/doc1File.ofd
cargo run --release -p ofdrw-cli -- render demo/public/samples/ofd-viewer-ui-showcase.ofd --out out_png --dpi 150
cargo run --release -p ofdrw-cli -- text demo/public/samples/doc1File.ofd --page 1
cargo run --release -p ofdrw-cli -- verify demo/public/samples/ofd-viewer-ui-showcase.ofd
```
