//! Core OFD (GB/T 33190-2016) data model.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// 2D rectangle in mm (OFD `ST_Box`: x y w h).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Box2D {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Box2D {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_valid_page_area(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.w > 0.0
            && self.h > 0.0
    }

    pub fn a4() -> Self {
        Self::new(0.0, 0.0, 210.0, 297.0)
    }
}

/// 2D affine matrix `[a, b, c, d, e, f]` matching OFD `CTM` and SVG/Canvas2D.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Matrix2D {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Default for Matrix2D {
    fn default() -> Self {
        Self::identity()
    }
}

impl Matrix2D {
    pub const fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }

    pub fn to_ts(self) -> tiny_skia::Transform {
        tiny_skia::Transform::from_row(
            self.a as f32,
            self.b as f32,
            self.c as f32,
            self.d as f32,
            self.e as f32,
            self.f as f32,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0, a: 255 };
    pub const WHITE: Self = Self { r: 255, g: 255, b: 255, a: 255 };

    pub fn to_skia(self, extra_alpha: f32) -> tiny_skia::Color {
        let a = ((self.a as f32 / 255.0) * extra_alpha).clamp(0.0, 1.0);
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, (a * 255.0).round() as u8)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GradientStop {
    pub position: f64,
    pub color: Rgba,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AxialGradient {
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub extend: u8,
    pub stops: Vec<GradientStop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadialGradient {
    pub start_point: (f64, f64),
    pub end_point: (f64, f64),
    pub start_radius: f64,
    pub end_radius: f64,
    pub extend: u8,
    pub stops: Vec<GradientStop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GouraudPoint {
    pub x: f64,
    pub y: f64,
    pub edge_flag: u8,
    pub color: Rgba,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GouraudGradient {
    pub points: Vec<GouraudPoint>,
    pub back_color: Option<Rgba>,
    pub extend: u8,
}

#[derive(Debug, Clone)]
pub struct PatternSpec {
    pub width: f64,
    pub height: f64,
    pub x_step: f64,
    pub y_step: f64,
    pub reflect_method: String,
    pub relative_to: String,
    pub ctm: Option<Matrix2D>,
    pub cell_objects: Vec<PageObject>,
}

#[derive(Debug, Clone)]
pub enum Paint {
    Color(Rgba),
    Axial(AxialGradient),
    Radial(RadialGradient),
    Gouraud(GouraudGradient),
    Pattern(PatternSpec),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DocInfo {
    pub doc_id: String,
    pub title: String,
    pub author: String,
    pub subject: String,
    pub abstract_text: String,
    pub creation_date: String,
    pub mod_date: String,
    pub doc_usage: String,
    pub creator: String,
    pub creator_version: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontDef {
    pub id: String,
    pub font_name: String,
    pub family_name: Option<String>,
    pub charset: Option<String>,
    pub italic: bool,
    pub bold: bool,
    pub serif: bool,
    pub fixed_width: bool,
    pub font_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaDef {
    pub id: String,
    pub media_type: String,
    pub format: Option<String>,
    pub media_file: String,
}

#[derive(Debug, Clone, Default)]
pub struct DrawParamDef {
    pub id: String,
    pub relative: Option<String>,
    pub line_width: Option<f64>,
    pub join: Option<String>,
    pub cap: Option<String>,
    pub miter_limit: Option<f64>,
    pub dash_offset: Option<f64>,
    pub dash_pattern: Option<Vec<f64>>,
    pub fill_color: Option<Paint>,
    pub stroke_color: Option<Paint>,
}

#[derive(Debug, Clone, Default)]
pub struct ResourceStore {
    pub fonts: HashMap<String, FontDef>,
    pub media: HashMap<String, MediaDef>,
    pub draw_params: HashMap<String, DrawParamDef>,
}

impl ResourceStore {
    /// Resolve a `DrawParam` inheritance chain (`Relative` pointers).
    pub fn resolve_draw_param(&self, id: Option<&str>) -> ResolvedDrawStyle {
        let mut style = ResolvedDrawStyle::default();
        let Some(start_id) = id else { return style; };

        let mut chain = Vec::new();
        let mut cur = Some(start_id);
        let mut visited = 0;
        while let Some(cid) = cur {
            if visited > 32 {
                break;
            }
            if let Some(dp) = self.draw_params.get(cid) {
                chain.push(dp);
                cur = dp.relative.as_deref();
                visited += 1;
            } else {
                break;
            }
        }

        // Apply base first, derived last.
        for dp in chain.into_iter().rev() {
            if let Some(lw) = dp.line_width {
                style.line_width = lw;
            }
            if let Some(ref j) = dp.join {
                style.line_join = j.clone();
            }
            if let Some(ref c) = dp.cap {
                style.line_cap = c.clone();
            }
            if let Some(ml) = dp.miter_limit {
                style.miter_limit = ml;
            }
            if let Some(doff) = dp.dash_offset {
                style.dash_offset = doff;
            }
            if let Some(ref pat) = dp.dash_pattern {
                style.dash_pattern = pat.clone();
            }
            if let Some(ref fc) = dp.fill_color {
                style.fill_color = fc.clone();
            }
            if let Some(ref sc) = dp.stroke_color {
                style.stroke_color = sc.clone();
            }
        }
        style
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedDrawStyle {
    pub line_width: f64,
    pub line_cap: String,
    pub line_join: String,
    pub miter_limit: f64,
    pub dash_offset: f64,
    pub dash_pattern: Vec<f64>,
    pub fill_color: Paint,
    pub stroke_color: Paint,
    pub alpha: f32,
}

impl Default for ResolvedDrawStyle {
    fn default() -> Self {
        Self {
            line_width: 0.353,
            line_cap: "Butt".to_string(),
            line_join: "Miter".to_string(),
            miter_limit: 4.234,
            dash_offset: 0.0,
            dash_pattern: Vec::new(),
            fill_color: Paint::Color(Rgba::BLACK),
            stroke_color: Paint::Color(Rgba::BLACK),
            alpha: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerKind {
    Background,
    Body,
    Foreground,
    Custom,
}

impl LayerKind {
    pub fn from_type_attr(s: Option<&str>) -> Self {
        match s.unwrap_or("Body").trim() {
            "Background" => Self::Background,
            "Foreground" => Self::Foreground,
            "Custom" => Self::Custom,
            _ => Self::Body,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Background => "背景层",
            Self::Body => "正文层",
            Self::Foreground => "前景层",
            Self::Custom => "自定义层",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipItem {
    pub abbreviated_data: String,
    pub ctm: Option<Matrix2D>,
    pub boundary: Option<Box2D>,
}

#[derive(Debug, Clone)]
pub struct GraphicCommon {
    pub id: String,
    pub boundary: Box2D,
    pub ctm: Option<Matrix2D>,
    pub draw_param: Option<String>,
    pub line_width: Option<f64>,
    pub cap: Option<String>,
    pub join: Option<String>,
    pub miter_limit: Option<f64>,
    pub dash_offset: Option<f64>,
    pub dash_pattern: Option<Vec<f64>>,
    pub alpha: f32,
    pub visible: bool,
    pub clips: Vec<ClipItem>,
}

impl Default for GraphicCommon {
    fn default() -> Self {
        Self {
            id: String::new(),
            boundary: Box2D::default(),
            ctm: None,
            draw_param: None,
            line_width: None,
            cap: None,
            join: None,
            miter_limit: None,
            dash_offset: None,
            dash_pattern: None,
            alpha: 1.0,
            visible: true,
            clips: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PathObject {
    pub common: GraphicCommon,
    pub abbreviated_data: String,
    pub fill: bool,
    pub stroke: bool,
    pub rule: String,
    pub fill_color: Option<Paint>,
    pub stroke_color: Option<Paint>,
}

#[derive(Debug, Clone)]
pub struct TextCode {
    pub x: f64,
    pub y: f64,
    pub delta_x: Vec<f64>,
    pub delta_y: Vec<f64>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct CgTransform {
    pub code_position: usize,
    pub glyph_count: usize,
    pub code_count: usize,
    pub glyphs: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct TextObject {
    pub common: GraphicCommon,
    pub font_id: String,
    pub size: f64,
    pub stroke: bool,
    pub fill: bool,
    pub h_scale: f64,
    pub read_direction: i32,
    pub char_direction: i32,
    pub weight: u32,
    pub italic: bool,
    pub fill_color: Option<Paint>,
    pub stroke_color: Option<Paint>,
    pub cg_transforms: Vec<CgTransform>,
    pub text_codes: Vec<TextCode>,
}

#[derive(Debug, Clone)]
pub struct ImageBorder {
    pub line_width: f64,
    pub color: Rgba,
    pub dash_offset: f64,
    pub dash_pattern: Vec<f64>,
    pub horiz_corner_radius: f64,
    pub vert_corner_radius: f64,
}

#[derive(Debug, Clone)]
pub struct ImageObject {
    pub common: GraphicCommon,
    pub resource_id: String,
    pub substitution: Option<String>,
    pub image_mask: Option<String>,
    pub border: Option<ImageBorder>,
}

#[derive(Debug, Clone)]
pub enum PageObject {
    Path(PathObject),
    Text(TextObject),
    Image(ImageObject),
    PageBlock {
        id: String,
        objects: Vec<PageObject>,
    },
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub id: String,
    pub kind: LayerKind,
    pub draw_param: Option<String>,
    pub objects: Vec<PageObject>,
}

#[derive(Debug, Clone)]
pub struct TemplateRef {
    pub template_id: String,
    pub z_order: LayerKind,
}

#[derive(Debug, Clone)]
pub struct TemplatePage {
    pub id: String,
    pub name: Option<String>,
    pub z_order: LayerKind,
    pub base_loc: String,
    pub area: Option<Box2D>,
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone)]
pub struct Page {
    pub index: usize,
    pub id: String,
    pub base_loc: String,
    pub area: Box2D,
    pub templates: Vec<TemplateRef>,
    pub layers: Vec<Layer>,
    pub annot_loc: Option<String>,
    pub annotations: Vec<Layer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutlineItem {
    pub title: String,
    pub page_id: Option<String>,
    pub page_index: Option<usize>,
    pub children: Vec<OutlineItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkItem {
    pub name: String,
    pub page_id: Option<String>,
    pub page_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentItem {
    pub id: String,
    pub name: String,
    pub format: Option<String>,
    pub size_bytes: Option<u64>,
    pub file_loc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignatureRef {
    pub id: String,
    pub sig_type: String,
    pub base_loc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    /// Bounding box in page mm coordinates `(x, y, w, h)`.
    pub bounds: Box2D,
    pub font_size: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub page_index: usize,
    pub matched_text: String,
    pub context: String,
    /// Bounding box in page mm coordinates.
    pub bounds: Box2D,
}

#[derive(Debug, Clone, Copy)]
pub struct LayerVisibility {
    pub show_background: bool,
    pub show_body: bool,
    pub show_foreground: bool,
    pub show_templates: bool,
    pub show_annotations: bool,
    pub show_stamps: bool,
}

impl Default for LayerVisibility {
    fn default() -> Self {
        Self {
            show_background: true,
            show_body: true,
            show_foreground: true,
            show_templates: true,
            show_annotations: true,
            show_stamps: true,
        }
    }
}

impl LayerVisibility {
    pub fn shows_kind(&self, kind: LayerKind) -> bool {
        match kind {
            LayerKind::Background => self.show_background,
            LayerKind::Body | LayerKind::Custom => self.show_body,
            LayerKind::Foreground => self.show_foreground,
        }
    }
}
