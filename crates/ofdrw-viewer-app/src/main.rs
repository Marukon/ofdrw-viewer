#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Color32, ColorImage, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use ofdrw_engine::{
    LayerVisibility, OfdDocument, OutlineItem, ReferenceStatus, SearchHit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    Thumbnails,
    Outline,
    Layers,
    Signatures,
    Attachments,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Single,
    Continuous,
}

struct OfdViewerApp {
    doc: Option<OfdDocument>,
    current_page: usize,
    page_input: String,
    zoom: f32,
    rotation_quads: u8, // 0, 1, 2, 3 (x90 deg)
    view_mode: ViewMode,
    dark_mode: bool,

    // Sidebar & Findbar
    show_sidebar: bool,
    sidebar_tab: SidebarTab,
    show_findbar: bool,
    search_query: String,
    search_hits: Vec<SearchHit>,
    active_hit: usize,

    // Layer visibility
    visibility: LayerVisibility,
    visibility_rev: u64,

    // Render caches
    page_textures: HashMap<(usize, u32, u64), TextureHandle>,
    thumb_textures: HashMap<(usize, u64), TextureHandle>,
    status_message: String,
    error_banner: Option<String>,
}

impl Default for OfdViewerApp {
    fn default() -> Self {
        Self {
            doc: None,
            current_page: 0,
            page_input: "1".to_string(),
            zoom: 1.0,
            rotation_quads: 0,
            view_mode: ViewMode::Single,
            dark_mode: false,
            show_sidebar: true,
            sidebar_tab: SidebarTab::Thumbnails,
            show_findbar: false,
            search_query: String::new(),
            search_hits: Vec::new(),
            active_hit: 0,
            visibility: LayerVisibility::default(),
            visibility_rev: 0,
            page_textures: HashMap::new(),
            thumb_textures: HashMap::new(),
            status_message: "就绪 — 点击「打开」或拖拽 .ofd 文件到窗口".to_string(),
            error_banner: None,
        }
    }
}

impl OfdViewerApp {
    fn new(cc: &eframe::CreationContext<'_>, initial_file: Option<PathBuf>) -> Self {
        install_cjk_fonts(&cc.egui_ctx);
        let mut app = Self::default();
        if let Some(path) = initial_file {
            app.open_path(&path);
        }
        app
    }

    fn open_path(&mut self, path: &Path) {
        match OfdDocument::open_file(path) {
            Ok(doc) => {
                let count = doc.page_count();
                let name = doc.file_name.clone();
                let sig_count = doc.signatures.len();
                self.doc = Some(doc);
                self.current_page = 0;
                self.page_input = "1".to_string();
                self.zoom = 1.0;
                self.rotation_quads = 0;
                self.page_textures.clear();
                self.thumb_textures.clear();
                self.search_hits.clear();
                self.active_hit = 0;
                self.error_banner = None;
                self.status_message = if sig_count > 0 {
                    format!("已打开: {name} ({count} 页，含 {sig_count} 个签章)")
                } else {
                    format!("已打开: {name} ({count} 页)")
                };
            }
            Err(err) => {
                self.error_banner = Some(format!("打开失败: {err}"));
                self.status_message = "文档打开失败".to_string();
            }
        }
    }

    fn open_file_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("OFD 文档", &["ofd", "OFD"])
            .pick_file()
        {
            self.open_path(&path);
        }
    }

    fn export_current_page_png(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return; };
        let default_name = format!(
            "{}-page-{:03}.png",
            doc.file_name.trim_end_matches(".ofd"),
            self.current_page + 1
        );
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("PNG 图片", &["png"])
            .save_file()
        {
            match doc
                .render_page(self.current_page, 192.0, self.visibility)
                .and_then(|p| p.encode_png())
            {
                Ok(png) => match std::fs::write(&path, png) {
                    Ok(()) => {
                        self.status_message = format!("已导出当前页到 {}", path.display());
                    }
                    Err(e) => {
                        self.error_banner = Some(format!("保存 PNG 失败: {e}"));
                    }
                },
                Err(e) => {
                    self.error_banner = Some(format!("渲染/编码 PNG 失败: {e}"));
                }
            }
        }
    }

    fn export_all_pages_png(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return; };
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            let mut ok_count = 0usize;
            for i in 0..doc.page_count() {
                if let Ok(png) = doc
                    .render_page(i, 150.0, self.visibility)
                    .and_then(|p| p.encode_png())
                {
                    let target = dir.join(format!("page-{:03}.png", i + 1));
                    if std::fs::write(target, png).is_ok() {
                        ok_count += 1;
                    }
                }
            }
            self.status_message = format!("已批量导出 {ok_count}/{} 页至 {}", doc.page_count(), dir.display());
        }
    }

    fn goto_page(&mut self, index: usize) {
        let Some(doc) = self.doc.as_ref() else { return; };
        if doc.page_count() == 0 {
            return;
        }
        let clamped = index.min(doc.page_count() - 1);
        self.current_page = clamped;
        self.page_input = (clamped + 1).to_string();
    }

    fn run_search(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return; };
        self.search_hits = doc.search_text(&self.search_query);
        self.active_hit = 0;
        if let Some(first) = self.search_hits.first() {
            let p = first.page_index;
            self.goto_page(p);
            self.status_message = format!("找到 {} 处匹配", self.search_hits.len());
        } else if !self.search_query.trim().is_empty() {
            self.status_message = format!("未找到 \"{}\"", self.search_query.trim());
        }
    }

    fn invalidate_renders(&mut self) {
        self.visibility_rev = self.visibility_rev.wrapping_add(1);
    }

    fn get_or_render_page_tex(
        &mut self,
        ctx: &egui::Context,
        page_index: usize,
        dpi: f32,
    ) -> Option<TextureHandle> {
        let dpi_key = (dpi.round() as u32).clamp(48, 300);
        let key = (page_index, dpi_key, self.visibility_rev);
        if let Some(tex) = self.page_textures.get(&key) {
            return Some(tex.clone());
        }
        let doc = self.doc.as_ref()?;
        let rendered = doc.render_page(page_index, dpi_key as f32, self.visibility).ok()?;
        let color_img = ColorImage::from_rgba_unmultiplied(
            [rendered.width as usize, rendered.height as usize],
            &rendered.rgba,
        );
        let tex = ctx.load_texture(
            format!("page-{page_index}-{dpi_key}-{}", self.visibility_rev),
            color_img,
            TextureOptions::LINEAR,
        );
        // Simple cache cap to avoid unbounded memory usage on huge documents
        if self.page_textures.len() > 24 {
            self.page_textures.clear();
        }
        self.page_textures.insert(key, tex.clone());
        Some(tex)
    }

    fn get_or_render_thumb_tex(
        &mut self,
        ctx: &egui::Context,
        page_index: usize,
    ) -> Option<TextureHandle> {
        let key = (page_index, self.visibility_rev);
        if let Some(tex) = self.thumb_textures.get(&key) {
            return Some(tex.clone());
        }
        let doc = self.doc.as_ref()?;
        let rendered = doc.render_page(page_index, 24.0, self.visibility).ok()?;
        let color_img = ColorImage::from_rgba_unmultiplied(
            [rendered.width as usize, rendered.height as usize],
            &rendered.rgba,
        );
        let tex = ctx.load_texture(
            format!("thumb-{page_index}-{}", self.visibility_rev),
            color_img,
            TextureOptions::LINEAR,
        );
        self.thumb_textures.insert(key, tex.clone());
        Some(tex)
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Handle dropped .ofd files
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.first() {
            if first
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("ofd"))
                .unwrap_or(false)
            {
                self.open_path(first);
            }
        }

        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::O)) {
            self.open_file_dialog();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
            self.show_findbar = !self.show_findbar;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Plus) || i.consume_key(Modifiers::CTRL, Key::Equals)) {
            self.zoom = (self.zoom * 1.15).min(4.0);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Minus)) {
            self.zoom = (self.zoom / 1.15).max(0.25);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Num0)) {
            self.zoom = 1.0;
        }
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::PageDown) || i.key_pressed(Key::ArrowRight)) {
                let next = self.current_page.saturating_add(1);
                self.goto_page(next);
            }
            if ctx.input(|i| i.key_pressed(Key::PageUp) || i.key_pressed(Key::ArrowLeft)) {
                let prev = self.current_page.saturating_sub(1);
                self.goto_page(prev);
            }
            if ctx.input(|i| i.key_pressed(Key::Home)) {
                self.goto_page(0);
            }
            if ctx.input(|i| i.key_pressed(Key::End)) {
                if let Some(doc) = self.doc.as_ref() {
                    let last = doc.page_count().saturating_sub(1);
                    self.goto_page(last);
                }
            }
        }
    }

    fn render_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("📂 打开").clicked() {
                    self.open_file_dialog();
                }
                if ui
                    .button(if self.show_sidebar { "◧ 隐藏侧栏" } else { "◧ 显示侧栏" })
                    .clicked()
                {
                    self.show_sidebar = !self.show_sidebar;
                }

                ui.separator();

                let page_count = self.doc.as_ref().map(|d| d.page_count()).unwrap_or(0);
                let has_doc = page_count > 0;

                if ui
                    .add_enabled(has_doc && self.current_page > 0, egui::Button::new("◀"))
                    .on_hover_text("上一页 (PageUp)")
                    .clicked()
                {
                    self.goto_page(self.current_page.saturating_sub(1));
                }

                let te = ui.add_enabled(
                    has_doc,
                    egui::TextEdit::singleline(&mut self.page_input)
                        .desired_width(40.0)
                        .horizontal_align(egui::Align::Center),
                );
                if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if let Ok(p) = self.page_input.trim().parse::<usize>() {
                        if p >= 1 {
                            self.goto_page(p - 1);
                        }
                    }
                }
                ui.label(format!("/ {page_count}"));

                if ui
                    .add_enabled(has_doc && self.current_page + 1 < page_count, egui::Button::new("▶"))
                    .on_hover_text("下一页 (PageDown)")
                    .clicked()
                {
                    self.goto_page(self.current_page + 1);
                }

                ui.separator();

                if ui.button("－").on_hover_text("缩小 (Ctrl+-)").clicked() {
                    self.zoom = (self.zoom / 1.15).max(0.25);
                }
                ui.label(format!("{:.0}%", self.zoom * 100.0));
                if ui.button("＋").on_hover_text("放大 (Ctrl++)").clicked() {
                    self.zoom = (self.zoom * 1.15).min(4.0);
                }
                if ui.button("100%").on_hover_text("重置缩放 (Ctrl+0)").clicked() {
                    self.zoom = 1.0;
                }
                if ui.button("适应宽度").clicked() {
                    if let Some(doc) = self.doc.as_ref() {
                        if let Ok((w_mm, _)) = doc.page_size_mm(self.current_page) {
                            let avail_w = ctx.screen_rect().width()
                                - if self.show_sidebar { 270.0 } else { 40.0 };
                            let base_px = (w_mm as f32 / 25.4) * 96.0;
                            if base_px > 1.0 {
                                self.zoom = ((avail_w - 32.0) / base_px).clamp(0.25, 4.0);
                            }
                        }
                    }
                }
                if ui.button("↻ 旋转").on_hover_text("顺时针旋转 90°").clicked() {
                    self.rotation_quads = (self.rotation_quads + 1) % 4;
                }

                ui.separator();

                ui.selectable_value(&mut self.view_mode, ViewMode::Single, "单页");
                ui.selectable_value(&mut self.view_mode, ViewMode::Continuous, "连续");

                ui.separator();

                if ui
                    .selectable_label(self.show_findbar, "🔍 查找")
                    .on_hover_text("查找文字 (Ctrl+F)")
                    .clicked()
                {
                    self.show_findbar = !self.show_findbar;
                }

                if ui
                    .add_enabled(has_doc, egui::Button::new("导出本页PNG"))
                    .clicked()
                {
                    self.export_current_page_png();
                }
                if ui
                    .add_enabled(has_doc, egui::Button::new("全部导出PNG"))
                    .clicked()
                {
                    self.export_all_pages_png();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(if self.dark_mode { "☀ 浅色" } else { "🌙 深色" })
                        .clicked()
                    {
                        self.dark_mode = !self.dark_mode;
                    }
                });
            });
            ui.add_space(3.0);
        });
    }

    fn render_findbar(&mut self, ctx: &egui::Context) {
        if !self.show_findbar {
            return;
        }
        egui::TopBottomPanel::top("findbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("查找:");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("输入关键字后回车...")
                        .desired_width(220.0),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.run_search();
                }
                if ui.button("搜索").clicked() {
                    self.run_search();
                }
                if !self.search_hits.is_empty() {
                    if ui.button("上一个").clicked() {
                        if self.active_hit == 0 {
                            self.active_hit = self.search_hits.len() - 1;
                        } else {
                            self.active_hit -= 1;
                        }
                        let p = self.search_hits[self.active_hit].page_index;
                        self.goto_page(p);
                    }
                    if ui.button("下一个").clicked() {
                        self.active_hit = (self.active_hit + 1) % self.search_hits.len();
                        let p = self.search_hits[self.active_hit].page_index;
                        self.goto_page(p);
                    }
                    ui.label(format!("{}/{}", self.active_hit + 1, self.search_hits.len()));
                }
                if ui.button("✕").clicked() {
                    self.show_findbar = false;
                }
            });
        });
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        if !self.show_sidebar {
            return;
        }
        egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(240.0)
            .min_width(180.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Thumbnails, "缩略图");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Outline, "大纲");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Layers, "图层");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Signatures, "签章");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Attachments, "附件");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Info, "信息");
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| match self.sidebar_tab {
                    SidebarTab::Thumbnails => self.ui_thumbnails(ui, ctx),
                    SidebarTab::Outline => self.ui_outline(ui),
                    SidebarTab::Layers => self.ui_layers(ui),
                    SidebarTab::Signatures => self.ui_signatures(ui),
                    SidebarTab::Attachments => self.ui_attachments(ui),
                    SidebarTab::Info => self.ui_info(ui),
                });
            });
    }

    fn ui_thumbnails(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let count = self.doc.as_ref().map(|d| d.page_count()).unwrap_or(0);
        if count == 0 {
            ui.weak("暂无页面");
            return;
        }
        for i in 0..count {
            let is_active = i == self.current_page;
            let frame_stroke = if is_active {
                Stroke::new(2.0_f32, Color32::from_rgb(37, 99, 235))
            } else {
                Stroke::new(1.0_f32, Color32::from_gray(160))
            };
            ui.vertical_centered(|ui| {
                if let Some(tex) = self.get_or_render_thumb_tex(ctx, i) {
                    let size = tex.size_vec2();
                    let scale = (150.0 / size.x.max(1.0)).min(1.0);
                    let display = size * scale;
                    let (rect, resp) = ui.allocate_exact_size(display, Sense::click());
                    ui.painter().image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.painter().rect_stroke(rect, 2.0, frame_stroke, egui::StrokeKind::Outside);
                    if resp.clicked() {
                        self.goto_page(i);
                    }
                }
                ui.label(if is_active {
                    RichText::new(format!("第 {} 页", i + 1)).strong()
                } else {
                    RichText::new(format!("第 {} 页", i + 1))
                });
                ui.add_space(6.0);
            });
        }
    }

    fn ui_outline(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_ref() else {
            ui.weak("未打开文档");
            return;
        };
        let outlines = doc.outlines().to_vec();
        let bookmarks = doc.bookmarks().to_vec();
        if outlines.is_empty() && bookmarks.is_empty() {
            ui.weak("该文档不包含大纲或书签。");
            return;
        }
        let mut jump_to: Option<usize> = None;
        if !outlines.is_empty() {
            ui.label(RichText::new("文档大纲").strong());
            for item in &outlines {
                render_outline_node(ui, item, &mut jump_to);
            }
        }
        if !bookmarks.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("书签").strong());
            for bm in &bookmarks {
                if ui.link(&bm.name).clicked() {
                    if let Some(p) = bm.page_index {
                        jump_to = Some(p);
                    }
                }
            }
        }
        if let Some(p) = jump_to {
            self.goto_page(p);
        }
    }

    fn ui_layers(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        changed |= ui.checkbox(&mut self.visibility.show_templates, "模板层 (Template)").changed();
        changed |= ui.checkbox(&mut self.visibility.show_background, "背景层 (Background)").changed();
        changed |= ui.checkbox(&mut self.visibility.show_body, "正文层 (Body)").changed();
        changed |= ui.checkbox(&mut self.visibility.show_foreground, "前景层 (Foreground)").changed();
        changed |= ui.checkbox(&mut self.visibility.show_annotations, "注释层 (Annotations)").changed();
        changed |= ui.checkbox(&mut self.visibility.show_stamps, "电子签章层 (Stamps)").changed();
        if changed {
            self.invalidate_renders();
        }
    }

    fn ui_signatures(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_ref() else {
            ui.weak("未打开文档");
            return;
        };
        if doc.signatures.is_empty() {
            ui.weak("该文档不含电子签章。");
            return;
        }
        for sig in &doc.signatures {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                let badge = if sig.overall_valid {
                    RichText::new("✔ 摘要校验通过").color(Color32::from_rgb(22, 163, 74)).strong()
                } else {
                    RichText::new("⚠ 摘要校验未通过/不完整").color(Color32::from_rgb(217, 119, 6)).strong()
                };
                ui.label(RichText::new(format!("签章 #{}", sig.id)).strong());
                ui.label(badge);
                if !sig.provider_name.is_empty() {
                    ui.label(format!("提供商: {}", sig.provider_name));
                }
                if !sig.sign_date.is_empty() {
                    ui.label(format!("签署时间: {}", sig.sign_date));
                }
                if !sig.sign_method.is_empty() {
                    ui.label(format!("签名算法: {}", sig.sign_method));
                }
                ui.label(format!("引用文件: {} 项", sig.references.len()));
                for r in &sig.references {
                    let color = match r.status {
                        ReferenceStatus::Valid => Color32::from_rgb(22, 163, 74),
                        _ => Color32::from_rgb(220, 38, 38),
                    };
                    ui.label(RichText::new(format!("  • [{}] {}", r.algorithm, r.file_ref)).small().color(color));
                }
            });
            ui.add_space(6.0);
        }
    }

    fn ui_attachments(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_ref() else {
            ui.weak("未打开文档");
            return;
        };
        let list = doc.attachments().to_vec();
        if list.is_empty() {
            ui.weak("该文档不包含附件。");
            return;
        }
        for att in list {
            ui.horizontal(|ui| {
                ui.label(&att.name);
                if ui.small_button("另存为").clicked() {
                    if let Ok(bytes) = doc.read_attachment(&att) {
                        if let Some(save_path) = rfd::FileDialog::new()
                            .set_file_name(&att.name)
                            .save_file()
                        {
                            if let Err(e) = std::fs::write(&save_path, bytes) {
                                self.error_banner = Some(format!("保存附件失败: {e}"));
                            } else {
                                self.status_message = format!("已保存附件至 {}", save_path.display());
                            }
                        }
                    }
                }
            });
        }
    }

    fn ui_info(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_ref() else {
            ui.weak("未打开文档");
            return;
        };
        let info = doc.doc_info();
        ui.label(format!("文件名: {}", doc.file_name));
        ui.label(format!("总页数: {}", doc.page_count()));
        if let Ok((w, h)) = doc.page_size_mm(self.current_page) {
            ui.label(format!("当前页尺寸: {:.1} × {:.1} mm", w, h));
        }
        if !info.title.is_empty() {
            ui.label(format!("标题: {}", info.title));
        }
        if !info.author.is_empty() {
            ui.label(format!("作者: {}", info.author));
        }
        if !info.creator.is_empty() {
            ui.label(format!("创建工具: {} {}", info.creator, info.creator_version));
        }
        if !info.creation_date.is_empty() {
            ui.label(format!("创建时间: {}", info.creation_date));
        }
        if !info.mod_date.is_empty() {
            ui.label(format!("修改时间: {}", info.mod_date));
        }
        ui.separator();
        ui.label(format!("加密状态: {}", doc.encryption.detail));
        let warnings = doc.warnings();
        if !warnings.is_empty() {
            ui.separator();
            ui.label(RichText::new(format!("解析警告 ({}):", warnings.len())).color(Color32::from_rgb(217, 119, 6)));
            for w in warnings.iter().take(20) {
                ui.label(RichText::new(format!("• [{}] {}", w.code, w.message)).small());
            }
        }
    }

    fn render_viewport(&mut self, ctx: &egui::Context) {
        let bg = if self.dark_mode {
            Color32::from_rgb(30, 32, 36)
        } else {
            Color32::from_rgb(228, 231, 236)
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(bg))
            .show(ctx, |ui| {
                if let Some(err) = self.error_banner.clone() {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(254, 226, 226))
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(Color32::from_rgb(153, 27, 27), err);
                                if ui.small_button("关闭").clicked() {
                                    self.error_banner = None;
                                }
                            });
                        });
                }

                let Some(page_count) = self.doc.as_ref().map(|d| d.page_count()) else {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.35);
                            ui.heading("OFDRW-Viewer (Rust Windows 原生版)");
                            ui.add_space(8.0);
                            ui.label("拖拽 .ofd 文件至此窗口，或点击上方「打开」按钮浏览文档。");
                            ui.add_space(12.0);
                            if ui.button("📂 打开 OFD 文件").clicked() {
                                self.open_file_dialog();
                            }
                        });
                    });
                    return;
                };

                let base_dpi = 96.0 * self.zoom;
                let render_dpi = base_dpi.clamp(48.0, 288.0);

                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        match self.view_mode {
                            ViewMode::Single => {
                                self.draw_page_card(ui, ctx, self.current_page, base_dpi, render_dpi);
                            }
                            ViewMode::Continuous => {
                                for i in 0..page_count {
                                    self.draw_page_card(ui, ctx, i, base_dpi, render_dpi);
                                    ui.add_space(14.0);
                                }
                            }
                        }
                        ui.add_space(24.0);
                    });
                });
            });
    }

    fn draw_page_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        page_index: usize,
        display_dpi: f32,
        render_dpi: f32,
    ) {
        let Some((w_mm, h_mm)) = self.doc.as_ref().and_then(|d| d.page_size_mm(page_index).ok()) else {
            return;
        };
        let scale = display_dpi / 25.4;
        let orig_size = Vec2::new(w_mm as f32 * scale, h_mm as f32 * scale);
        let draw_size = if self.rotation_quads % 2 == 1 {
            Vec2::new(orig_size.y, orig_size.x)
        } else {
            orig_size
        };

        let (rect, _) = ui.allocate_exact_size(draw_size, Sense::hover());

        // Subtle drop shadow
        let shadow = rect.translate(Vec2::new(3.0, 3.0));
        ui.painter()
            .rect_filled(shadow, 2.0, Color32::from_black_alpha(45));
        ui.painter().rect_filled(rect, 0.0, Color32::WHITE);

        if let Some(tex) = self.get_or_render_page_tex(ctx, page_index, render_dpi) {
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uv = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            let rot = self.rotation_quads as usize;
            let corners = [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
            ];
            for i in 0..4 {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: corners[(i + rot) % 4],
                    uv: uv[i],
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(mesh);
        }

        // Draw search hit highlights on page (unrotated view)
        if self.rotation_quads == 0 && !self.search_hits.is_empty() {
            for (idx, hit) in self.search_hits.iter().enumerate() {
                if hit.page_index != page_index {
                    continue;
                }
                let hx = rect.left() + (hit.bounds.x as f32) * scale;
                let hy = rect.top() + (hit.bounds.y as f32) * scale;
                let hw = (hit.bounds.w as f32 * scale).max(16.0);
                let hh = (hit.bounds.h as f32 * scale).max(12.0);
                let hrect = Rect::from_min_size(Pos2::new(hx, hy), Vec2::new(hw, hh));
                let fill = if idx == self.active_hit {
                    Color32::from_rgba_unmultiplied(245, 158, 11, 110)
                } else {
                    Color32::from_rgba_unmultiplied(253, 224, 71, 80)
                };
                ui.painter().rect_filled(hrect, 2.0, fill);
            }
        }
    }

    fn render_statusbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.status_message).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(doc) = self.doc.as_ref() {
                        if let Ok((w, h)) = doc.page_size_mm(self.current_page) {
                            ui.label(RichText::new(format!("{:.1} × {:.1} mm", w, h)).small());
                        }
                    }
                });
            });
        });
    }
}

impl eframe::App for OfdViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.set_visuals(if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });

        self.handle_shortcuts(ctx);
        self.render_toolbar(ctx);
        self.render_findbar(ctx);
        self.render_sidebar(ctx);
        self.render_statusbar(ctx);
        self.render_viewport(ctx);
    }
}

fn render_outline_node(ui: &mut egui::Ui, item: &OutlineItem, jump_to: &mut Option<usize>) {
    if item.children.is_empty() {
        if ui.link(&item.title).clicked() {
            if let Some(p) = item.page_index {
                *jump_to = Some(p);
            }
        }
    } else {
        egui::CollapsingHeader::new(&item.title)
            .default_open(true)
            .show(ui, |ui| {
                if let Some(p) = item.page_index {
                    if ui.small_button("跳转到此节").clicked() {
                        *jump_to = Some(p);
                    }
                }
                for child in &item.children {
                    render_outline_node(ui, child, jump_to);
                }
            });
    }
}

fn install_cjk_fonts(ctx: &egui::Context) {
    let candidates: Vec<&str> = if cfg!(target_os = "windows") {
        vec![
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\simsun.ttc",
            r"C:\Windows\Fonts\simhei.ttf",
        ]
    } else {
        vec![
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        ]
    };

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "cjk_ui".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk_ui".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk_ui".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

fn main() -> eframe::Result<()> {
    let initial_file = std::env::args().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OFDRW-Viewer — Windows 原生 OFD 阅读器 (Rust)")
            .with_inner_size([1240.0, 860.0])
            .with_min_inner_size([640.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "ofdrw-viewer",
        options,
        Box::new(move |cc| Ok(Box::new(OfdViewerApp::new(cc, initial_file)))),
    )
}
