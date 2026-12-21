//! Companion CLI tool mirroring `packages/ofdrw-viewer-cli`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use ofdrw_engine::{LayerVisibility, OfdDocument, ReferenceStatus};

#[derive(Parser)]
#[command(name = "ofdrw-cli", about = "OFD (GB/T 33190-2016) 命令行工具 (Rust)")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 查看 OFD 文档元数据、页数与加密信息
    Info {
        file: PathBuf,
    },
    /// 将 OFD 页面渲染导出为 PNG 图片
    Render {
        file: PathBuf,
        #[arg(short, long, default_value = "output")]
        out: PathBuf,
        #[arg(short, long, default_value_t = 150.0)]
        dpi: f32,
        /// 指定页码（从 1 开始，逗号分隔，例如 1,2,3；留空渲染全部）
        #[arg(short, long)]
        pages: Option<String>,
    },
    /// 提取页面纯文本
    Text {
        file: PathBuf,
        /// 页码（从 1 开始；留空提取全部）
        #[arg(short, long)]
        page: Option<usize>,
    },
    /// 验证文档中的电子签章引用摘要
    Verify {
        file: PathBuf,
    },
    /// 将 OFD 文档导出为多页 PDF 文件
    Pdf {
        file: PathBuf,
        #[arg(short, long, default_value = "output.pdf")]
        out: PathBuf,
        #[arg(short, long, default_value_t = 180.0)]
        dpi: f32,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Info { file } => {
            let doc = OfdDocument::open_file(&file)?;
            let info = doc.doc_info();
            let pages: Vec<serde_json::Value> = (0..doc.page_count())
                .map(|i| {
                    let (w, h) = doc.page_size_mm(i).unwrap_or((0.0, 0.0));
                    serde_json::json!({ "page": i + 1, "width_mm": w, "height_mm": h })
                })
                .collect();
            let json = serde_json::json!({
                "file": file,
                "page_count": doc.page_count(),
                "title": info.title,
                "author": info.author,
                "creator": info.creator,
                "creation_date": info.creation_date,
                "mod_date": info.mod_date,
                "encrypted": doc.encryption.is_encrypted,
                "signature_count": doc.signatures.len(),
                "attachment_count": doc.attachments().len(),
                "outline_count": doc.outlines().len(),
                "pages": pages,
            });
            println!("{}", serde_json::to_string_pretty(&json)?);
        }
        Commands::Render {
            file,
            out,
            dpi,
            pages,
        } => {
            let doc = OfdDocument::open_file(&file)?;
            std::fs::create_dir_all(&out)?;
            let indices: Vec<usize> = if let Some(spec) = pages {
                spec.split(',')
                    .filter_map(|s| s.trim().parse::<usize>().ok())
                    .filter(|&p| p >= 1 && p <= doc.page_count())
                    .map(|p| p - 1)
                    .collect()
            } else {
                (0..doc.page_count()).collect()
            };

            for idx in indices {
                let rendered = doc.render_page(idx, dpi, LayerVisibility::default())?;
                let png = rendered.encode_png()?;
                let target = out.join(format!("page-{:03}.png", idx + 1));
                std::fs::write(&target, png)?;
                println!(
                    "Rendered page {} ({}x{}) -> {}",
                    idx + 1,
                    rendered.width,
                    rendered.height,
                    target.display()
                );
            }
        }
        Commands::Text { file, page } => {
            let doc = OfdDocument::open_file(&file)?;
            if let Some(p) = page {
                if p == 0 || p > doc.page_count() {
                    return Err(format!("页码超出范围: {p} (共 {} 页)", doc.page_count()).into());
                }
                println!("{}", doc.extract_page_text(p - 1)?);
            } else {
                for i in 0..doc.page_count() {
                    println!("=== Page {} ===", i + 1);
                    println!("{}", doc.extract_page_text(i)?);
                }
            }
        }
        Commands::Verify { file } => {
            let doc = OfdDocument::open_file(&file)?;
            if doc.signatures.is_empty() {
                println!("未在文档中发现电子签章/签名。");
                return Ok(());
            }
            for sig in &doc.signatures {
                println!(
                    "签章 ID={} 类型={} 提供商={} 日期={} 摘要验证={}",
                    sig.id,
                    sig.sig_type,
                    sig.provider_name,
                    sig.sign_date,
                    if sig.overall_valid { "通过" } else { "未通过/部分缺失" }
                );
                for r in &sig.references {
                    let st = match r.status {
                        ReferenceStatus::Valid => "OK",
                        ReferenceStatus::Mismatch => "MISMATCH",
                        ReferenceStatus::MissingFile => "MISSING",
                        ReferenceStatus::UnsupportedAlgorithm => "UNSUPPORTED_ALG",
                    };
                    println!("  - [{}] ({}) {}", st, r.algorithm, r.file_ref);
                }
            }
        }
        Commands::Pdf { file, out, dpi } => {
            let doc = OfdDocument::open_file(&file)?;
            let pdf_bytes = doc.export_pdf(dpi, LayerVisibility::default())?;
            if let Some(parent) = out.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&out, &pdf_bytes)?;
            println!(
                "Exported {} pages ({} bytes) -> {}",
                doc.page_count(),
                pdf_bytes.len(),
                out.display()
            );
        }
    }
    Ok(())
}
