//! Minimal pure-Rust PDF 1.4 writer for exporting rendered OFD pages to a multi-page PDF.
//! Each page uses its exact physical size in PDF points (`mm * 72 / 25.4`) and embeds the
//! high-DPI rendered page as a DCTDecode (JPEG) image stream.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, RgbaImage};

use crate::document::OfdDocument;
use crate::error::{OfdError, Result};
use crate::model::LayerVisibility;

const MM_TO_PT: f64 = 72.0 / 25.4;

/// Render all pages of `doc` and encode them into a standard multi-page PDF 1.4 byte buffer.
pub fn export_document_to_pdf(
    doc: &OfdDocument,
    dpi: f32,
    visibility: LayerVisibility,
    jpeg_quality: u8,
) -> Result<Vec<u8>> {
    let page_count = doc.page_count();
    if page_count == 0 {
        return Err(OfdError::InvalidPackage("文档不包含任何页面".to_string()));
    }

    struct EncodedPage {
        width_px: u32,
        height_px: u32,
        width_pt: f64,
        height_pt: f64,
        jpeg: Vec<u8>,
    }

    let mut pages = Vec::with_capacity(page_count);
    for i in 0..page_count {
        let (w_mm, h_mm) = doc.page_size_mm(i)?;
        let rendered = doc.render_page(i, dpi, visibility)?;
        let rgba = RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba)
            .ok_or_else(|| OfdError::Image("Invalid RGBA buffer size".to_string()))?;

        // Composite onto white RGB canvas (JPEG has no alpha channel)
        let mut rgb = Vec::with_capacity((rendered.width * rendered.height * 3) as usize);
        for px in rgba.as_raw().chunks_exact(4) {
            let a = px[3] as u32;
            let inv = 255 - a;
            rgb.push(((px[0] as u32 * a + 255 * inv + 127) / 255) as u8);
            rgb.push(((px[1] as u32 * a + 255 * inv + 127) / 255) as u8);
            rgb.push(((px[2] as u32 * a + 255 * inv + 127) / 255) as u8);
        }

        let mut jpeg = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), jpeg_quality.clamp(40, 98));
        enc.encode(&rgb, rendered.width, rendered.height, ColorType::Rgb8.into())
            .map_err(|e| OfdError::Image(format!("JPEG 编码失败: {e}")))?;

        pages.push(EncodedPage {
            width_px: rendered.width,
            height_px: rendered.height,
            width_pt: w_mm * MM_TO_PT,
            height_pt: h_mm * MM_TO_PT,
            jpeg,
        });
    }

    // PDF object layout:
    //   1: Catalog
    //   2: Pages
    //   For each page i (0..N):
    //     base = 3 + i * 3
    //     base + 0: Page object
    //     base + 1: Image XObject (DCTDecode)
    //     base + 2: Content stream
    let total_objs = 2 + page_count * 3;
    let mut offsets = vec![0usize; total_objs + 1];
    let mut out = Vec::with_capacity(pages.iter().map(|p| p.jpeg.len() + 512).sum::<usize>() + 1024);

    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    // 1: Catalog
    offsets[1] = out.len();
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2: Pages
    offsets[2] = out.len();
    let kids: Vec<String> = (0..page_count).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    let pages_obj = format!(
        "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
        kids.join(" "),
        page_count
    );
    out.extend_from_slice(pages_obj.as_bytes());

    for (i, p) in pages.iter().enumerate() {
        let page_id = 3 + i * 3;
        let img_id = page_id + 1;
        let content_id = page_id + 2;

        // Page object
        offsets[page_id] = out.len();
        let page_dict = format!(
            "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {content_id} 0 R >>\nendobj\n",
            p.width_pt, p.height_pt
        );
        out.extend_from_slice(page_dict.as_bytes());

        // Image XObject
        offsets[img_id] = out.len();
        let img_header = format!(
            "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            p.width_px,
            p.height_px,
            p.jpeg.len()
        );
        out.extend_from_slice(img_header.as_bytes());
        out.extend_from_slice(&p.jpeg);
        out.extend_from_slice(b"\nendstream\nendobj\n");

        // Content stream
        let content_body = format!("q\n{:.2} 0 0 {:.2} 0 0 cm\n/Im0 Do\nQ\n", p.width_pt, p.height_pt);
        offsets[content_id] = out.len();
        let content_obj = format!(
            "{content_id} 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content_body.len(),
            content_body
        );
        out.extend_from_slice(content_obj.as_bytes());
    }

    // Cross-reference table
    let xref_offset = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", total_objs + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for &off in &offsets[1..] {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }

    let trailer = format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        total_objs + 1
    );
    out.extend_from_slice(trailer.as_bytes());

    Ok(out)
}
