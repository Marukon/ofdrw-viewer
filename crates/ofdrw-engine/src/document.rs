//! High-level `OfdDocument` API mirroring the original TypeScript `OFDDocument`.

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use ofdrw_crypto::{detect_encryption, verify_signature_xml, EncryptionInfo, SignatureReport};

use crate::container::ZipContainer;
use crate::error::{OfdError, OfdWarning, Result};
use crate::font::FontManager;
use crate::model::*;
use crate::parser::{parse_ofd_package, ParsedDocument};
use crate::path::{dirname_of, resolve_package_path};
use crate::render::{pixmap_to_straight_rgba, RenderContext};

/// Rendered RGBA8 image buffer.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    /// Straight (non-premultiplied) RGBA8 pixel data.
    pub rgba: Vec<u8>,
}

impl RenderedPage {
    pub fn encode_png(&self) -> Result<Vec<u8>> {
        let img = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
            .ok_or_else(|| OfdError::Image("Invalid RGBA buffer size".to_string()))?;
        let mut cursor = std::io::Cursor::new(Vec::new());
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .map_err(|e| OfdError::Image(e.to_string()))?;
        Ok(cursor.into_inner())
    }
}

pub struct OfdDocument {
    container: ZipContainer,
    parsed: ParsedDocument,
    fonts: FontManager,
    pub encryption: EncryptionInfo,
    pub signatures: Vec<SignatureReport>,
    pub file_name: String,
}

impl OfdDocument {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_file(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        let file_name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.ofd".to_string());
        let container = ZipContainer::from_file(p)?;
        Self::from_container(container, file_name)
    }

    pub fn open_bytes(bytes: Vec<u8>, file_name: impl Into<String>) -> Result<Self> {
        let container = ZipContainer::from_bytes(bytes)?;
        Self::from_container(container, file_name.into())
    }

    /// Open an encrypted OFD file by decrypting its entries with SM3-KDF + SM4-CBC.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_file_with_password(
        path: impl AsRef<Path>,
        password: &str,
        user_name: Option<&str>,
    ) -> Result<Self> {
        let p = path.as_ref();
        let file_name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.ofd".to_string());
        let raw_container = ZipContainer::from_file(p)?;
        Self::open_decrypted_from(raw_container, file_name, password, user_name)
    }

    /// Open an encrypted OFD byte buffer by decrypting its entries with SM3-KDF + SM4-CBC.
    pub fn open_bytes_with_password(
        bytes: Vec<u8>,
        file_name: impl Into<String>,
        password: &str,
        user_name: Option<&str>,
    ) -> Result<Self> {
        let raw_container = ZipContainer::from_bytes(bytes)?;
        Self::open_decrypted_from(raw_container, file_name.into(), password, user_name)
    }

    fn open_decrypted_from(
        raw_container: ZipContainer,
        file_name: String,
        password: &str,
        user_name: Option<&str>,
    ) -> Result<Self> {
        let raw_entries = raw_container.dump_all_entries()?;
        let dec = ofdrw_crypto::decrypt_ofd_entries(&raw_entries, password, user_name)
            .map_err(|e| OfdError::InvalidPackage(e.to_string()))?;
        let plain_container = ZipContainer::from_memory_map(dec.files);
        Self::from_container(plain_container, file_name)
    }

    fn from_container(container: ZipContainer, file_name: String) -> Result<Self> {
        let encryption = detect_encryption(container.entries().iter().map(|s| s.as_str()));
        if encryption.is_encrypted {
            return Err(OfdError::Encrypted);
        }

        let parsed = parse_ofd_package(&container)?;
        let fonts = FontManager::new(&container, &parsed.resources);

        // Parse and verify all signature entries
        let mut signatures = Vec::new();
        for sref in &parsed.signatures {
            let Some(sig_xml_bytes) = container.read_bytes_opt(&sref.base_loc) else {
                continue;
            };
            let sig_dir = dirname_of(&sref.base_loc);

            // Try to locate SignedValue.dat
            let sv_bytes = {
                let mut found = None;
                let sv_guess = resolve_package_path(&sig_dir, "SignedValue.dat").ok();
                if let Some(p) = sv_guess {
                    found = container.read_bytes_opt(&p);
                }
                found
            };

            if let Ok(mut report) = verify_signature_xml(
                &sref.id,
                &sref.sig_type,
                &sref.base_loc,
                &sig_xml_bytes,
                sv_bytes.as_deref(),
                |file_ref| {
                    let resolved = resolve_package_path(&sig_dir, file_ref).ok()?;
                    container.read_bytes_opt(&resolved)
                },
            ) {
                // If XML points to a custom SignedValue path, load seal image & cert from it
                if let Some(ref sv_loc) = report.signed_value_loc {
                    if report.seal_image.is_none() || report.cert_summary.is_none() {
                        if let Ok(resolved) = resolve_package_path(&sig_dir, sv_loc) {
                            if let Some(bytes) = container.read_bytes_opt(&resolved) {
                                if report.seal_image.is_none() {
                                    report.seal_image = ofdrw_crypto::extract_embedded_image(&bytes)
                                        .map(|(ext, d)| (ext.to_string(), d));
                                }
                                if report.cert_summary.is_none() {
                                    report.cert_summary = ofdrw_crypto::extract_cert_summary(&bytes);
                                }
                            }
                        }
                    }
                }
                // Fallback to Seal/BaseLoc (e.g. Seal.esl)
                if let Some(ref sl_loc) = report.seal_loc {
                    if report.seal_image.is_none() || report.cert_summary.is_none() {
                        if let Ok(resolved) = resolve_package_path(&sig_dir, sl_loc) {
                            if let Some(bytes) = container.read_bytes_opt(&resolved) {
                                if report.seal_image.is_none() {
                                    report.seal_image = ofdrw_crypto::extract_embedded_image(&bytes)
                                        .map(|(ext, d)| (ext.to_string(), d));
                                }
                                if report.cert_summary.is_none() {
                                    report.cert_summary = ofdrw_crypto::extract_cert_summary(&bytes);
                                }
                            }
                        }
                    }
                }
                signatures.push(report);
            }
        }

        Ok(Self {
            container,
            parsed,
            fonts,
            encryption,
            signatures,
            file_name,
        })
    }

    pub fn doc_info(&self) -> &DocInfo {
        &self.parsed.doc_info
    }

    pub fn page_count(&self) -> usize {
        self.parsed.pages.len()
    }

    pub fn page_size_mm(&self, page_index: usize) -> Result<(f64, f64)> {
        let page = self
            .parsed
            .pages
            .get(page_index)
            .ok_or(OfdError::PageOutOfRange(page_index, self.parsed.pages.len()))?;
        Ok((page.area.w, page.area.h))
    }

    pub fn outlines(&self) -> &[OutlineItem] {
        &self.parsed.outlines
    }

    pub fn bookmarks(&self) -> &[BookmarkItem] {
        &self.parsed.bookmarks
    }

    pub fn attachments(&self) -> &[AttachmentItem] {
        &self.parsed.attachments
    }

    pub fn warnings(&self) -> &[OfdWarning] {
        &self.parsed.warnings
    }

    pub fn read_attachment(&self, item: &AttachmentItem) -> Result<Vec<u8>> {
        self.container.read_bytes(&item.file_loc)
    }

    /// Refresh fallback fonts from the global registry (used after async font fetch in WASM).
    pub fn refresh_fallback_fonts(&mut self) {
        self.fonts.refresh_fallback_fonts();
    }

    /// Export all pages of this document into a multi-page PDF 1.4 byte buffer.
    pub fn export_pdf(&self, dpi: f32, visibility: LayerVisibility) -> Result<Vec<u8>> {
        crate::pdf::export_document_to_pdf(self, dpi, visibility, 90)
    }

    pub fn render_page(&self, page_index: usize, dpi: f32, visibility: LayerVisibility) -> Result<RenderedPage> {
        self.render_page_inner(page_index, dpi, visibility, false)
    }

    pub fn render_page_transparent(
        &self,
        page_index: usize,
        dpi: f32,
        visibility: LayerVisibility,
    ) -> Result<RenderedPage> {
        self.render_page_inner(page_index, dpi, visibility, true)
    }

    fn render_page_inner(
        &self,
        page_index: usize,
        dpi: f32,
        visibility: LayerVisibility,
        transparent_bg: bool,
    ) -> Result<RenderedPage> {
        let page = self
            .parsed
            .pages
            .get(page_index)
            .ok_or(OfdError::PageOutOfRange(page_index, self.parsed.pages.len()))?;
        let mut ctx = RenderContext {
            container: &self.container,
            resources: &self.parsed.resources,
            templates: &self.parsed.templates,
            fonts: &self.fonts,
            signatures: &self.signatures,
            visibility,
            image_cache: HashMap::new(),
            dpi,
            transparent_bg,
        };
        let pixmap = ctx
            .render_page(page, dpi)
            .ok_or_else(|| OfdError::Image("Failed to allocate render pixmap".to_string()))?;
        Ok(RenderedPage {
            width: pixmap.width(),
            height: pixmap.height(),
            rgba: pixmap_to_straight_rgba(&pixmap),
        })
    }

    /// Extract text spans with approximate bounding boxes (in page mm) for a page.
    pub fn extract_text_spans(&self, page_index: usize) -> Result<Vec<TextSpan>> {
        let page = self
            .parsed
            .pages
            .get(page_index)
            .ok_or(OfdError::PageOutOfRange(page_index, self.parsed.pages.len()))?;
        let mut spans = Vec::new();
        for layer in &page.layers {
            collect_text_spans(&layer.objects, page.area, &mut spans);
        }
        Ok(spans)
    }

    /// Extract full plain text of a page.
    pub fn extract_page_text(&self, page_index: usize) -> Result<String> {
        let spans = self.extract_text_spans(page_index)?;
        Ok(spans
            .into_iter()
            .map(|s| s.text)
            .collect::<Vec<_>>()
            .join("\n"))
    }

    /// Case-insensitive full-text search across all pages.
    pub fn search_text(&self, query: &str) -> Vec<SearchHit> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for page_idx in 0..self.parsed.pages.len() {
            if let Ok(spans) = self.extract_text_spans(page_idx) {
                for span in spans {
                    let hay = span.text.to_lowercase();
                    if hay.contains(&needle) {
                        hits.push(SearchHit {
                            page_index: page_idx,
                            matched_text: query.trim().to_string(),
                            context: span.text,
                            bounds: span.bounds,
                        });
                    }
                }
            }
        }
        hits
    }

    /// Return deduplicated non-whitespace characters on a page that cannot be resolved
    /// to a glyph outline in embedded or fallback fonts (e.g. rare CJK ExtA/ExtB characters
    /// excluded from web subset fonts).
    pub fn missing_glyphs_on_page(&self, page_index: usize) -> Vec<char> {
        let Some(page) = self.parsed.pages.get(page_index) else {
            return Vec::new();
        };
        let mut missing = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for tref in &page.templates {
            if let Some(tp) = self.parsed.templates.get(&tref.template_id) {
                for layer in &tp.layers {
                    collect_missing_glyphs(&layer.objects, &self.fonts, &mut seen, &mut missing);
                }
            }
        }
        for layer in &page.layers {
            collect_missing_glyphs(&layer.objects, &self.fonts, &mut seen, &mut missing);
        }
        missing
    }
}

fn collect_missing_glyphs(
    objects: &[PageObject],
    fonts: &FontManager,
    seen: &mut std::collections::HashSet<char>,
    out: &mut Vec<char>,
) {
    for obj in objects {
        match obj {
            PageObject::Text(t) => {
                if !t.common.visible {
                    continue;
                }
                let mut global_cp = 0usize;
                for tc in &t.text_codes {
                    let chars: Vec<char> = tc.text.chars().collect();
                    for (local_i, &ch) in chars.iter().enumerate() {
                        if ch.is_whitespace() || ch.is_control() {
                            continue;
                        }
                        let cp_pos = global_cp + local_i;
                        let covered_by_cg = t.cg_transforms.iter().any(|cg| {
                            let count = cg.code_count.max(1);
                            cp_pos >= cg.code_position
                                && cp_pos < cg.code_position + count
                                && cg.glyphs.len() == count
                                && fonts
                                    .resolve_explicit_gid(&t.font_id, cg.glyphs[cp_pos - cg.code_position])
                                    .and_then(|(fd, gid)| fd.glyph_outline(gid))
                                    .is_some()
                        });
                        if covered_by_cg {
                            continue;
                        }
                        let has_unicode = fonts
                            .resolve_char(&t.font_id, ch)
                            .and_then(|(fd, gid)| fd.glyph_outline(gid))
                            .is_some();
                        if !has_unicode && seen.insert(ch) {
                            out.push(ch);
                        }
                    }
                    global_cp += chars.len();
                }
            }
            PageObject::PageBlock { objects: inner, .. } => {
                collect_missing_glyphs(inner, fonts, seen, out);
            }
            _ => {}
        }
    }
}

fn collect_text_spans(objects: &[PageObject], page_area: Box2D, out: &mut Vec<TextSpan>) {
    for obj in objects {
        match obj {
            PageObject::Text(t) => {
                if !t.common.visible {
                    continue;
                }
                let text: String = t
                    .text_codes
                    .iter()
                    .map(|tc| tc.text.as_str())
                    .collect::<Vec<_>>()
                    .join("");
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let b = t.common.boundary;
                out.push(TextSpan {
                    text: trimmed.to_string(),
                    bounds: Box2D::new(b.x - page_area.x, b.y - page_area.y, b.w, b.h),
                    font_size: t.size,
                });
            }
            PageObject::PageBlock { objects: inner, .. } => {
                collect_text_spans(inner, page_area, out);
            }
            _ => {}
        }
    }
}
