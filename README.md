<p align="center">
  <img src="crates/ofdrw-viewer-app/assets/icon.png" width="96" height="96" alt="OFDRW-Viewer Icon" />
</p>

<h1 align="center">OFDRW-Viewer (Rust Windows 原生版)</h1>

<p align="center">
  基于纯 Rust 实现的原生 Windows OFD 版式文档阅读器与命令行工具（遵循 GB/T 33190-2016）<br/>
  零 Node.js · 零 WebView2 · 单二进制可执行文件 · 支持另存为 PDF · SM3 签章校验
</p>

<p align="center">
  <img src="https://img.shields.io/badge/language-Rust-orange?logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/platform-Windows%20x86__64%20%7C%20Linux-0078D6?logo=windows&logoColor=white" alt="Platform" />
  <img src="https://img.shields.io/badge/standard-GB%2FT%2033190--2016-1f6feb" alt="GB/T 33190-2016" />
  <img src="https://img.shields.io/badge/license-MIT-green.svg" alt="License: MIT" />
</p>

---

## ✨ 项目简介

本项目是参考开源项目 **[ofdrw/ofdrw-viewer](https://github.com/ofdrw/ofdrw-viewer)**（TypeScript / HTML5 实现）使用 **Rust** 重新实现的原生 Windows 桌面应用分支（`feat/rust-windows-native`）。

相比浏览器 / Electron / WebView2 方案，原生 Rust 版本启动更快、内存占用更低、无需运行环境即可分发独立 `.exe`，并内置纯 Rust OFD 渲染引擎、电子签章摘要校验与多页 PDF 导出能力。

## 🧩 功能特性

### 桌面阅读器（`ofdrw-viewer.exe`）

- **原生 Windows 体验**
  - Release 版启用 `windows_subsystem = "windows"`，无控制台黑框
  - 内嵌多尺寸高清应用图标（`icon.ico`：16/24/32/48/64/128/256 px）及窗口图标
  - 默认窗口尺寸 `1020×640`（最小 `680×460`），在高分屏缩放（如 1080p @ 150%）下也不会遮挡任务栏
  - 调用系统原生文件打开 / 保存对话框（`rfd`），支持拖拽 `.ofd` 到窗口及命令行传参直接打开
- **自绘矢量图标与现代界面**
  - 全套 UI 图标采用 `egui::Painter` 矢量绘制，彻底避免 Windows 字体下 Emoji 缺失显示方框
  - **顶栏工具条**：打开、侧栏开关、页码导航、缩放（`±` / `100%` / 适应宽度）、旋转 90°、单页 / 连续滚动、查找、**导出菜单**、**签章**（带绿/橙校验状态角标）、**信息**、浅色 / 深色主题切换
  - **单行 4 标签侧栏**：`缩略图`、`大纲`（含书签）、`图层`、`附件`（支持另存为），等宽排布不换行
  - **独立弹窗**：`签章` 与 `信息` 从侧栏拆出至顶栏右侧，按需弹出独立详情窗口，给正文留出更大阅读空间
- **渲染与排版**
  - 支持 OFD `PathObject`、`TextObject`、`ImageObject`、`PageBlock`、`TemplatePage`、`Annotations`、裁剪区（`Clips`）、透明度、虚线、线性/径向渐变
  - `AbbreviatedData` 完整路径解析（`S`/`M`、`L`、`Q`、`B`、`A` 椭圆弧转三次贝塞尔、`C`）
  - 优先使用 OFD 内嵌字体轮廓渲染（`ttf-parser`），缺失字形自动回退系统字体（Windows 微软雅黑 / 宋体 / 黑体，Linux Noto CJK / 文泉驿）
  - 支持图层显隐控制：模板层、背景层、正文层、前景层、注释层、电子签章层
- **导出与转换**
  - **另存为 PDF**（纯 Rust 多页 PDF 1.4 导出，保留精确毫米物理尺寸 `mm × 72 / 25.4`）
  - 导出当前页 PNG / 批量导出全部页面 PNG
- **检索与安全校验**
  - `Ctrl+F` 跨页全文搜索与高亮框定位
  - 加密文档检测（`Encryptions.xml`）
  - 电子签章与数字签名解析，支持 **SM3 / SHA-1 / SHA-256** 引用文件摘要校验，自动提取并叠加 SES 印章图片

## ⌨️ 快捷键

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

## 🏗️ Workspace 结构

| Crate | 说明 |
| --- | --- |
| `crates/ofdrw-crypto` | 加密检测（`Encryptions.xml`）、轻量 ASN.1 DER 解析、SES 电子印章图片提取、SM3 / SHA-1 / SHA-256 摘要校验 |
| `crates/ofdrw-engine` | 安全路径与 ZIP 容器、OFD XML 解析器、`AbbreviatedData` 路径解析、字体与字形轮廓加载、`tiny-skia` 2D 渲染器、文本提取与检索、纯 Rust 多页 PDF 导出 |
| `crates/ofdrw-cli` | 命令行工具：`info` / `render` / `text` / `verify` / `pdf` |
| `crates/ofdrw-viewer-app` | 基于 `eframe` / `egui` 的原生 Windows 桌面阅读器（含自定义图标资源与 `build.rs`） |

## 🔨 本地构建

### Windows（MSVC，推荐）

安装 [Rust](https://rustup.rs) 与 Visual Studio Build Tools（勾选「使用 C++ 的桌面开发」）：

```powershell
# 运行测试
cargo test --workspace

# 编译 Release 可执行文件
cargo build --release --workspace
```

编译产物：
- `target\release\ofdrw-viewer.exe` — 原生 Windows 桌面阅读器
- `target\release\ofdrw-cli.exe` — 命令行工具

### Linux（开发调试 / 交叉构建）

```bash
cargo test --workspace
cargo build --release --workspace

# 交叉编译 Windows（需先安装 mingw-w64）
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu -p ofdrw-viewer-app -p ofdrw-cli
```

## 💻 CLI 命令示例

```bash
# 查看文档元信息、页数与页面尺寸（JSON）
ofdrw-cli info demo/public/samples/doc1File.ofd

# 验证电子签章引用文件摘要（SM3 / SHA-1 / SHA-256）
ofdrw-cli verify demo/public/samples/ofd-viewer-ui-showcase.ofd

# 将指定页面渲染为 PNG
ofdrw-cli render demo/public/samples/ofd-viewer-ui-showcase.ofd --out output_png --pages 1,2 --dpi 150

# 将整份 OFD 导出为多页 PDF
ofdrw-cli pdf demo/public/samples/ofd-viewer-ui-showcase.ofd --out showcase.pdf --dpi 180

# 提取纯文本（省略 --page 提取全部）
ofdrw-cli text demo/public/samples/doc1File.ofd --page 1
```

## 🚀 GitHub Actions 自动编译与发布

工作流位于 [`.github/workflows/rust-windows.yml`](.github/workflows/rust-windows.yml)，在 `windows-latest`（`x86_64-pc-windows-msvc`）上自动完成：

1. 全工作区单元测试（`cargo test --workspace --locked`）
2. Release 编译（`cargo build --release --workspace --locked`）
3. 使用内置样例进行 CLI 冒烟测试（`info`、`verify`、`render`、`pdf`）
4. 打包 `ofdrw-viewer-windows-x86_64.zip` 与 `.sha256` 校验文件并上传 Artifact
5. 推送 `rust-v*` 标签（或在 Actions 页面手动勾选 `create_release` 并指定 `release_tag`）时，自动创建 / 更新 GitHub Release

> **提示**：若仓库的 Actions 策略为 `local_only`，请在 `Settings → Actions → General → Actions permissions` 中开启 **Allow all actions and reusable workflows** 后运行工作流。

## 🙏 致谢与参考

本项目的架构设计、OFD 标准语义解析、路径与样式模型、字体回退策略以及签章校验流程深度参考并得益于以下开源项目：

- **[ofdrw/ofdrw-viewer](https://github.com/ofdrw/ofdrw-viewer)**（原仓库，Copyright (c) 2026 Quan Guanyu，MIT License）— 提供了高质量的 GB/T 33190-2016 TypeScript/HTML5 OFD 渲染引擎、密码能力库、测试用例与演示样本。
- **[ofdrw/ofdrw](https://github.com/ofdrw/ofdrw)** — OFD 文档生成、编辑与处理生态基础项目。
- 本次 Rust 实现所依赖的优秀开源 Crate：
  - [`eframe` / `egui`](https://github.com/emilk/egui) — 跨平台原生 GPU GUI 框架
  - [`tiny-skia`](https://github.com/RazrFalcon/tiny-skia) — 纯 Rust 2D 矢量光栅化渲染器
  - [`ttf-parser`](https://github.com/RazrFalcon/ttf-parser) — 高性能字体解析与轮廓提取
  - [`quick-xml`](https://github.com/tafia/quick-xml)、[`zip`](https://github.com/zip-rs/zip-rs)、[`image`](https://github.com/image-rs/image) — XML / ZIP / 图像编解码
  - [`sm3` / `sha1` / `sha2`](https://github.com/RustCrypto/hashes) — RustCrypto 哈希算法实现
  - [`rfd`](https://github.com/PolyMeilex/rfd) — 原生系统文件对话框
  - [`clap`](https://github.com/clap-rs/clap) — 命令行参数解析
  - [`winresource`](https://github.com/mxre/winres) — Windows `.exe` 图标与版本资源嵌入

## 📄 许可证

本项目沿用原仓库的 **[MIT License](LICENSE)** 开源许可证。

Copyright (c) 2026 Quan Guanyu（原项目 `ofdrw-viewer`）  
Copyright (c) 2026 OFDRW-Viewer Contributors
