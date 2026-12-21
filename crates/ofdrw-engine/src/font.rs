//! Font resolution and vector glyph outline extraction via `ttf-parser`.
//! Loads embedded OFD fonts first, then falls back to OS fonts (Windows `C:\Windows\Fonts`, Linux `/usr/share/fonts`).

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use tiny_skia::{Path, PathBuilder};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::container::ZipContainer;
use crate::model::ResourceStore;

/// Cached font data bytes (supports TTC collections via `face_index`).
#[derive(Clone)]
pub struct FontData {
    pub bytes: Arc<Vec<u8>>,
    pub face_index: u32,
    pub is_embedded: bool,
}

impl FontData {
    pub fn units_per_em(&self) -> f32 {
        Face::parse(&self.bytes, self.face_index)
            .map(|f| f.units_per_em().max(1) as f32)
            .unwrap_or(1000.0)
    }

    pub fn glyph_for_char(&self, ch: char) -> Option<GlyphId> {
        let face = Face::parse(&self.bytes, self.face_index).ok()?;
        face.glyph_index(ch)
    }

    /// Return horizontal advance in font units.
    pub fn glyph_advance(&self, gid: GlyphId) -> f32 {
        Face::parse(&self.bytes, self.face_index)
            .ok()
            .and_then(|f| f.glyph_hor_advance(gid))
            .map(|a| a as f32)
            .unwrap_or_else(|| self.units_per_em() * 0.5)
    }

    /// Extract glyph outline in font coordinates (y-up, unscaled).
    pub fn glyph_outline(&self, gid: GlyphId) -> Option<Path> {
        let face = Face::parse(&self.bytes, self.face_index).ok()?;
        let mut builder = SkiaOutlineBuilder::new();
        face.outline_glyph(gid, &mut builder)?;
        builder.finish()
    }
}

struct SkiaOutlineBuilder {
    pb: PathBuilder,
    has_cmd: bool,
}

impl SkiaOutlineBuilder {
    fn new() -> Self {
        Self {
            pb: PathBuilder::new(),
            has_cmd: false,
        }
    }

    fn finish(self) -> Option<Path> {
        if self.has_cmd {
            self.pb.finish()
        } else {
            None
        }
    }
}

impl OutlineBuilder for SkiaOutlineBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb.move_to(x, y);
        self.has_cmd = true;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.pb.line_to(x, y);
        self.has_cmd = true;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pb.quad_to(x1, y1, x, y);
        self.has_cmd = true;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(x1, y1, x2, y2, x, y);
        self.has_cmd = true;
    }

    fn close(&mut self) {
        self.pb.close();
    }
}

/// Manages embedded fonts from an OFD archive and system fallback fonts.
pub struct FontManager {
    embedded: HashMap<String, FontData>,
    fallback_chain: Vec<FontData>,
}

impl FontManager {
    pub fn new(container: &ZipContainer, resources: &ResourceStore) -> Self {
        let mut embedded = HashMap::new();
        for (id, def) in &resources.fonts {
            if let Some(ref file_loc) = def.font_file {
                if let Some(bytes) = container.read_bytes_opt(file_loc) {
                    if Face::parse(&bytes, 0).is_ok() {
                        embedded.insert(
                            id.clone(),
                            FontData {
                                bytes: Arc::new(bytes),
                                face_index: 0,
                                is_embedded: true,
                            },
                        );
                    }
                }
            }
        }
        let fallback_chain = system_fallback_fonts();
        Self {
            embedded,
            fallback_chain,
        }
    }

    /// Resolve a glyph by explicit font ID + character (tries embedded font, then OS fallbacks).
    pub fn resolve_char(&self, font_id: &str, ch: char) -> Option<(&FontData, GlyphId)> {
        if let Some(fd) = self.embedded.get(font_id) {
            if let Some(gid) = fd.glyph_for_char(ch) {
                if gid.0 != 0 {
                    return Some((fd, gid));
                }
            }
        }
        for fd in &self.fallback_chain {
            if let Some(gid) = fd.glyph_for_char(ch) {
                if gid.0 != 0 {
                    return Some((fd, gid));
                }
            }
        }
        // Last resort: check any other embedded font in the document.
        for fd in self.embedded.values() {
            if let Some(gid) = fd.glyph_for_char(ch) {
                if gid.0 != 0 {
                    return Some((fd, gid));
                }
            }
        }
        None
    }

    /// Refresh the fallback chain with any fonts registered via `register_fallback_font_bytes`
    /// after this document was opened.
    pub fn refresh_fallback_fonts(&mut self) {
        self.fallback_chain = system_fallback_fonts();
    }

    /// Resolve an explicit glyph ID from `CGTransform` if the font is embedded.
    /// Treats GID 0 (`.notdef`) as unresolved so callers can fall back to Unicode lookup.
    pub fn resolve_explicit_gid(&self, font_id: &str, gid_num: u32) -> Option<(&FontData, GlyphId)> {
        let fd = self.embedded.get(font_id)?;
        if gid_num == 0 || gid_num > u16::MAX as u32 {
            return None;
        }
        Some((fd, GlyphId(gid_num as u16)))
    }

    pub fn primary_font(&self, font_id: &str) -> Option<&FontData> {
        self.embedded
            .get(font_id)
            .or_else(|| self.fallback_chain.first())
    }
}

/// Decompress WOFF1/WOFF2 font bytes into raw TTF/OTF bytes if needed.
fn decode_font_bytes(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.starts_with(b"wOF2") {
        wuff::decompress_woff2(&bytes).ok()
    } else if bytes.starts_with(b"wOFF") {
        wuff::decompress_woff1(&bytes).ok()
    } else {
        Some(bytes)
    }
}

/// Global extra fallback fonts registered at runtime (e.g. fetched in WASM browsers).
fn extra_fallback_fonts() -> &'static std::sync::RwLock<Vec<FontData>> {
    static EXTRA: OnceLock<std::sync::RwLock<Vec<FontData>>> = OnceLock::new();
    EXTRA.get_or_init(|| std::sync::RwLock::new(Vec::new()))
}

/// Register a TTF/OTF/TTC/WOFF/WOFF2 font buffer as a global fallback font (used by WASM web builds).
/// Returns `true` if the font was successfully decoded and validated by `ttf-parser`.
pub fn register_fallback_font_bytes(bytes: Vec<u8>) -> bool {
    let Some(raw) = decode_font_bytes(bytes) else {
        return false;
    };
    if Face::parse(&raw, 0).is_err() {
        return false;
    }
    if let Ok(mut guard) = extra_fallback_fonts().write() {
        guard.push(FontData {
            bytes: Arc::new(raw),
            face_index: 0,
            is_embedded: false,
        });
        return true;
    }
    false
}

/// Discover OS CJK and Latin fallback fonts (cached globally once), plus any fonts
/// registered at runtime via [`register_fallback_font_bytes`].
pub fn system_fallback_fonts() -> Vec<FontData> {
    let mut out = Vec::new();
    if let Ok(extra) = extra_fallback_fonts().read() {
        out.extend(extra.iter().cloned());
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        static CACHE: OnceLock<Vec<FontData>> = OnceLock::new();
        let os_fonts = CACHE.get_or_init(|| {
            let candidates: Vec<&str> = if cfg!(target_os = "windows") {
                vec![
                    r"C:\Windows\Fonts\simsun.ttc",
                    r"C:\Windows\Fonts\msyh.ttc",
                    r"C:\Windows\Fonts\simhei.ttf",
                    r"C:\Windows\Fonts\simkai.ttf",
                    r"C:\Windows\Fonts\simfang.ttf",
                    r"C:\Windows\Fonts\times.ttf",
                    r"C:\Windows\Fonts\arial.ttf",
                    r"C:\Windows\Fonts\segoeui.ttf",
                ]
            } else {
                vec![
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
                    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
                    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                ]
            };

            let mut list = Vec::new();
            for path_str in candidates {
                let path = PathBuf::from(path_str);
                if let Ok(bytes) = std::fs::read(&path) {
                    if Face::parse(&bytes, 0).is_ok() {
                        list.push(FontData {
                            bytes: Arc::new(bytes),
                            face_index: 0,
                            is_embedded: false,
                        });
                    }
                }
            }
            list
        });
        out.extend(os_fonts.iter().cloned());
    }

    out
}
