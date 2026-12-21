//! OFD XML document parser (`OFD.xml`, `Document.xml`, `PublicRes.xml`, `DocumentRes.xml`,
//! `Content.xml`, `Annotations.xml`, `Attachments.xml`, `Signatures.xml`).

use std::collections::HashMap;

use crate::container::ZipContainer;
use crate::error::{OfdError, OfdWarning, Result};
use crate::model::*;
use crate::path::{dirname_of, resolve_package_path};
use crate::xml_utils::{parse_box, parse_delta_array, parse_f64_list, parse_matrix, parse_point, parse_u32_list, XmlNode};

pub struct ParsedDocument {
    pub doc_info: DocInfo,
    pub doc_root_dir: String,
    pub common_area: Option<Box2D>,
    pub resources: ResourceStore,
    pub templates: HashMap<String, TemplatePage>,
    pub pages: Vec<Page>,
    pub page_id_to_index: HashMap<String, usize>,
    pub outlines: Vec<OutlineItem>,
    pub bookmarks: Vec<BookmarkItem>,
    pub attachments: Vec<AttachmentItem>,
    pub signatures: Vec<SignatureRef>,
    pub warnings: Vec<OfdWarning>,
}

pub fn parse_ofd_package(container: &ZipContainer) -> Result<ParsedDocument> {
    let mut warnings = Vec::new();
    let ofd_bytes = container
        .read_bytes("OFD.xml")
        .map_err(|_| OfdError::InvalidPackage("缺少根目录 OFD.xml".to_string()))?;
    let ofd_root = XmlNode::parse(&ofd_bytes)?;

    let doc_body = ofd_root
        .child("DocBody")
        .ok_or_else(|| OfdError::InvalidPackage("OFD.xml 缺少 DocBody".to_string()))?;

    let doc_info = parse_doc_info(doc_body.child("DocInfo"));
    let doc_root_rel = doc_body
        .child_text("DocRoot")
        .ok_or_else(|| OfdError::InvalidPackage("OFD.xml 缺少 DocRoot".to_string()))?;
    let doc_root_path = resolve_package_path("", &doc_root_rel)?;
    let doc_root_dir = dirname_of(&doc_root_path);

    let doc_bytes = container
        .read_bytes(&doc_root_path)
        .map_err(|_| OfdError::InvalidPackage(format!("缺少文档描述文件: {doc_root_path}")))?;
    let doc_node = XmlNode::parse(&doc_bytes)?;

    let mut resources = ResourceStore::default();
    let mut common_area: Option<Box2D> = None;
    let mut templates: HashMap<String, TemplatePage> = HashMap::new();

    if let Some(common) = doc_node.child("CommonData") {
        if let Some(pa) = common.child("PageArea") {
            common_area = pa
                .child_text("PhysicalBox")
                .and_then(|s| parse_box(&s))
                .filter(|b| b.is_valid_page_area());
        }

        // Load PublicRes and DocumentRes
        for res_tag in ["PublicRes", "DocumentRes"] {
            for res_node in common.children_named(res_tag) {
                let rel = res_node.trimmed_text();
                if rel.is_empty() {
                    continue;
                }
                if let Ok(res_path) = resolve_package_path(&doc_root_dir, rel) {
                    if let Some(bytes) = container.read_bytes_opt(&res_path) {
                        if let Ok(xml) = XmlNode::parse(&bytes) {
                            let res_dir = dirname_of(&res_path);
                            parse_res_xml(&xml, &res_dir, &mut resources);
                        } else {
                            warnings.push(OfdWarning::new("W_BAD_RES", format!("解析资源 XML 失败: {res_path}")));
                        }
                    }
                }
            }
        }

        // Load TemplatePage entries
        for tp_node in common.children_named("TemplatePage") {
            let id = tp_node.attr("ID").unwrap_or("").to_string();
            let base_loc_rel = tp_node.attr("BaseLoc").unwrap_or("");
            if id.is_empty() || base_loc_rel.is_empty() {
                continue;
            }
            let z_order = LayerKind::from_type_attr(tp_node.attr("ZOrder"));
            let name = tp_node.attr("Name").map(|s| s.to_string());
            if let Ok(tp_path) = resolve_package_path(&doc_root_dir, base_loc_rel) {
                let (area, layers) = if let Some(bytes) = container.read_bytes_opt(&tp_path) {
                    if let Ok(xml) = XmlNode::parse(&bytes) {
                        parse_page_content(&xml)
                    } else {
                        (None, Vec::new())
                    }
                } else {
                    (None, Vec::new())
                };
                templates.insert(
                    id.clone(),
                    TemplatePage {
                        id,
                        name,
                        z_order,
                        base_loc: tp_path,
                        area,
                        layers,
                    },
                );
            }
        }
    }

    // Parse Pages
    let mut pages = Vec::new();
    let mut page_id_to_index = HashMap::new();
    if let Some(pages_node) = doc_node.child("Pages") {
        for (idx, p_node) in pages_node.children_named("Page").enumerate() {
            let id = p_node.attr("ID").unwrap_or("").to_string();
            let base_loc_rel = p_node.attr("BaseLoc").unwrap_or("");
            let page_path = match resolve_package_path(&doc_root_dir, base_loc_rel) {
                Ok(p) => p,
                Err(_) => continue,
            };
            let (page_area, template_refs, layers) = if let Some(bytes) = container.read_bytes_opt(&page_path) {
                if let Ok(xml) = XmlNode::parse(&bytes) {
                    let (a, l) = parse_page_content(&xml);
                    let trefs = parse_template_refs(&xml);
                    (a, trefs, l)
                } else {
                    warnings.push(OfdWarning::new("W_BAD_PAGE", format!("解析页面失败: {page_path}")));
                    (None, Vec::new(), Vec::new())
                }
            } else {
                warnings.push(OfdWarning::new("W_MISSING_PAGE", format!("缺少页面文件: {page_path}")));
                (None, Vec::new(), Vec::new())
            };

            // Page area fallback chain: page -> template -> common_data -> A4
            let area = resolve_page_area(page_area, &template_refs, &templates, common_area);

            if !id.is_empty() {
                page_id_to_index.insert(id.clone(), idx);
            }

            pages.push(Page {
                index: idx,
                id,
                base_loc: page_path,
                area,
                templates: template_refs,
                layers,
                annot_loc: None,
                annotations: Vec::new(),
            });
        }
    }

    // Parse Annotations.xml
    if let Some(annots_rel) = doc_node.child_text("Annotations") {
        if let Ok(annots_path) = resolve_package_path(&doc_root_dir, &annots_rel) {
            let annots_dir = dirname_of(&annots_path);
            if let Some(bytes) = container.read_bytes_opt(&annots_path) {
                if let Ok(xml) = XmlNode::parse(&bytes) {
                    for p_node in xml.children_named("Page") {
                        let page_id = p_node.attr("PageID").unwrap_or("");
                        let Some(&pidx) = page_id_to_index.get(page_id) else { continue; };
                        let Some(file_loc_rel) = p_node.child_text("FileLoc") else { continue; };
                        if let Ok(file_loc) = resolve_package_path(&annots_dir, &file_loc_rel) {
                            pages[pidx].annot_loc = Some(file_loc.clone());
                            if let Some(ab) = container.read_bytes_opt(&file_loc) {
                                if let Ok(axml) = XmlNode::parse(&ab) {
                                    pages[pidx].annotations = parse_annotation_layers(&axml);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Parse Outlines
    let outlines = doc_node
        .child("Outlines")
        .map(|n| parse_outlines(n, &page_id_to_index))
        .unwrap_or_default();

    // Parse Bookmarks
    let bookmarks = doc_node
        .child("Bookmarks")
        .map(|n| parse_bookmarks(n, &page_id_to_index))
        .unwrap_or_default();

    // Parse Attachments.xml
    let mut attachments = Vec::new();
    if let Some(att_rel) = doc_node.child_text("Attachments") {
        if let Ok(att_path) = resolve_package_path(&doc_root_dir, &att_rel) {
            let att_dir = dirname_of(&att_path);
            if let Some(bytes) = container.read_bytes_opt(&att_path) {
                if let Ok(xml) = XmlNode::parse(&bytes) {
                    for node in xml.children_named("Attachment") {
                        let id = node.attr("ID").unwrap_or("").to_string();
                        let name = node.attr("Name").unwrap_or(&id).to_string();
                        let format = node.attr("Format").map(|s| s.to_string());
                        let size_bytes = node.attr("Size").and_then(|s| s.parse::<u64>().ok());
                        if let Some(loc_rel) = node.child_text("FileLoc") {
                            if let Ok(file_loc) = resolve_package_path(&att_dir, &loc_rel) {
                                attachments.push(AttachmentItem {
                                    id,
                                    name,
                                    format,
                                    size_bytes,
                                    file_loc,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // Parse Signatures.xml
    let mut signatures = Vec::new();
    if let Some(sig_rel) = doc_body.child_text("Signatures") {
        if let Ok(sig_path) = resolve_package_path("", &sig_rel) {
            let sig_dir = dirname_of(&sig_path);
            if let Some(bytes) = container.read_bytes_opt(&sig_path) {
                if let Ok(xml) = XmlNode::parse(&bytes) {
                    for s_node in xml.children_named("Signature") {
                        let id = s_node.attr("ID").unwrap_or("").to_string();
                        let sig_type = s_node.attr("Type").unwrap_or("Seal").to_string();
                        let base_loc_rel = s_node.attr("BaseLoc").unwrap_or("");
                        if let Ok(base_loc) = resolve_package_path(&sig_dir, base_loc_rel) {
                            signatures.push(SignatureRef {
                                id,
                                sig_type,
                                base_loc,
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(ParsedDocument {
        doc_info,
        doc_root_dir,
        common_area,
        resources,
        templates,
        pages,
        page_id_to_index,
        outlines,
        bookmarks,
        attachments,
        signatures,
        warnings,
    })
}

fn resolve_page_area(
    page_area: Option<Box2D>,
    template_refs: &[TemplateRef],
    templates: &HashMap<String, TemplatePage>,
    common_area: Option<Box2D>,
) -> Box2D {
    if let Some(a) = page_area.filter(|b| b.is_valid_page_area()) {
        return a;
    }
    for tref in template_refs {
        if let Some(tp) = templates.get(&tref.template_id) {
            if let Some(a) = tp.area.filter(|b| b.is_valid_page_area()) {
                return Box2D::new(0.0, 0.0, a.w, a.h);
            }
        }
    }
    if let Some(a) = common_area.filter(|b| b.is_valid_page_area()) {
        return Box2D::new(0.0, 0.0, a.w, a.h);
    }
    Box2D::a4()
}

fn parse_doc_info(node: Option<&XmlNode>) -> DocInfo {
    let Some(n) = node else { return DocInfo::default(); };
    let mut info = DocInfo {
        doc_id: n.child_text("DocID").unwrap_or_default(),
        title: n.child_text("Title").unwrap_or_default(),
        author: n.child_text("Author").unwrap_or_default(),
        subject: n.child_text("Subject").unwrap_or_default(),
        abstract_text: n.child_text("Abstract").unwrap_or_default(),
        creation_date: n.child_text("CreationDate").unwrap_or_default(),
        mod_date: n.child_text("ModDate").unwrap_or_default(),
        doc_usage: n.child_text("DocUsage").unwrap_or_default(),
        creator: n.child_text("Creator").unwrap_or_default(),
        creator_version: n.child_text("CreatorVersion").unwrap_or_default(),
        keywords: Vec::new(),
    };
    if let Some(kw) = n.child("Keywords") {
        for k in kw.children_named("Keyword") {
            let t = k.trimmed_text();
            if !t.is_empty() {
                info.keywords.push(t.to_string());
            }
        }
    }
    info
}

fn parse_res_xml(root: &XmlNode, res_dir: &str, store: &mut ResourceStore) {
    let base_loc = root.attr("BaseLoc").unwrap_or("");
    let effective_base = resolve_package_path(res_dir, base_loc).unwrap_or_else(|_| res_dir.to_string());

    // Fonts
    for fonts_node in root.children_named("Fonts") {
        for f in fonts_node.children_named("Font") {
            let id = f.attr("ID").unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let font_file = f.child_text("FontFile").and_then(|rel| {
                resolve_package_path(&effective_base, &rel).ok()
            });
            store.fonts.insert(
                id.clone(),
                FontDef {
                    id,
                    font_name: f.attr("FontName").unwrap_or("").to_string(),
                    family_name: f.attr("FamilyName").map(|s| s.to_string()),
                    charset: f.attr("Charset").map(|s| s.to_string()),
                    italic: f.attr_bool("Italic").unwrap_or(false),
                    bold: f.attr_bool("Bold").unwrap_or(false),
                    serif: f.attr_bool("Serif").unwrap_or(false),
                    fixed_width: f.attr_bool("FixedWidth").unwrap_or(false),
                    font_file,
                },
            );
        }
    }

    // MultiMedias
    for mm_list in root.children_named("MultiMedias") {
        for m in mm_list.children_named("MultiMedia") {
            let id = m.attr("ID").unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let Some(file_rel) = m.child_text("MediaFile") else { continue; };
            let Ok(media_file) = resolve_package_path(&effective_base, &file_rel) else { continue; };
            store.media.insert(
                id.clone(),
                MediaDef {
                    id,
                    media_type: m.attr("Type").unwrap_or("Image").to_string(),
                    format: m.attr("Format").map(|s| s.to_string()),
                    media_file,
                },
            );
        }
    }

    // DrawParams
    for dp_list in root.children_named("DrawParams") {
        for dp in dp_list.children_named("DrawParam") {
            let id = dp.attr("ID").unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            store.draw_params.insert(
                id.clone(),
                DrawParamDef {
                    id,
                    relative: dp.attr("Relative").map(|s| s.to_string()),
                    line_width: dp.attr_f64("LineWidth"),
                    join: dp.attr("Join").map(|s| s.to_string()),
                    cap: dp.attr("Cap").map(|s| s.to_string()),
                    miter_limit: dp.attr_f64("MiterLimit"),
                    dash_offset: dp.attr_f64("DashOffset"),
                    dash_pattern: dp.attr("DashPattern").map(parse_f64_list),
                    fill_color: dp.child("FillColor").and_then(parse_paint),
                    stroke_color: dp.child("StrokeColor").and_then(parse_paint),
                },
            );
        }
    }
}

fn parse_template_refs(page_node: &XmlNode) -> Vec<TemplateRef> {
    page_node
        .children_named("Template")
        .filter_map(|t| {
            let tid = t.attr("TemplateID")?.to_string();
            let z_order = LayerKind::from_type_attr(t.attr("ZOrder"));
            Some(TemplateRef {
                template_id: tid,
                z_order,
            })
        })
        .collect()
}

fn parse_page_content(page_node: &XmlNode) -> (Option<Box2D>, Vec<Layer>) {
    let area = page_node
        .child("Area")
        .and_then(|a| a.child_text("PhysicalBox"))
        .and_then(|s| parse_box(&s))
        .filter(|b| b.is_valid_page_area());

    let mut layers = Vec::new();
    if let Some(content) = page_node.child("Content") {
        for l_node in content.children_named("Layer") {
            layers.push(Layer {
                id: l_node.attr("ID").unwrap_or("").to_string(),
                kind: LayerKind::from_type_attr(l_node.attr("Type")),
                draw_param: l_node.attr("DrawParam").map(|s| s.to_string()),
                objects: parse_objects(&l_node.children),
            });
        }
    }
    (area, layers)
}

fn parse_annotation_layers(root: &XmlNode) -> Vec<Layer> {
    let mut objects = Vec::new();
    for annot in root.children_named("Annot") {
        if let Some(visible) = annot.attr_bool("Visible") {
            if !visible {
                continue;
            }
        }
        if let Some(app) = annot.child("Appearance") {
            let boundary = app.attr("Boundary").and_then(parse_box);
            let mut inner = parse_objects(&app.children);
            if let Some(b) = boundary {
                // Shift appearance objects by Appearance Boundary origin
                for obj in &mut inner {
                    offset_object_boundary(obj, b.x, b.y);
                }
            }
            objects.extend(inner);
        }
    }
    if objects.is_empty() {
        Vec::new()
    } else {
        vec![Layer {
            id: "annotations".to_string(),
            kind: LayerKind::Foreground,
            draw_param: None,
            objects,
        }]
    }
}

fn offset_object_boundary(obj: &mut PageObject, dx: f64, dy: f64) {
    match obj {
        PageObject::Path(p) => {
            p.common.boundary.x += dx;
            p.common.boundary.y += dy;
        }
        PageObject::Text(t) => {
            t.common.boundary.x += dx;
            t.common.boundary.y += dy;
        }
        PageObject::Image(i) => {
            i.common.boundary.x += dx;
            i.common.boundary.y += dy;
        }
        PageObject::PageBlock { objects, .. } => {
            for child in objects {
                offset_object_boundary(child, dx, dy);
            }
        }
    }
}

fn parse_objects(nodes: &[XmlNode]) -> Vec<PageObject> {
    let mut out = Vec::new();
    for node in nodes {
        match node.name.as_str() {
            "PathObject" => {
                if let Some(p) = parse_path_object(node) {
                    out.push(PageObject::Path(p));
                }
            }
            "TextObject" => {
                if let Some(t) = parse_text_object(node) {
                    out.push(PageObject::Text(t));
                }
            }
            "ImageObject" => {
                if let Some(i) = parse_image_object(node) {
                    out.push(PageObject::Image(i));
                }
            }
            "PageBlock" => {
                out.push(PageObject::PageBlock {
                    id: node.attr("ID").unwrap_or("").to_string(),
                    objects: parse_objects(&node.children),
                });
            }
            _ => {}
        }
    }
    out
}

fn parse_graphic_common(node: &XmlNode) -> GraphicCommon {
    let alpha = node
        .attr_f64("Alpha")
        .map(|a| (a / 255.0).clamp(0.0, 1.0) as f32)
        .unwrap_or(1.0);
    let mut clips = Vec::new();
    if let Some(clips_node) = node.child("Clips") {
        for clip_node in clips_node.children_named("Clip") {
            for area_node in clip_node.children_named("Area") {
                if let Some(path_node) = area_node.child("Path") {
                    if let Some(ab) = path_node.child_text("AbbreviatedData") {
                        clips.push(ClipItem {
                            abbreviated_data: ab,
                            ctm: path_node.attr("CTM").and_then(parse_matrix),
                            boundary: path_node.attr("Boundary").and_then(parse_box),
                        });
                    }
                }
            }
        }
    }

    GraphicCommon {
        id: node.attr("ID").unwrap_or("").to_string(),
        boundary: node.attr("Boundary").and_then(parse_box).unwrap_or_default(),
        ctm: node.attr("CTM").and_then(parse_matrix),
        draw_param: node.attr("DrawParam").map(|s| s.to_string()),
        line_width: node.attr_f64("LineWidth"),
        cap: node.attr("Cap").map(|s| s.to_string()),
        join: node.attr("Join").map(|s| s.to_string()),
        miter_limit: node.attr_f64("MiterLimit"),
        dash_offset: node.attr_f64("DashOffset"),
        dash_pattern: node.attr("DashPattern").map(parse_f64_list),
        alpha,
        visible: node.attr_bool("Visible").unwrap_or(true),
        clips,
    }
}

fn parse_path_object(node: &XmlNode) -> Option<PathObject> {
    let abbreviated_data = node.child_text("AbbreviatedData")?;
    let common = parse_graphic_common(node);
    Some(PathObject {
        common,
        abbreviated_data,
        fill: node.attr_bool("Fill").unwrap_or(false),
        stroke: node.attr_bool("Stroke").unwrap_or(true),
        rule: node.attr("Rule").unwrap_or("NonZero").to_string(),
        fill_color: node.child("FillColor").and_then(parse_paint),
        stroke_color: node.child("StrokeColor").and_then(parse_paint),
    })
}

fn parse_text_object(node: &XmlNode) -> Option<TextObject> {
    let common = parse_graphic_common(node);
    let font_id = node.attr("Font").unwrap_or("").to_string();
    let size = node.attr_f64("Size").unwrap_or(3.5278); // default 10pt in mm
    let mut cg_transforms = Vec::new();
    let mut text_codes = Vec::new();

    for child in &node.children {
        match child.name.as_str() {
            "CGTransform" => {
                let code_position = child.attr("CodePosition").and_then(|s| s.parse().ok()).unwrap_or(0);
                let glyph_count = child.attr("GlyphCount").and_then(|s| s.parse().ok()).unwrap_or(1);
                let code_count = child.attr("CodeCount").and_then(|s| s.parse().ok()).unwrap_or(1);
                let glyphs = child.child_text("Glyphs").map(|s| parse_u32_list(&s)).unwrap_or_default();
                cg_transforms.push(CgTransform {
                    code_position,
                    glyph_count,
                    code_count,
                    glyphs,
                });
            }
            "TextCode" => {
                let x = child.attr_f64("X").unwrap_or(0.0);
                let y = child.attr_f64("Y").unwrap_or(0.0);
                let delta_x = child.attr("DeltaX").map(parse_delta_array).unwrap_or_default();
                let delta_y = child.attr("DeltaY").map(parse_delta_array).unwrap_or_default();
                text_codes.push(TextCode {
                    x,
                    y,
                    delta_x,
                    delta_y,
                    text: child.text.clone(),
                });
            }
            _ => {}
        }
    }

    Some(TextObject {
        common,
        font_id,
        size,
        stroke: node.attr_bool("Stroke").unwrap_or(false),
        fill: node.attr_bool("Fill").unwrap_or(true),
        h_scale: node.attr_f64("HScale").unwrap_or(1.0).max(0.01),
        read_direction: node.attr("ReadDirection").and_then(|s| s.parse().ok()).unwrap_or(0),
        char_direction: node.attr("CharDirection").and_then(|s| s.parse().ok()).unwrap_or(0),
        weight: node.attr("Weight").and_then(|s| s.parse().ok()).unwrap_or(400),
        italic: node.attr_bool("Italic").unwrap_or(false),
        fill_color: node.child("FillColor").and_then(parse_paint),
        stroke_color: node.child("StrokeColor").and_then(parse_paint),
        cg_transforms,
        text_codes,
    })
}

fn parse_image_object(node: &XmlNode) -> Option<ImageObject> {
    let common = parse_graphic_common(node);
    let resource_id = node.attr("ResourceID")?.to_string();
    let border = node.child("Border").and_then(|b| {
        let lw = b.attr_f64("LineWidth").unwrap_or(0.353);
        if lw <= 0.0 {
            return None;
        }
        let color = b
            .child("BorderColor")
            .and_then(parse_color)
            .unwrap_or(Rgba::BLACK);
        Some(ImageBorder {
            line_width: lw,
            color,
            dash_offset: b.attr_f64("DashOffset").unwrap_or(0.0),
            dash_pattern: b.attr("DashPattern").map(parse_f64_list).unwrap_or_default(),
            horiz_corner_radius: b.attr_f64("HorizontalCornerRadius").unwrap_or(0.0).max(0.0),
            vert_corner_radius: b.attr_f64("VerticalCornerRadius").unwrap_or(0.0).max(0.0),
        })
    });

    Some(ImageObject {
        common,
        resource_id,
        substitution: node.attr("Substitution").map(|s| s.to_string()),
        image_mask: node.attr("ImageMask").map(|s| s.to_string()),
        border,
    })
}

fn parse_color(node: &XmlNode) -> Option<Rgba> {
    let alpha = node
        .attr_f64("Alpha")
        .map(|a| a.clamp(0.0, 255.0).round() as u8)
        .unwrap_or(255);
    let val_str = node.attr("Value")?;
    let vals = parse_f64_list(val_str);
    match vals.len() {
        1 => {
            // Grayscale (0..255)
            let g = vals[0].clamp(0.0, 255.0).round() as u8;
            Some(Rgba { r: g, g, b: g, a: alpha })
        }
        3 => Some(Rgba {
            r: vals[0].clamp(0.0, 255.0).round() as u8,
            g: vals[1].clamp(0.0, 255.0).round() as u8,
            b: vals[2].clamp(0.0, 255.0).round() as u8,
            a: alpha,
        }),
        4 => {
            // CMYK (0..255) -> RGB
            let c = (vals[0] / 255.0).clamp(0.0, 1.0);
            let m = (vals[1] / 255.0).clamp(0.0, 1.0);
            let y = (vals[2] / 255.0).clamp(0.0, 1.0);
            let k = (vals[3] / 255.0).clamp(0.0, 1.0);
            Some(Rgba {
                r: (255.0 * (1.0 - c) * (1.0 - k)).round() as u8,
                g: (255.0 * (1.0 - m) * (1.0 - k)).round() as u8,
                b: (255.0 * (1.0 - y) * (1.0 - k)).round() as u8,
                a: alpha,
            })
        }
        _ => None,
    }
}

fn parse_gradient_stops(node: &XmlNode) -> Vec<GradientStop> {
    let mut stops = Vec::new();
    for seg in node.children_named("Segment") {
        let pos = seg.attr_f64("Position").unwrap_or(0.0).clamp(0.0, 1.0);
        if let Some(c) = seg.child("Color").and_then(parse_color) {
            stops.push(GradientStop {
                position: pos,
                color: c,
            });
        }
    }
    if stops.len() == 1 {
        let c = stops[0].color;
        stops.push(GradientStop { position: 1.0, color: c });
    }
    stops
}

fn parse_paint(node: &XmlNode) -> Option<Paint> {
    if let Some(ax) = node.child("AxialShd") {
        let start = ax.attr("StartPoint").and_then(parse_point).unwrap_or((0.0, 0.0));
        let end = ax.attr("EndPoint").and_then(parse_point).unwrap_or((1.0, 0.0));
        let extend = ax.attr("Extend").and_then(|s| s.parse().ok()).unwrap_or(0);
        let stops = parse_gradient_stops(ax);
        if !stops.is_empty() {
            return Some(Paint::Axial(AxialGradient {
                start,
                end,
                extend,
                stops,
            }));
        }
    }
    if let Some(rad) = node.child("RadialShd") {
        let start_point = rad.attr("StartPoint").and_then(parse_point).unwrap_or((0.0, 0.0));
        let end_point = rad.attr("EndPoint").and_then(parse_point).unwrap_or(start_point);
        let start_radius = rad.attr_f64("StartRadius").unwrap_or(0.0);
        let end_radius = rad.attr_f64("EndRadius").unwrap_or(1.0);
        let extend = rad.attr("Extend").and_then(|s| s.parse().ok()).unwrap_or(0);
        let stops = parse_gradient_stops(rad);
        if !stops.is_empty() {
            return Some(Paint::Radial(RadialGradient {
                start_point,
                end_point,
                start_radius,
                end_radius,
                extend,
                stops,
            }));
        }
    }
    if let Some(g) = node.child("GouraudShd") {
        let extend = g.attr("Extend").and_then(|s| s.parse().ok()).unwrap_or(0);
        let back_color = g.child("BackColor").and_then(parse_color);
        let mut points = Vec::new();
        for pt in g.children_named("Point") {
            let x = pt.attr_f64("X").unwrap_or(0.0);
            let y = pt.attr_f64("Y").unwrap_or(0.0);
            let edge_flag = pt.attr("EdgeFlag").and_then(|s| s.parse().ok()).unwrap_or(0);
            let color = pt.child("Color").and_then(parse_color).unwrap_or(Rgba::BLACK);
            points.push(GouraudPoint { x, y, edge_flag, color });
        }
        if !points.is_empty() {
            return Some(Paint::Gouraud(GouraudGradient {
                points,
                back_color,
                extend,
            }));
        }
    }
    if let Some(pat) = node.child("Pattern") {
        let width = pat.attr_f64("Width").unwrap_or(0.0);
        let height = pat.attr_f64("Height").unwrap_or(0.0);
        if width > 0.0 && height > 0.0 {
            let x_step = pat.attr_f64("XStep").unwrap_or(width).max(width);
            let y_step = pat.attr_f64("YStep").unwrap_or(height).max(height);
            let reflect_method = pat.attr("ReflectMethod").unwrap_or("Normal").to_string();
            let relative_to = pat.attr("RelativeTo").unwrap_or("Object").to_string();
            let ctm = pat.attr("CTM").and_then(parse_matrix);
            let cell_objects = pat
                .child("CellContent")
                .map(|c| parse_objects(&c.children))
                .unwrap_or_default();
            if !cell_objects.is_empty() {
                return Some(Paint::Pattern(PatternSpec {
                    width,
                    height,
                    x_step,
                    y_step,
                    reflect_method,
                    relative_to,
                    ctm,
                    cell_objects,
                }));
            }
        }
    }
    parse_color(node).map(Paint::Color)
}

fn parse_outlines(node: &XmlNode, page_map: &HashMap<String, usize>) -> Vec<OutlineItem> {
    node.children_named("OutlineElem")
        .map(|elem| {
            let title = elem.attr("Title").unwrap_or("").to_string();
            let page_id = extract_goto_page_id(elem);
            let page_index = page_id.as_deref().and_then(|id| page_map.get(id).copied());
            let children = parse_outlines(elem, page_map);
            OutlineItem {
                title,
                page_id,
                page_index,
                children,
            }
        })
        .collect()
}

fn parse_bookmarks(node: &XmlNode, page_map: &HashMap<String, usize>) -> Vec<BookmarkItem> {
    node.children_named("Bookmark")
        .map(|bm| {
            let name = bm.attr("Name").unwrap_or("").to_string();
            let page_id = bm
                .child("Dest")
                .and_then(|d| d.attr("PageID").map(|s| s.to_string()));
            let page_index = page_id.as_deref().and_then(|id| page_map.get(id).copied());
            BookmarkItem {
                name,
                page_id,
                page_index,
            }
        })
        .collect()
}

fn extract_goto_page_id(elem: &XmlNode) -> Option<String> {
    elem.child("Actions")
        .and_then(|a| a.child("Action"))
        .and_then(|a| a.child("Goto"))
        .and_then(|g| g.child("Dest"))
        .and_then(|d| d.attr("PageID").map(|s| s.to_string()))
}
