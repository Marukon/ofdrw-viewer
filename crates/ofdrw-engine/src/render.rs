//! Pure Rust 2D renderer using `tiny-skia`.
//! Converts OFD mm coordinates to pixels using `scale = dpi / 25.4`.

use std::collections::HashMap;
use std::sync::Arc;

use image::RgbaImage;
use ofdrw_crypto::SignatureReport;
use tiny_skia::{
    FillRule, FilterQuality, GradientStop as SkiaStop, LineCap, LineJoin, LinearGradient, Mask,
    Path, PathBuilder, Pattern, Pixmap, PixmapPaint, Point, RadialGradient, Rect, Shader,
    SpreadMode, Stroke, StrokeDash, Transform,
};

use crate::container::ZipContainer;
use crate::font::FontManager;
use crate::model::*;
use crate::path_parse::parse_abbreviated_data;

const MM_PER_INCH: f64 = 25.4;
const SYNTHETIC_ITALIC_SKEW: f32 = 0.21255656; // tan(12 deg)
const SYNTHETIC_BOLD_FACTOR: f32 = 0.02;

pub struct RenderContext<'a> {
    pub container: &'a ZipContainer,
    pub resources: &'a ResourceStore,
    pub templates: &'a HashMap<String, TemplatePage>,
    pub fonts: &'a FontManager,
    pub signatures: &'a [SignatureReport],
    pub visibility: LayerVisibility,
    pub image_cache: HashMap<String, Arc<RgbaImage>>,
    pub dpi: f32,
    pub transparent_bg: bool,
}

impl<'a> RenderContext<'a> {
    pub fn render_page(&mut self, page: &Page, dpi: f32) -> Option<Pixmap> {
        self.dpi = dpi;
        let scale = (dpi as f64 / MM_PER_INCH) as f32;
        let width_px = (page.area.w as f32 * scale).ceil().max(1.0) as u32;
        let height_px = (page.area.h as f32 * scale).ceil().max(1.0) as u32;
        let width_px = width_px.min(12_000);
        let height_px = height_px.min(12_000);

        let mut pixmap = Pixmap::new(width_px, height_px)?;
        if !self.transparent_bg {
            pixmap.fill(tiny_skia::Color::WHITE);
        }

        let base_transform = Transform::from_scale(scale, scale)
            .pre_translate(-(page.area.x as f32), -(page.area.y as f32));

        // 1. Background templates
        if self.visibility.show_templates {
            for tref in &page.templates {
                if tref.z_order == LayerKind::Background {
                    if let Some(tp) = self.templates.get(&tref.template_id) {
                        for layer in &tp.layers {
                            self.render_layer(&mut pixmap, layer, base_transform, None);
                        }
                    }
                }
            }
        }

        // 2. Page Background layers
        if self.visibility.show_background {
            for layer in &page.layers {
                if layer.kind == LayerKind::Background {
                    self.render_layer(&mut pixmap, layer, base_transform, None);
                }
            }
        }

        // 3. Body templates
        if self.visibility.show_templates {
            for tref in &page.templates {
                if tref.z_order == LayerKind::Body || tref.z_order == LayerKind::Custom {
                    if let Some(tp) = self.templates.get(&tref.template_id) {
                        for layer in &tp.layers {
                            self.render_layer(&mut pixmap, layer, base_transform, None);
                        }
                    }
                }
            }
        }

        // 4. Page Body & Custom layers
        if self.visibility.show_body {
            for layer in &page.layers {
                if layer.kind == LayerKind::Body || layer.kind == LayerKind::Custom {
                    self.render_layer(&mut pixmap, layer, base_transform, None);
                }
            }
        }

        // 5. Foreground templates
        if self.visibility.show_templates {
            for tref in &page.templates {
                if tref.z_order == LayerKind::Foreground {
                    if let Some(tp) = self.templates.get(&tref.template_id) {
                        for layer in &tp.layers {
                            self.render_layer(&mut pixmap, layer, base_transform, None);
                        }
                    }
                }
            }
        }

        // 6. Page Foreground layers
        if self.visibility.show_foreground {
            for layer in &page.layers {
                if layer.kind == LayerKind::Foreground {
                    self.render_layer(&mut pixmap, layer, base_transform, None);
                }
            }
        }

        // 7. Annotations
        if self.visibility.show_annotations {
            for layer in &page.annotations {
                self.render_layer(&mut pixmap, layer, base_transform, None);
            }
        }

        // 8. Electronic Stamp Annotations (from verified/parsed Signature.xml + SES image)
        if self.visibility.show_stamps {
            self.render_stamp_overlays(&mut pixmap, page, base_transform);
        }

        Some(pixmap)
    }

    fn render_stamp_overlays(&self, pixmap: &mut Pixmap, page: &Page, base_transform: Transform) {
        for sig in self.signatures {
            let Some((ref ext, ref img_bytes)) = sig.seal_image else { continue; };

            let (rgba, force_source_over) = if ext == "ofd" {
                let Ok(seal_doc) = crate::document::OfdDocument::open_bytes(img_bytes.clone(), "seal.ofd") else {
                    continue;
                };
                if seal_doc.page_count() == 0 {
                    continue;
                }
                let Ok(rendered) = seal_doc.render_page_transparent(0, self.dpi.clamp(96.0, 300.0), LayerVisibility::default()) else {
                    continue;
                };
                let Some(img) = RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba) else {
                    continue;
                };
                (img, true)
            } else {
                let Ok(decoded) = image::load_from_memory(img_bytes) else { continue; };
                (decoded.to_rgba8(), false)
            };

            let (iw, ih) = (rgba.width(), rgba.height());
            if iw == 0 || ih == 0 {
                continue;
            }
            let blend_mode = if force_source_over || !uses_multiply_blend(&rgba) {
                tiny_skia::BlendMode::SourceOver
            } else {
                tiny_skia::BlendMode::Multiply
            };
            let Some(mut src_pixmap) = Pixmap::new(iw, ih) else { continue; };
            premultiply_rgba_into(&rgba, src_pixmap.data_mut());

            for sa in &sig.stamp_annots {
                if sa.page_ref != page.id {
                    continue;
                }
                let Some([bx, by, bw, bh]) = sa.boundary else { continue; };
                if bw <= 0.0 || bh <= 0.0 {
                    continue;
                }
                let t = base_transform
                    .pre_translate(bx as f32, by as f32)
                    .pre_scale((bw / iw as f64) as f32, (bh / ih as f64) as f32);

                // Support StampAnnot.Clip (e.g. 骑缝章 / split straddling seals)
                let clip_mask = sa.clip.and_then(|[cx, cy, cw, ch]| {
                    if cw <= 0.0 || ch <= 0.0 {
                        return None;
                    }
                    let mut mask = Mask::new(pixmap.width(), pixmap.height())?;
                    let rect = Rect::from_xywh(cx as f32, cy as f32, cw as f32, ch as f32)?;
                    let path = PathBuilder::from_rect(rect);
                    let mask_t = base_transform.pre_translate(bx as f32, by as f32);
                    mask.fill_path(&path, FillRule::Winding, true, mask_t);
                    Some(mask)
                });

                let paint = PixmapPaint {
                    opacity: 1.0,
                    blend_mode,
                    quality: FilterQuality::Bilinear,
                };
                pixmap.draw_pixmap(0, 0, src_pixmap.as_ref(), &paint, t, clip_mask.as_ref());
            }
        }
    }

    fn render_layer(
        &mut self,
        pixmap: &mut Pixmap,
        layer: &Layer,
        base_transform: Transform,
        mask: Option<&Mask>,
    ) {
        let base_style = self.resources.resolve_draw_param(layer.draw_param.as_deref());
        for obj in &layer.objects {
            self.render_object(pixmap, obj, base_transform, &base_style, mask);
        }
    }

    fn prepare_paint_backing(
        &mut self,
        spec: &Paint,
        boundary: &Box2D,
        extra_alpha: f32,
    ) -> Option<(Pixmap, SpreadMode, Transform)> {
        match spec {
            Paint::Pattern(pat) => {
                let scale = (self.dpi as f64 / MM_PER_INCH) as f32;
                let tile_w = ((pat.x_step as f32) * scale).ceil().clamp(1.0, 2048.0) as u32;
                let tile_h = ((pat.y_step as f32) * scale).ceil().clamp(1.0, 2048.0) as u32;
                let mut tile = Pixmap::new(tile_w, tile_h)?;
                let cell_t = Transform::from_scale(scale, scale);
                let default_style = ResolvedDrawStyle::default();
                for obj in &pat.cell_objects {
                    self.render_object(&mut tile, obj, cell_t, &default_style, None);
                }
                let spread = match pat.reflect_method.as_str() {
                    "Row" | "Column" | "RowAndColumn" => SpreadMode::Reflect,
                    _ => SpreadMode::Repeat,
                };
                let mut t = Transform::from_scale(1.0 / scale, 1.0 / scale);
                if let Some(ctm) = pat.ctm {
                    t = ctm.to_ts().pre_concat(t);
                }
                let _ = pat.relative_to;
                Some((tile, spread, t))
            }
            Paint::Gouraud(g) => {
                let w_mm = boundary.w.max(1.0);
                let h_mm = boundary.h.max(1.0);
                let scale = ((self.dpi as f64 / MM_PER_INCH).min(256.0 / w_mm.max(h_mm))).max(0.5) as f32;
                let pw = ((w_mm as f32) * scale).ceil().clamp(1.0, 1024.0) as u32;
                let ph = ((h_mm as f32) * scale).ceil().clamp(1.0, 1024.0) as u32;
                let pixmap = rasterize_gouraud_pixmap(g, pw, ph, scale, extra_alpha)?;
                let t = Transform::from_scale(1.0 / scale, 1.0 / scale);
                Some((pixmap, SpreadMode::Pad, t))
            }
            _ => None,
        }
    }

    fn render_object(
        &mut self,
        pixmap: &mut Pixmap,
        obj: &PageObject,
        parent_transform: Transform,
        parent_style: &ResolvedDrawStyle,
        parent_mask: Option<&Mask>,
    ) {
        match obj {
            PageObject::PageBlock { objects, .. } => {
                for child in objects {
                    self.render_object(pixmap, child, parent_transform, parent_style, parent_mask);
                }
            }
            PageObject::Path(p) => {
                if !p.common.visible {
                    return;
                }
                let style = self.merge_style(parent_style, &p.common);
                let obj_base = parent_transform.pre_translate(
                    p.common.boundary.x as f32,
                    p.common.boundary.y as f32,
                );
                let local_mask = build_clip_mask(pixmap.width(), pixmap.height(), obj_base, &p.common);
                let eff_mask = local_mask.as_ref().or(parent_mask);

                let obj_transform = match p.common.ctm {
                    Some(ctm) => obj_base.pre_concat(ctm.to_ts()),
                    None => obj_base,
                };

                if let Some(path) = parse_abbreviated_data(&p.abbreviated_data) {
                    if p.fill {
                        let paint_spec = p.fill_color.as_ref().unwrap_or(&style.fill_color);
                        let fill_rule = if p.rule.eq_ignore_ascii_case("Even-Odd")
                            || p.rule.eq_ignore_ascii_case("EvenOdd")
                        {
                            FillRule::EvenOdd
                        } else {
                            FillRule::Winding
                        };
                        let backing = self.prepare_paint_backing(paint_spec, &p.common.boundary, style.alpha);
                        let mut sk_paint = tiny_skia::Paint {
                            anti_alias: true,
                            ..Default::default()
                        };
                        if let Some((ref tile, spread, pat_transform)) = backing {
                            sk_paint.shader = Pattern::new(
                                tile.as_ref(),
                                spread,
                                FilterQuality::Bilinear,
                                1.0,
                                pat_transform,
                            );
                        } else {
                            apply_paint(&mut sk_paint, paint_spec, style.alpha, &p.common.boundary);
                        }
                        pixmap.fill_path(&path, &sk_paint, fill_rule, obj_transform, eff_mask);
                    }
                    if p.stroke {
                        let paint_spec = p.stroke_color.as_ref().unwrap_or(&style.stroke_color);
                        let backing = self.prepare_paint_backing(paint_spec, &p.common.boundary, style.alpha);
                        let mut sk_paint = tiny_skia::Paint {
                            anti_alias: true,
                            ..Default::default()
                        };
                        if let Some((ref tile, spread, pat_transform)) = backing {
                            sk_paint.shader = Pattern::new(
                                tile.as_ref(),
                                spread,
                                FilterQuality::Bilinear,
                                1.0,
                                pat_transform,
                            );
                        } else {
                            apply_paint(&mut sk_paint, paint_spec, style.alpha, &p.common.boundary);
                        }
                        let stroke = build_stroke(&style);
                        pixmap.stroke_path(&path, &sk_paint, &stroke, obj_transform, eff_mask);
                    }
                }
            }
            PageObject::Text(t) => {
                if !t.common.visible {
                    return;
                }
                let style = self.merge_style(parent_style, &t.common);
                let obj_base = parent_transform.pre_translate(
                    t.common.boundary.x as f32,
                    t.common.boundary.y as f32,
                );
                let local_mask = build_clip_mask(pixmap.width(), pixmap.height(), obj_base, &t.common);
                let eff_mask = local_mask.as_ref().or(parent_mask);

                let obj_transform = match t.common.ctm {
                    Some(ctm) => obj_base.pre_concat(ctm.to_ts()),
                    None => obj_base,
                };
                self.render_text_object(pixmap, t, &style, obj_transform, eff_mask);
            }
            PageObject::Image(img) => {
                if !img.common.visible {
                    return;
                }
                let obj_base = parent_transform.pre_translate(
                    img.common.boundary.x as f32,
                    img.common.boundary.y as f32,
                );
                let local_mask = build_clip_mask(pixmap.width(), pixmap.height(), obj_base, &img.common);
                let eff_mask = local_mask.as_ref().or(parent_mask);
                self.render_image_object(pixmap, img, obj_base, eff_mask);
            }
        }
    }

    fn merge_style(&self, parent: &ResolvedDrawStyle, common: &GraphicCommon) -> ResolvedDrawStyle {
        let mut s = if common.draw_param.is_some() {
            self.resources.resolve_draw_param(common.draw_param.as_deref())
        } else {
            parent.clone()
        };
        if let Some(lw) = common.line_width {
            s.line_width = lw;
        }
        if let Some(ref c) = common.cap {
            s.line_cap = c.clone();
        }
        if let Some(ref j) = common.join {
            s.line_join = j.clone();
        }
        if let Some(ml) = common.miter_limit {
            s.miter_limit = ml;
        }
        if let Some(doff) = common.dash_offset {
            s.dash_offset = doff;
        }
        if let Some(ref pat) = common.dash_pattern {
            s.dash_pattern = pat.clone();
        }
        s.alpha = parent.alpha * common.alpha;
        s
    }

    fn render_text_object(
        &self,
        pixmap: &mut Pixmap,
        t: &TextObject,
        style: &ResolvedDrawStyle,
        obj_transform: Transform,
        mask: Option<&Mask>,
    ) {
        let font_size = t.size as f32;
        if font_size <= 0.0 {
            return;
        }
        let h_scale = t.h_scale as f32;
        let is_bold = t.weight >= 600;
        let is_italic = t.italic;

        let (dir_x, dir_y): (f32, f32) = match t.read_direction {
            90 => (0.0, 1.0),
            180 => (-1.0, 0.0),
            270 => (0.0, -1.0),
            _ => (1.0, 0.0),
        };

        let mut fill_paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        apply_paint(
            &mut fill_paint,
            t.fill_color.as_ref().unwrap_or(&style.fill_color),
            style.alpha,
            &t.common.boundary,
        );

        let mut stroke_paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        apply_paint(
            &mut stroke_paint,
            t.stroke_color.as_ref().unwrap_or(&style.stroke_color),
            style.alpha,
            &t.common.boundary,
        );

        // Track codepoint offset across TextCodes for CGTransform lookup
        let mut global_cp = 0usize;

        for tc in &t.text_codes {
            let mut pen_x = tc.x as f32;
            let mut pen_y = tc.y as f32;
            let chars: Vec<char> = tc.text.chars().collect();
            let mut local_i = 0usize;

            while local_i < chars.len() {
                let cp_pos = global_cp + local_i;
                // Check if a CGTransform applies to this code position
                let cg_opt = t
                    .cg_transforms
                    .iter()
                    .find(|cg| cg.code_position == cp_pos && !cg.glyphs.is_empty());

                if let Some(cg) = cg_opt {
                    let code_count = cg.code_count.max(1);
                    let end = (local_i + code_count).min(chars.len());
                    let slice = &chars[local_i..end];
                    let mut run_x = pen_x;
                    let mut run_y = pen_y;

                    if cg.glyphs.len() == slice.len() {
                        // 1-to-1 mapping: fall back to Unicode per glyph if any explicit GID
                        // is missing, `.notdef` (0), or lacks an outline in the embedded font.
                        for (k, (&gid_num, &ch)) in cg.glyphs.iter().zip(slice.iter()).enumerate() {
                            let explicit = self
                                .fonts
                                .resolve_explicit_gid(&t.font_id, gid_num)
                                .and_then(|(fd, gid)| fd.glyph_outline(gid).map(|o| (fd, gid, o)));
                            let resolved = explicit.or_else(|| {
                                self.fonts
                                    .resolve_char(&t.font_id, ch)
                                    .and_then(|(fd, gid)| fd.glyph_outline(gid).map(|o| (fd, gid, o)))
                            });

                            let mut default_adv = font_size * 0.5 * h_scale;
                            if let Some((fd, gid, outline)) = resolved {
                                let upem = fd.units_per_em();
                                let s = font_size / upem;
                                default_adv = fd.glyph_advance(gid) * s * h_scale;
                                let glyph_t = build_glyph_transform(
                                    obj_transform,
                                    run_x,
                                    run_y,
                                    s * h_scale,
                                    -s,
                                    is_italic,
                                    t.char_direction,
                                );
                                draw_glyph_path(
                                    pixmap,
                                    &outline,
                                    glyph_t,
                                    t.fill,
                                    t.stroke,
                                    is_bold,
                                    font_size,
                                    style,
                                    &fill_paint,
                                    &stroke_paint,
                                    mask,
                                );
                            }

                            let idx = local_i + k;
                            let has_dx = idx < tc.delta_x.len();
                            let has_dy = idx < tc.delta_y.len();
                            if has_dx {
                                run_x += tc.delta_x[idx] as f32;
                            } else {
                                run_x += default_adv * dir_x;
                            }
                            if has_dy {
                                run_y += tc.delta_y[idx] as f32;
                            } else if !has_dx {
                                run_y += default_adv * dir_y;
                            }
                        }
                    } else {
                        // Many-to-many / ligature mapping: draw explicit GIDs when all resolve,
                        // otherwise fall back to rendering the Unicode codepoint slice.
                        let mut drawn_any = false;
                        let mut gx = pen_x;
                        let mut gy = pen_y;
                        for (k, &gid_num) in cg.glyphs.iter().enumerate() {
                            if let Some((fd, gid)) = self.fonts.resolve_explicit_gid(&t.font_id, gid_num) {
                                let upem = fd.units_per_em();
                                let s = font_size / upem;
                                if let Some(outline) = fd.glyph_outline(gid) {
                                    let glyph_t = build_glyph_transform(
                                        obj_transform,
                                        gx,
                                        gy,
                                        s * h_scale,
                                        -s,
                                        is_italic,
                                        t.char_direction,
                                    );
                                    draw_glyph_path(
                                        pixmap,
                                        &outline,
                                        glyph_t,
                                        t.fill,
                                        t.stroke,
                                        is_bold,
                                        font_size,
                                        style,
                                        &fill_paint,
                                        &stroke_paint,
                                        mask,
                                    );
                                    drawn_any = true;
                                }
                                let idx = local_i + k;
                                let has_dx = idx < tc.delta_x.len();
                                let has_dy = idx < tc.delta_y.len();
                                let adv = fd.glyph_advance(gid) * s * h_scale;
                                if has_dx {
                                    gx += tc.delta_x[idx] as f32;
                                } else {
                                    gx += adv * dir_x;
                                }
                                if has_dy {
                                    gy += tc.delta_y[idx] as f32;
                                } else if !has_dx {
                                    gy += adv * dir_y;
                                }
                            }
                        }

                        if !drawn_any {
                            let mut fx = pen_x;
                            let mut fy = pen_y;
                            for (k, &ch) in slice.iter().enumerate() {
                                let mut default_adv = font_size * 0.5 * h_scale;
                                if let Some((fd, gid)) = self.fonts.resolve_char(&t.font_id, ch) {
                                    let upem = fd.units_per_em();
                                    let s = font_size / upem;
                                    default_adv = fd.glyph_advance(gid) * s * h_scale;
                                    if let Some(outline) = fd.glyph_outline(gid) {
                                        let glyph_t = build_glyph_transform(
                                            obj_transform,
                                            fx,
                                            fy,
                                            s * h_scale,
                                            -s,
                                            is_italic,
                                            t.char_direction,
                                        );
                                        draw_glyph_path(
                                            pixmap,
                                            &outline,
                                            glyph_t,
                                            t.fill,
                                            t.stroke,
                                            is_bold,
                                            font_size,
                                            style,
                                            &fill_paint,
                                            &stroke_paint,
                                            mask,
                                        );
                                    }
                                }
                                let idx = local_i + k;
                                let has_dx = idx < tc.delta_x.len();
                                let has_dy = idx < tc.delta_y.len();
                                if has_dx {
                                    fx += tc.delta_x[idx] as f32;
                                } else {
                                    fx += default_adv * dir_x;
                                }
                                if has_dy {
                                    fy += tc.delta_y[idx] as f32;
                                } else if !has_dx {
                                    fy += default_adv * dir_y;
                                }
                            }
                        }
                    }

                    // Advance pen using deltas across the consumed character slice
                    for k in local_i..end {
                        if let Some(&dx) = tc.delta_x.get(k) {
                            pen_x += dx as f32;
                        } else if k + 1 < chars.len() {
                            pen_x += (font_size * h_scale) * dir_x;
                        }
                        if let Some(&dy) = tc.delta_y.get(k) {
                            pen_y += dy as f32;
                        }
                    }
                    local_i += code_count;
                    continue;
                }

                // Normal Unicode glyph path
                let ch = chars[local_i];
                let mut default_adv = font_size * 0.5 * h_scale;
                if let Some((fd, gid)) = self.fonts.resolve_char(&t.font_id, ch) {
                    let upem = fd.units_per_em();
                    let s = font_size / upem;
                    default_adv = fd.glyph_advance(gid) * s * h_scale;
                    if let Some(outline) = fd.glyph_outline(gid) {
                        let glyph_t = build_glyph_transform(
                            obj_transform,
                            pen_x,
                            pen_y,
                            s * h_scale,
                            -s,
                            is_italic,
                            t.char_direction,
                        );
                        draw_glyph_path(
                            pixmap,
                            &outline,
                            glyph_t,
                            t.fill,
                            t.stroke,
                            is_bold,
                            font_size,
                            style,
                            &fill_paint,
                            &stroke_paint,
                            mask,
                        );
                    }
                }

                // Advance pen by DeltaX/DeltaY or font advance
                let has_dx = local_i < tc.delta_x.len();
                let has_dy = local_i < tc.delta_y.len();
                if has_dx {
                    pen_x += tc.delta_x[local_i] as f32;
                } else {
                    pen_x += default_adv * dir_x;
                }
                if has_dy {
                    pen_y += tc.delta_y[local_i] as f32;
                } else if !has_dx {
                    pen_y += default_adv * dir_y;
                }

                local_i += 1;
            }
            global_cp += chars.len();
        }
    }

    fn load_media_rgba(&mut self, resource_id: &str) -> Option<Arc<RgbaImage>> {
        let media_def = self.resources.media.get(resource_id)?;
        let path_key = media_def.media_file.clone();
        if let Some(cached) = self.image_cache.get(&path_key) {
            return Some(cached.clone());
        }
        let bytes = self.container.read_bytes_opt(&path_key)?;
        let rgba = decode_image_with_jbig2_fallback(&bytes)?;
        let arc = Arc::new(rgba);
        self.image_cache.insert(path_key, arc.clone());
        Some(arc)
    }

    fn render_image_object(
        &mut self,
        pixmap: &mut Pixmap,
        img: &ImageObject,
        obj_base: Transform,
        mask: Option<&Mask>,
    ) {
        // Choose substitution image at high DPI (>200) when available.
        let use_sub = self.dpi > 200.0 && img.substitution.is_some();
        let rgba_arc = if use_sub {
            img.substitution
                .as_deref()
                .and_then(|sid| self.load_media_rgba(sid))
                .or_else(|| self.load_media_rgba(&img.resource_id))
        } else {
            self.load_media_rgba(&img.resource_id)
        };
        let Some(rgba_arc) = rgba_arc else { return; };

        let (iw, ih) = (rgba_arc.width(), rgba_arc.height());
        if iw == 0 || ih == 0 {
            return;
        }
        let Some(mut src_pixmap) = Pixmap::new(iw, ih) else { return; };

        // Apply optional ImageMask (alpha/luminance mask scaled to image pixels)
        if let Some(mask_id) = img.image_mask.as_deref() {
            if let Some(mask_rgba) = self.load_media_rgba(mask_id) {
                let (mw, mh) = (mask_rgba.width(), mask_rgba.height());
                let dst = src_pixmap.data_mut();
                for y in 0..ih {
                    let my = ((y as u64 * mh as u64) / ih as u64).min(mh.saturating_sub(1) as u64) as u32;
                    for x in 0..iw {
                        let mx = ((x as u64 * mw as u64) / iw as u64).min(mw.saturating_sub(1) as u64) as u32;
                        let sp = rgba_arc.get_pixel(x, y).0;
                        let mp = mask_rgba.get_pixel(mx, my).0;
                        let ma = if mp[3] < 255 {
                            mp[3] as u16
                        } else {
                            (mp[0] as u16 * 77 + mp[1] as u16 * 150 + mp[2] as u16 * 29) >> 8
                        };
                        let a = (sp[3] as u16 * ma + 127) / 255;
                        let idx = ((y * iw + x) * 4) as usize;
                        dst[idx] = ((sp[0] as u16 * a + 127) / 255) as u8;
                        dst[idx + 1] = ((sp[1] as u16 * a + 127) / 255) as u8;
                        dst[idx + 2] = ((sp[2] as u16 * a + 127) / 255) as u8;
                        dst[idx + 3] = a as u8;
                    }
                }
            } else {
                premultiply_rgba_into(&rgba_arc, src_pixmap.data_mut());
            }
        } else {
            premultiply_rgba_into(&rgba_arc, src_pixmap.data_mut());
        }

        // Unit-square image space mapped through CTM (or Boundary if CTM missing).
        let img_transform = match img.common.ctm {
            Some(ctm) => obj_base
                .pre_concat(ctm.to_ts())
                .pre_scale(1.0 / iw as f32, 1.0 / ih as f32),
            None => obj_base.pre_scale(
                (img.common.boundary.w / iw as f64) as f32,
                (img.common.boundary.h / ih as f64) as f32,
            ),
        };

        let paint = PixmapPaint {
            opacity: img.common.alpha,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: FilterQuality::Bilinear,
        };
        pixmap.draw_pixmap(0, 0, src_pixmap.as_ref(), &paint, img_transform, mask);

        // Optional image border (supports rounded corners & dash pattern)
        if let Some(ref border) = img.border {
            if border.line_width > 0.0 && img.common.boundary.w > 0.0 && img.common.boundary.h > 0.0 {
                let bw = img.common.boundary.w as f32;
                let bh = img.common.boundary.h as f32;
                let rx = (border.horiz_corner_radius as f32).clamp(0.0, bw * 0.5);
                let ry = (border.vert_corner_radius as f32).clamp(0.0, bh * 0.5);
                if let Some(path) = build_rounded_rect_path(bw, bh, rx, ry) {
                    let mut sk_paint = tiny_skia::Paint {
                        anti_alias: true,
                        ..Default::default()
                    };
                    sk_paint.set_color(border.color.to_skia(img.common.alpha));
                    let dash = if !border.dash_pattern.is_empty() {
                        let pat: Vec<f32> = border.dash_pattern.iter().map(|&v| v.max(0.0) as f32).collect();
                        StrokeDash::new(pat, border.dash_offset as f32)
                    } else {
                        None
                    };
                    let stroke = Stroke {
                        width: border.line_width as f32,
                        line_join: LineJoin::Round,
                        dash,
                        ..Default::default()
                    };
                    pixmap.stroke_path(&path, &sk_paint, &stroke, obj_base, mask);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_glyph_transform(
    obj_transform: Transform,
    pen_x: f32,
    pen_y: f32,
    sx: f32,
    sy: f32,
    italic: bool,
    char_dir: i32,
) -> Transform {
    let mut t = obj_transform.pre_translate(pen_x, pen_y);
    if char_dir != 0 {
        t = t.pre_rotate(char_dir as f32);
    }
    if italic {
        // Skew X forward as Y goes up
        t = t.pre_concat(Transform::from_row(1.0, 0.0, -SYNTHETIC_ITALIC_SKEW, 1.0, 0.0, 0.0));
    }
    t.pre_scale(sx, sy)
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph_path(
    pixmap: &mut Pixmap,
    outline: &Path,
    glyph_transform: Transform,
    fill: bool,
    stroke: bool,
    synthetic_bold: bool,
    font_size: f32,
    style: &ResolvedDrawStyle,
    fill_paint: &tiny_skia::Paint<'_>,
    stroke_paint: &tiny_skia::Paint<'_>,
    mask: Option<&Mask>,
) {
    if fill {
        pixmap.fill_path(outline, fill_paint, FillRule::Winding, glyph_transform, mask);
        if synthetic_bold {
            let bold_w = (font_size * SYNTHETIC_BOLD_FACTOR) / glyph_transform.sy.abs().max(1e-5);
            let st = Stroke {
                width: bold_w.min(font_size * 0.2),
                line_join: LineJoin::Round,
                line_cap: LineCap::Round,
                ..Default::default()
            };
            pixmap.stroke_path(outline, fill_paint, &st, glyph_transform, mask);
        }
    }
    if stroke {
        let mut st = build_stroke(style);
        let scale = glyph_transform.sy.abs().max(1e-5);
        st.width /= scale;
        pixmap.stroke_path(outline, stroke_paint, &st, glyph_transform, mask);
    }
}

fn build_clip_mask(width: u32, height: u32, obj_base: Transform, common: &GraphicCommon) -> Option<Mask> {
    if common.clips.is_empty() {
        return None;
    }
    let mut mask = Mask::new(width, height)?;
    let mut applied = false;
    for clip in &common.clips {
        let Some(path) = parse_abbreviated_data(&clip.abbreviated_data) else { continue; };
        let mut t = obj_base;
        if let Some(b) = clip.boundary {
            t = t.pre_translate(b.x as f32, b.y as f32);
        }
        if let Some(ctm) = clip.ctm {
            t = t.pre_concat(ctm.to_ts());
        }
        if !applied {
            mask.fill_path(&path, FillRule::Winding, true, t);
            applied = true;
        } else {
            let mut next = Mask::new(width, height)?;
            next.fill_path(&path, FillRule::Winding, true, t);
            for (a, b) in mask.data_mut().iter_mut().zip(next.data().iter()) {
                *a = ((*a as u16 * *b as u16) / 255) as u8;
            }
        }
    }
    if applied {
        Some(mask)
    } else {
        None
    }
}

fn apply_paint(paint: &mut tiny_skia::Paint<'_>, spec: &Paint, extra_alpha: f32, _boundary: &Box2D) {
    match spec {
        Paint::Color(rgba) => {
            paint.set_color(rgba.to_skia(extra_alpha));
        }
        Paint::Axial(ax) => {
            let stops: Vec<SkiaStop> = ax
                .stops
                .iter()
                .map(|s| SkiaStop::new(s.position as f32, s.color.to_skia(extra_alpha)))
                .collect();
            let spread = match ax.extend {
                1 | 2 => SpreadMode::Reflect,
                3 => SpreadMode::Repeat,
                _ => SpreadMode::Pad,
            };
            if let Some(shader) = LinearGradient::new(
                Point::from_xy(ax.start.0 as f32, ax.start.1 as f32),
                Point::from_xy(ax.end.0 as f32, ax.end.1 as f32),
                stops,
                spread,
                Transform::identity(),
            ) {
                paint.shader = shader;
            } else if let Some(first) = ax.stops.first() {
                paint.set_color(first.color.to_skia(extra_alpha));
            }
        }
        Paint::Radial(rad) => {
            let stops: Vec<SkiaStop> = rad
                .stops
                .iter()
                .map(|s| SkiaStop::new(s.position as f32, s.color.to_skia(extra_alpha)))
                .collect();
            let spread = match rad.extend {
                1 | 2 => SpreadMode::Reflect,
                3 => SpreadMode::Repeat,
                _ => SpreadMode::Pad,
            };
            let r = rad.end_radius.max(0.01) as f32;
            if let Some(shader) = RadialGradient::new(
                Point::from_xy(rad.start_point.0 as f32, rad.start_point.1 as f32),
                Point::from_xy(rad.end_point.0 as f32, rad.end_point.1 as f32),
                r,
                stops,
                spread,
                Transform::identity(),
            ) {
                paint.shader = shader;
            } else if let Some(first) = rad.stops.first() {
                paint.set_color(first.color.to_skia(extra_alpha));
            }
        }
        Paint::Gouraud(g) => {
            if let Some(bc) = g.back_color {
                paint.set_color(bc.to_skia(extra_alpha));
            } else if let Some(first) = g.points.first() {
                paint.set_color(first.color.to_skia(extra_alpha));
            }
        }
        Paint::Pattern(_) => {
            paint.set_color(tiny_skia::Color::TRANSPARENT);
        }
    }
    let _ = Shader::SolidColor;
}

/// Rasterize an OFD `GouraudShd` triangle mesh using barycentric color interpolation.
/// Supports `EdgeFlag` 0 (new triangle), 1 (reuse v1, v2), and 2 (reuse v0, v2).
fn rasterize_gouraud_pixmap(
    g: &GouraudGradient,
    width: u32,
    height: u32,
    scale: f32,
    extra_alpha: f32,
) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    if let Some(bc) = g.back_color {
        pixmap.fill(bc.to_skia(extra_alpha));
    }
    let mut triangles: Vec<[GouraudPoint; 3]> = Vec::new();
    let mut cur: Vec<GouraudPoint> = Vec::new();

    for pt in &g.points {
        match pt.edge_flag {
            0 => {
                cur.push(pt.clone());
                if cur.len() == 3 {
                    triangles.push([cur[0].clone(), cur[1].clone(), cur[2].clone()]);
                } else if cur.len() > 3 {
                    cur.clear();
                    cur.push(pt.clone());
                }
            }
            1 => {
                if let Some(last) = triangles.last() {
                    let tri = [last[1].clone(), last[2].clone(), pt.clone()];
                    triangles.push(tri);
                }
            }
            2 => {
                if let Some(last) = triangles.last() {
                    let tri = [last[0].clone(), last[2].clone(), pt.clone()];
                    triangles.push(tri);
                }
            }
            _ => {}
        }
    }

    let data = pixmap.data_mut();
    for [v0, v1, v2] in triangles {
        let (x0, y0) = (v0.x as f32 * scale, v0.y as f32 * scale);
        let (x1, y1) = (v1.x as f32 * scale, v1.y as f32 * scale);
        let (x2, y2) = (v2.x as f32 * scale, v2.y as f32 * scale);

        let denom = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2);
        if denom.abs() < 1e-6 {
            continue;
        }
        let inv_denom = 1.0 / denom;

        let min_x = x0.min(x1).min(x2).floor().max(0.0) as u32;
        let max_x = x0.max(x1).max(x2).ceil().min(width as f32 - 1.0).max(0.0) as u32;
        let min_y = y0.min(y1).min(y2).floor().max(0.0) as u32;
        let max_y = y0.max(y1).max(y2).ceil().min(height as f32 - 1.0).max(0.0) as u32;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = ((y1 - y2) * (fx - x2) + (x2 - x1) * (fy - y2)) * inv_denom;
                let w1 = ((y2 - y0) * (fx - x2) + (x0 - x2) * (fy - y2)) * inv_denom;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                    let r = (w0 * v0.color.r as f32 + w1 * v1.color.r as f32 + w2 * v2.color.r as f32).clamp(0.0, 255.0);
                    let gr = (w0 * v0.color.g as f32 + w1 * v1.color.g as f32 + w2 * v2.color.g as f32).clamp(0.0, 255.0);
                    let b = (w0 * v0.color.b as f32 + w1 * v1.color.b as f32 + w2 * v2.color.b as f32).clamp(0.0, 255.0);
                    let a = ((w0 * v0.color.a as f32 + w1 * v1.color.a as f32 + w2 * v2.color.a as f32) * extra_alpha).clamp(0.0, 255.0);
                    let af = a / 255.0;
                    let idx = ((py * width + px) * 4) as usize;
                    data[idx] = (r * af).round() as u8;
                    data[idx + 1] = (gr * af).round() as u8;
                    data[idx + 2] = (b * af).round() as u8;
                    data[idx + 3] = a.round() as u8;
                }
            }
        }
    }

    Some(pixmap)
}

fn build_stroke(style: &ResolvedDrawStyle) -> Stroke {
    let line_cap = match style.line_cap.as_str() {
        "Round" => LineCap::Round,
        "Square" => LineCap::Square,
        _ => LineCap::Butt,
    };
    let line_join = match style.line_join.as_str() {
        "Round" => LineJoin::Round,
        "Bevel" => LineJoin::Bevel,
        _ => LineJoin::Miter,
    };
    let dash = if !style.dash_pattern.is_empty() {
        let pat: Vec<f32> = style
            .dash_pattern
            .iter()
            .map(|&v| v.max(0.0) as f32)
            .collect();
        StrokeDash::new(pat, style.dash_offset as f32)
    } else {
        None
    };

    Stroke {
        width: style.line_width.max(0.05) as f32,
        miter_limit: style.miter_limit.max(1.0) as f32,
        line_cap,
        line_join,
        dash,
    }
}

/// Convert straight RGBA8 pixels to tiny-skia premultiplied RGBA8.
fn premultiply_rgba_into(src: &RgbaImage, dst: &mut [u8]) {
    for (sp, dp) in src.as_raw().chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let a = sp[3] as u16;
        dp[0] = ((sp[0] as u16 * a + 127) / 255) as u8;
        dp[1] = ((sp[1] as u16 * a + 127) / 255) as u8;
        dp[2] = ((sp[2] as u16 * a + 127) / 255) as u8;
        dp[3] = sp[3];
    }
}

/// Convert a tiny-skia premultiplied `Pixmap` back to straight RGBA8 bytes (for `egui` / PNG).
pub fn pixmap_to_straight_rgba(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = vec![0u8; pixmap.data().len()];
    for (sp, dp) in pixmap.data().chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        let a = sp[3];
        if a == 0 {
            dp.copy_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            dp.copy_from_slice(sp);
        } else {
            let af = a as u16;
            dp[0] = ((sp[0] as u16 * 255) / af).min(255) as u8;
            dp[1] = ((sp[1] as u16 * 255) / af).min(255) as u8;
            dp[2] = ((sp[2] as u16 * 255) / af).min(255) as u8;
            dp[3] = a;
        }
    }
    out
}

/// Decode standard raster images via `image`, falling back to pure-Rust `hayro-jbig2`
/// for JBIG2 monochrome scanned document streams.
fn decode_image_with_jbig2_fallback(bytes: &[u8]) -> Option<RgbaImage> {
    if let Ok(decoded) = image::load_from_memory(bytes) {
        return Some(decoded.to_rgba8());
    }
    let settings = hayro_jbig2::DecodeSettings::default();
    let file = hayro_jbig2::File::new(bytes, &settings).ok()?;
    let page = file.pages().into_iter().next()?;
    let decoded = image::DynamicImage::from_decoder(page).ok()?;
    Some(decoded.to_rgba8())
}

/// Build a rectangle or rounded-rectangle path using cubic Bezier corner arcs.
fn build_rounded_rect_path(w: f32, h: f32, rx: f32, ry: f32) -> Option<Path> {
    if rx <= 0.01 || ry <= 0.01 {
        let rect = Rect::from_xywh(0.0, 0.0, w, h)?;
        return Some(PathBuilder::from_rect(rect));
    }
    let rx = rx.min(w * 0.5);
    let ry = ry.min(h * 0.5);
    let kx = rx * 0.552_284_8;
    let ky = ry * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(rx, 0.0);
    pb.line_to(w - rx, 0.0);
    pb.cubic_to(w - rx + kx, 0.0, w, ry - ky, w, ry);
    pb.line_to(w, h - ry);
    pb.cubic_to(w, h - ry + ky, w - rx + kx, h, w - rx, h);
    pb.line_to(rx, h);
    pb.cubic_to(rx - kx, h, 0.0, h - ry + ky, 0.0, h - ry);
    pb.line_to(0.0, ry);
    pb.cubic_to(0.0, ry - ky, rx - kx, 0.0, rx, 0.0);
    pb.close();
    pb.finish()
}

/// Determine whether an electronic seal image should use `Multiply` blending.
///
/// Mirrors the original `usesMultiplyBlend` logic:
/// - Opaque white-background seals (JPEG / BMP / non-transparent PNG) use `Multiply`
///   so white background pixels become transparent over underlying text and table lines.
/// - Seals with semi-transparent anti-aliased pixels or binary alpha masks (single ink
///   color + alpha 0/255) use `SourceOver` so edges remain crisp red instead of washing out.
fn uses_multiply_blend(rgba: &RgbaImage) -> bool {
    let pixels = rgba.as_raw();
    let mut transparent = 0usize;
    let mut total = 0usize;
    let mut first_rgb: Option<u32> = None;
    let mut distinct_rgb_gt_1 = false;

    for px in pixels.chunks_exact(4) {
        total += 1;
        let a = px[3];
        if a == 0 {
            transparent += 1;
            continue;
        }
        if a != 255 {
            return false;
        }
        if !distinct_rgb_gt_1 {
            let rgb = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
            match first_rgb {
                None => first_rgb = Some(rgb),
                Some(prev) if prev != rgb => distinct_rgb_gt_1 = true,
                _ => {}
            }
        }
    }

    if transparent > 0 {
        return distinct_rgb_gt_1 || total == 0;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn test_opaque_white_seal_uses_multiply() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, Rgba([255, 255, 255, 255]));
        img.put_pixel(1, 0, Rgba([220, 38, 38, 255]));
        img.put_pixel(0, 1, Rgba([255, 255, 255, 255]));
        img.put_pixel(1, 1, Rgba([255, 255, 255, 255]));
        assert!(uses_multiply_blend(&img));
    }

    #[test]
    fn test_binary_alpha_mask_seal_uses_source_over() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        img.put_pixel(1, 0, Rgba([220, 38, 38, 255]));
        img.put_pixel(0, 1, Rgba([0, 0, 0, 0]));
        img.put_pixel(1, 1, Rgba([220, 38, 38, 255]));
        assert!(!uses_multiply_blend(&img));
    }

    #[test]
    fn test_semitransparent_seal_uses_source_over() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, Rgba([255, 255, 255, 255]));
        img.put_pixel(1, 0, Rgba([220, 38, 38, 128]));
        img.put_pixel(0, 1, Rgba([255, 255, 255, 255]));
        img.put_pixel(1, 1, Rgba([220, 38, 38, 255]));
        assert!(!uses_multiply_blend(&img));
    }

    #[test]
    fn test_cg_transform_per_glyph_fallback_renders_all_chars() {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("OFD.xml", opts).unwrap();
            z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<ofd:OFD xmlns:ofd="http://www.ofdspec.org/2016" Version="1.1">
  <ofd:DocBody><ofd:DocRoot>Doc_0/Document.xml</ofd:DocRoot></ofd:DocBody>
</ofd:OFD>"#).unwrap();
            z.start_file("Doc_0/Document.xml", opts).unwrap();
            z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<ofd:Document xmlns:ofd="http://www.ofdspec.org/2016">
  <ofd:CommonData>
    <ofd:PageArea><ofd:PhysicalBox>0 0 60 20</ofd:PhysicalBox></ofd:PageArea>
    <ofd:PublicRes>Doc_0/PublicRes.xml</ofd:PublicRes>
  </ofd:CommonData>
  <ofd:Pages><ofd:Page ID="1" BaseLoc="Pages/Page_0/Content.xml"/></ofd:Pages>
</ofd:Document>"#).unwrap();
            z.start_file("Doc_0/PublicRes.xml", opts).unwrap();
            z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<ofd:Res xmlns:ofd="http://www.ofdspec.org/2016" BaseLoc="Res">
  <ofd:Fonts><ofd:Font ID="10" FontName="SimSun" FamilyName="SimSun"/></ofd:Fonts>
</ofd:Res>"#).unwrap();
            z.start_file("Doc_0/Pages/Page_0/Content.xml", opts).unwrap();
            z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<ofd:Page xmlns:ofd="http://www.ofdspec.org/2016">
  <ofd:Content>
    <ofd:Layer ID="1">
      <ofd:TextObject ID="2" Boundary="5 5 50 10" Font="10" Size="6">
        <ofd:CGTransform CodePosition="0" CodeCount="3" GlyphCount="3">
          <ofd:Glyphs>12 34 0</ofd:Glyphs>
        </ofd:CGTransform>
        <ofd:TextCode X="0" Y="7" DeltaX="10 10">ABC</ofd:TextCode>
      </ofd:TextObject>
    </ofd:Layer>
  </ofd:Content>
</ofd:Page>"#).unwrap();
            z.finish().unwrap();
        }

        let doc = crate::OfdDocument::open_bytes(buf, "cg_test.ofd").unwrap();
        let dpi = 72.0_f32;
        let rendered = doc.render_page(0, dpi, LayerVisibility::default()).unwrap();
        let scale = dpi / 25.4;

        // Check that each of the 3 character slots (x=5..10, x=15..20, x=25..30 mm) has dark pixels.
        for slot in 0..3 {
            let x0 = ((5.0 + slot as f32 * 10.0) * scale) as u32;
            let x1 = ((10.5 + slot as f32 * 10.0) * scale) as u32;
            let y0 = (5.0 * scale) as u32;
            let y1 = (14.0 * scale) as u32;
            let mut dark_count = 0usize;
            for y in y0..y1.min(rendered.height) {
                for x in x0..x1.min(rendered.width) {
                    let i = ((y * rendered.width + x) * 4) as usize;
                    if rendered.rgba[i] < 200 || rendered.rgba[i + 1] < 200 || rendered.rgba[i + 2] < 200 {
                        dark_count += 1;
                    }
                }
            }
            assert!(
                dark_count > 0,
                "Expected dark glyph pixels in slot {slot} (x={x0}..{x1}, y={y0}..{y1})"
            );
        }
    }
}

