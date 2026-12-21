//! WebAssembly bindings exposing `ofdrw-engine` and `ofdrw-crypto` to browsers.

use js_sys::{Array, Uint8Array};
use ofdrw_engine::{register_fallback_font_bytes, LayerVisibility, OfdDocument, OfdError};
use wasm_bindgen::prelude::*;

/// Register a TTF/OTF/TTC fallback font buffer for rendering OFD documents
/// that do not embed their own fonts (e.g. Source Han Serif/Sans SC).
#[wasm_bindgen(js_name = registerFallbackFont)]
pub fn register_fallback_font(bytes: &[u8]) -> bool {
    register_fallback_font_bytes(bytes.to_vec())
}

/// Build a `LayerVisibility` struct from individual boolean flags.
fn make_visibility(
    show_templates: bool,
    show_background: bool,
    show_body: bool,
    show_foreground: bool,
    show_annotations: bool,
    show_stamps: bool,
) -> LayerVisibility {
    LayerVisibility {
        show_templates,
        show_background,
        show_body,
        show_foreground,
        show_annotations,
        show_stamps,
    }
}

fn to_js_err(err: OfdError) -> JsValue {
    match err {
        OfdError::Encrypted => JsValue::from_str("ENCRYPTED"),
        other => JsValue::from_str(&other.to_string()),
    }
}

#[wasm_bindgen]
pub struct WasmOfdDocument {
    inner: OfdDocument,
}

#[wasm_bindgen]
impl WasmOfdDocument {
    /// Open an unencrypted OFD archive from raw bytes.
    /// Throws `"ENCRYPTED"` if the package declares encryption.
    pub fn open(bytes: &[u8], file_name: &str) -> Result<WasmOfdDocument, JsValue> {
        let inner = OfdDocument::open_bytes(bytes.to_vec(), file_name).map_err(to_js_err)?;
        Ok(Self { inner })
    }

    /// Open an encrypted OFD archive using a password (and optional username).
    #[wasm_bindgen(js_name = openWithPassword)]
    pub fn open_with_password(
        bytes: &[u8],
        file_name: &str,
        password: &str,
        user_name: Option<String>,
    ) -> Result<WasmOfdDocument, JsValue> {
        let inner = OfdDocument::open_bytes_with_password(
            bytes.to_vec(),
            file_name,
            password,
            user_name.as_deref(),
        )
        .map_err(to_js_err)?;
        Ok(Self { inner })
    }

    #[wasm_bindgen(js_name = fileName)]
    pub fn file_name(&self) -> String {
        self.inner.file_name.clone()
    }

    #[wasm_bindgen(js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.inner.page_count()
    }

    #[wasm_bindgen(js_name = refreshFallbackFonts)]
    pub fn refresh_fallback_fonts(&mut self) {
        self.inner.refresh_fallback_fonts();
    }

    /// Returns `[widthMm, heightMm]` for the given 0-based page index.
    #[wasm_bindgen(js_name = pageSizeMm)]
    pub fn page_size_mm(&self, page_index: usize) -> Result<Array, JsValue> {
        let (w, h) = self.inner.page_size_mm(page_index).map_err(to_js_err)?;
        let arr = Array::new();
        arr.push(&JsValue::from_f64(w));
        arr.push(&JsValue::from_f64(h));
        Ok(arr)
    }

    #[wasm_bindgen(js_name = docInfoJson)]
    pub fn doc_info_json(&self) -> String {
        serde_json::to_string(self.inner.doc_info()).unwrap_or_else(|_| "{}".to_string())
    }

    #[wasm_bindgen(js_name = encryptionJson)]
    pub fn encryption_json(&self) -> String {
        serde_json::to_string(&self.inner.encryption).unwrap_or_else(|_| "{}".to_string())
    }

    #[wasm_bindgen(js_name = outlinesJson)]
    pub fn outlines_json(&self) -> String {
        serde_json::to_string(self.inner.outlines()).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen(js_name = bookmarksJson)]
    pub fn bookmarks_json(&self) -> String {
        serde_json::to_string(self.inner.bookmarks()).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen(js_name = attachmentsJson)]
    pub fn attachments_json(&self) -> String {
        serde_json::to_string(self.inner.attachments()).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen(js_name = readAttachment)]
    pub fn read_attachment(&self, index: usize) -> Result<Uint8Array, JsValue> {
        let item = self
            .inner
            .attachments()
            .get(index)
            .ok_or_else(|| JsValue::from_str("Attachment index out of range"))?;
        let bytes = self.inner.read_attachment(item).map_err(to_js_err)?;
        Ok(Uint8Array::from(bytes.as_slice()))
    }

    #[wasm_bindgen(js_name = signaturesJson)]
    pub fn signatures_json(&self) -> String {
        let list: Vec<serde_json::Value> = self
            .inner
            .signatures
            .iter()
            .map(|s| {
                let mut v = serde_json::to_value(s).unwrap_or(serde_json::Value::Null);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert(
                        "has_seal_image".to_string(),
                        serde_json::Value::Bool(s.seal_image.is_some()),
                    );
                    if let Some((ref ext, _)) = s.seal_image {
                        obj.insert("seal_ext".to_string(), serde_json::Value::String(ext.clone()));
                    }
                }
                v
            })
            .collect();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    /// Return raw seal image bytes (or rendered PNG bytes when the seal is an embedded OFD vector seal).
    #[wasm_bindgen(js_name = sealPreviewPng)]
    pub fn seal_preview_png(&self, sig_index: usize) -> Option<Uint8Array> {
        let sig = self.inner.signatures.get(sig_index)?;
        let (ref ext, ref bytes) = sig.seal_image.as_ref()?;
        if ext == "ofd" {
            let seal_doc = OfdDocument::open_bytes(bytes.clone(), "seal.ofd").ok()?;
            let rendered = seal_doc
                .render_page_transparent(0, 120.0, LayerVisibility::default())
                .ok()?;
            let png = rendered.encode_png().ok()?;
            Some(Uint8Array::from(png.as_slice()))
        } else {
            Some(Uint8Array::from(bytes.as_slice()))
        }
    }

    /// Render a page to straight RGBA8 bytes. Returns an object `{ width, height, data }`.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = renderPageRgba)]
    pub fn render_page_rgba(
        &self,
        page_index: usize,
        dpi: f32,
        show_templates: bool,
        show_background: bool,
        show_body: bool,
        show_foreground: bool,
        show_annotations: bool,
        show_stamps: bool,
    ) -> Result<JsValue, JsValue> {
        let vis = make_visibility(
            show_templates,
            show_background,
            show_body,
            show_foreground,
            show_annotations,
            show_stamps,
        );
        let rendered = self
            .inner
            .render_page(page_index, dpi, vis)
            .map_err(to_js_err)?;
        let obj = js_sys::Object::new();
        js_sys::Reflect::set(&obj, &"width".into(), &JsValue::from(rendered.width))?;
        js_sys::Reflect::set(&obj, &"height".into(), &JsValue::from(rendered.height))?;
        let data = Uint8Array::from(rendered.rgba.as_slice());
        js_sys::Reflect::set(&obj, &"data".into(), &data)?;
        Ok(obj.into())
    }

    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = renderPagePng)]
    pub fn render_page_png(
        &self,
        page_index: usize,
        dpi: f32,
        show_templates: bool,
        show_background: bool,
        show_body: bool,
        show_foreground: bool,
        show_annotations: bool,
        show_stamps: bool,
    ) -> Result<Uint8Array, JsValue> {
        let vis = make_visibility(
            show_templates,
            show_background,
            show_body,
            show_foreground,
            show_annotations,
            show_stamps,
        );
        let rendered = self
            .inner
            .render_page(page_index, dpi, vis)
            .map_err(to_js_err)?;
        let png = rendered.encode_png().map_err(to_js_err)?;
        Ok(Uint8Array::from(png.as_slice()))
    }

    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = exportPdf)]
    pub fn export_pdf(
        &self,
        dpi: f32,
        show_templates: bool,
        show_background: bool,
        show_body: bool,
        show_foreground: bool,
        show_annotations: bool,
        show_stamps: bool,
    ) -> Result<Uint8Array, JsValue> {
        let vis = make_visibility(
            show_templates,
            show_background,
            show_body,
            show_foreground,
            show_annotations,
            show_stamps,
        );
        let pdf = self.inner.export_pdf(dpi, vis).map_err(to_js_err)?;
        Ok(Uint8Array::from(pdf.as_slice()))
    }

    #[wasm_bindgen(js_name = searchTextJson)]
    pub fn search_text_json(&self, query: &str) -> String {
        let hits = self.inner.search_text(query);
        serde_json::to_string(&hits).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen(js_name = warningsJson)]
    pub fn warnings_json(&self) -> String {
        serde_json::to_string(self.inner.warnings()).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen(js_name = missingGlyphsJson)]
    pub fn missing_glyphs_json(&self, page_index: usize) -> String {
        let items: Vec<serde_json::Value> = self
            .inner
            .missing_glyphs_on_page(page_index)
            .into_iter()
            .map(|ch| {
                serde_json::json!({
                    "char": ch.to_string(),
                    "codePoint": format!("U+{:04X}", ch as u32),
                })
            })
            .collect();
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
    }
}
