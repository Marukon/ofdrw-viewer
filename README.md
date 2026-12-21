<p align="center">
  <img src="web/icon.png" width="84" height="84" alt="OFDRW-Viewer Icon" />
</p>

<h1 align="center">OFDRW-Viewer (Rust + WebAssembly Web 版)</h1>

<p align="center">
  分支 <code>feat/rust-wasm-web</code>：纯 Rust OFD 引擎编译为 WebAssembly，界面与字体参考原 <code>main</code> 分支<br/>
  GB/T 33190-2016 · 另存为 PDF · SM2/SM3/SM4 签章校验与解密 · JBIG2 解码 · 思源黑体/宋体子集
</p>

---

## 目录结构

| 路径 | 说明 |
| --- | --- |
| `crates/ofdrw-crypto` | 纯 Rust 密码模块（SM2 / SM3 / SM4-CBC / SM3-KDF / X.509 / SES 印章提取） |
| `crates/ofdrw-engine` | 纯 Rust OFD 解析与 `tiny-skia` 2D 渲染引擎（WASM & 原生双兼容，支持运行时注入回退字体） |
| `crates/ofdrw-wasm` | `wasm-bindgen` 绑定层，向浏览器暴露 `WasmOfdDocument` 与 `registerFallbackFont` |
| `crates/ofdrw-viewer-app` | 原生 Windows 桌面阅读器（`eframe` / `egui`） |
| `crates/ofdrw-cli` | 原生命令行工具（`info` / `render` / `text` / `verify` / `pdf`） |
| `web/` | 浏览器端 HTML5 阅读器 UI（配色/字体引用原 `main` 分支 `demo/`） |
| `web/fonts/` | 原 `main` 分支的思源黑体 / 思源宋体子集字体（SIL OFL 1.1，详见 `web/fonts/NOTICE.md`） |
| `samples/` | 内置 OFD 测试样例 |

## 构建与运行（WASM 浏览器版）

```bash
# 1. 添加 wasm32 目标（一次性）
rustup target add wasm32-unknown-unknown

# 2. 编译 WASM 包到 web/pkg
wasm-pack build crates/ofdrw-wasm --target web --out-dir ../../web/pkg

# 3. 本地静态服务预览
python3 -m http.server 8080
# 打开 http://127.0.0.1:8080/web/
```

仅校验 WASM 编译：

```bash
cargo check --target wasm32-unknown-unknown -p ofdrw-wasm
```

## 字体说明

- `web/fonts/` 复用了原 `main` 分支的 **Noto Sans CJK SC** 与 **Noto Serif CJK SC** 子集 WOFF2（UI 排版与字库来源说明见 `web/fonts/NOTICE.md`）。
- 对于未内嵌字体的 OFD 文档，可通过 `wasm.registerFallbackFont(ttfOrOtfBytes)` 向 Rust WASM 引擎注入 TTF/OTF/TTC 兜底字体。

## 致谢与许可证

深度参考原仓库 [ofdrw/ofdrw-viewer](https://github.com/ofdrw/ofdrw-viewer)（Copyright (c) 2026 Quan Guanyu，MIT License）及 Adobe/Google Noto CJK（SIL Open Font License 1.1）。本项目沿用 [MIT License](LICENSE)。
