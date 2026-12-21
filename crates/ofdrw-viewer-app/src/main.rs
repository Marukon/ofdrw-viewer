#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, IconData, Key, Modifiers, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use icons::{icon_button, icon_dropdown_button, icon_text_button, paint_icon, Icon};
use ofdrw_engine::{LayerVisibility, OfdDocument, OutlineItem, ReferenceStatus, SearchHit};

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
const ACCENT: Color32 = Color32::from_rgb(37, 99, 235);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    Thumbnails,
    Outline,
    Layers,
    Attachments,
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
    rotation_quads: u8,
    view_mode: ViewMode,
    dark_mode: bool,

    // Sidebar (4 concise tabs on one row)
    show_sidebar: bool,
    sidebar_tab: SidebarTab,

    // Top-bar panels / dialogs
    show_findbar: bool,
    show_export_menu: bool,
    show_signatures_dialog: bool,
    show_info_dialog: bool,

    // Search state
    search_query: String,
    search_hits: Vec<SearchHit>,
    active_hit: usize,

    // Layer visibility
    visibility: LayerVisibility,
    visibility_rev: u64,

    // Render caches
    page_textures: HashMap<(usize, u32, u64), TextureHandle>,
    thumb_textures: HashMap<(usize, u64), TextureHandle>,
    seal_textures: HashMap<String, TextureHandle>,
    logo_texture: Option<TextureHandle>,

    // Password decryption dialog state
    pending_encrypted_path: Option<PathBuf>,
    decrypt_user_input: String,
    decrypt_password_input: String,
    decrypt_error: Option<String>,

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
            show_export_menu: false,
            show_signatures_dialog: false,
            show_info_dialog: false,
            search_query: String::new(),
            search_hits: Vec::new(),
            active_hit: 0,
            visibility: LayerVisibility::default(),
            visibility_rev: 0,
            page_textures: HashMap::new(),
            thumb_textures: HashMap::new(),
            seal_textures: HashMap::new(),
            logo_texture: None,
            pending_encrypted_path: None,
            decrypt_user_input: String::new(),
            decrypt_password_input: String::new(),
            decrypt_error: None,
            status_message: "就绪 — 点击「打开」或拖拽 .ofd 文件至此窗口".to_string(),
            error_banner: None,
        }
    }
}

impl OfdViewerApp {
    fn new(cc: &eframe::CreationContext<'_>, initial_file: Option<PathBuf>) -> Self {
        install_cjk_fonts(&cc.egui_ctx);
        let mut app = Self::default();
        app.logo_texture = load_logo_texture(&cc.egui_ctx);
        if let Some(path) = initial_file {
            app.open_path(&path);
        }
        app
    }

    fn apply_opened_doc(&mut self, doc: OfdDocument) {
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
        self.seal_textures.clear();
        self.search_hits.clear();
        self.active_hit = 0;
        self.error_banner = None;
        self.pending_encrypted_path = None;
        self.decrypt_password_input.clear();
        self.decrypt_error = None;
        self.status_message = if sig_count > 0 {
            format!("已打开: {name}  |  {count} 页  |  {sig_count} 个电子签章")
        } else {
            format!("已打开: {name}  |  {count} 页")
        };
    }

    fn open_path(&mut self, path: &Path) {
        match OfdDocument::open_file(path) {
            Ok(doc) => self.apply_opened_doc(doc),
            Err(ofdrw_engine::OfdError::Encrypted) => {
                self.pending_encrypted_path = Some(path.to_path_buf());
                self.decrypt_password_input.clear();
                self.decrypt_error = None;
                self.error_banner = None;
                self.status_message = "文档已加密，请输入打开口令".to_string();
            }
            Err(err) => {
                self.error_banner = Some(format!("打开失败: {err}"));
                self.status_message = "文档打开失败".to_string();
            }
        }
    }

    fn try_decrypt_pending(&mut self) {
        let Some(path) = self.pending_encrypted_path.clone() else { return; };
        let user_opt = {
            let trimmed = self.decrypt_user_input.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        };
        match OfdDocument::open_file_with_password(&path, &self.decrypt_password_input, user_opt) {
            Ok(doc) => self.apply_opened_doc(doc),
            Err(err) => {
                self.decrypt_error = Some(format!("解密失败: {err}"));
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
        let stem = doc.file_name.trim_end_matches(".ofd").trim_end_matches(".OFD");
        let default_name = format!("{stem}-page-{:03}.png", self.current_page + 1);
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
                    Ok(()) => self.status_message = format!("已导出当前页: {}", path.display()),
                    Err(e) => self.error_banner = Some(format!("保存 PNG 失败: {e}")),
                },
                Err(e) => self.error_banner = Some(format!("渲染/编码 PNG 失败: {e}")),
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
            self.status_message = format!("已导出 {ok_count}/{} 页至 {}", doc.page_count(), dir.display());
        }
    }

    fn export_pdf(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return; };
        let stem = doc.file_name.trim_end_matches(".ofd").trim_end_matches(".OFD");
        let default_name = format!("{stem}.pdf");
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("PDF 文档", &["pdf"])
            .save_file()
        {
            match doc.export_pdf(180.0, self.visibility) {
                Ok(bytes) => match std::fs::write(&path, &bytes) {
                    Ok(()) => {
                        self.status_message = format!(
                            "已另存为 PDF ({} 页, {:.1} KB): {}",
                            doc.page_count(),
                            bytes.len() as f64 / 1024.0,
                            path.display()
                        );
                    }
                    Err(e) => self.error_banner = Some(format!("写入 PDF 失败: {e}")),
                },
                Err(e) => self.error_banner = Some(format!("导出 PDF 失败: {e}")),
            }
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
        let dpi_key = (dpi.round() as u32).clamp(48, 288);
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
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::S)) && self.doc.is_some() {
            self.export_pdf();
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

    fn divider_color(&self) -> Color32 {
        if self.dark_mode {
            Color32::from_rgb(39, 39, 42) // zinc-800
        } else {
            Color32::from_rgb(229, 231, 235) // gray-200
        }
    }

    fn pill_bg(&self) -> Color32 {
        if self.dark_mode {
            Color32::from_rgb(39, 39, 42) // zinc-800
        } else {
            Color32::from_rgb(243, 244, 246) // gray-100
        }
    }

    fn canvas_bg(&self) -> Color32 {
        if self.dark_mode {
            Color32::from_rgb(9, 9, 11) // zinc-950
        } else {
            Color32::from_rgb(243, 244, 246) // gray-100
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let mut visuals = if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let chrome = if self.dark_mode {
            Color32::from_rgb(24, 24, 27) // zinc-900
        } else {
            Color32::WHITE
        };
        let hover = if self.dark_mode {
            Color32::from_rgb(39, 39, 42)
        } else {
            Color32::from_rgb(243, 244, 246)
        };
        let active = if self.dark_mode {
            Color32::from_rgb(52, 52, 58)
        } else {
            Color32::from_rgb(229, 231, 235)
        };
        let div = self.divider_color();

        visuals.panel_fill = chrome;
        visuals.window_fill = chrome;
        visuals.faint_bg_color = hover;
        visuals.extreme_bg_color = hover;
        visuals.window_stroke = Stroke::new(1.0_f32, div);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(8);
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark_mode { 90 } else { 22 }),
        };
        visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark_mode { 80 } else { 18 }),
        };
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.18);
        visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, div);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
        visuals.widgets.inactive.bg_fill = hover;
        visuals.widgets.inactive.weak_bg_fill = hover;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.hovered.weak_bg_fill = hover;
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.active.corner_radius = CornerRadius::same(6);
        visuals.widgets.active.bg_fill = active;
        visuals.widgets.active.weak_bg_fill = active;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        ctx.set_visuals(visuals);
    }

    fn render_toolbar(&mut self, ctx: &egui::Context) {
        let div = self.divider_color();
        let frame = egui::Frame::NONE
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(egui::Margin::symmetric(12, 7));

        let resp = egui::TopBottomPanel::top("toolbar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    // Left: Open + Sidebar toggle
                    if icon_text_button(ui, Icon::FolderOpen, "打开", false, true, None)
                        .on_hover_text("打开 OFD 文件 (Ctrl+O)")
                        .clicked()
                    {
                        self.open_file_dialog();
                    }
                    if icon_button(
                        ui,
                        Icon::Sidebar,
                        self.show_sidebar,
                        true,
                        if self.show_sidebar { "隐藏侧栏" } else { "显示侧栏" },
                    )
                    .clicked()
                    {
                        self.show_sidebar = !self.show_sidebar;
                    }

                    ui.separator();

                    // Page navigation
                    let page_count = self.doc.as_ref().map(|d| d.page_count()).unwrap_or(0);
                    let has_doc = page_count > 0;

                    if icon_button(
                        ui,
                        Icon::ChevronLeft,
                        false,
                        has_doc && self.current_page > 0,
                        "上一页 (PageUp)",
                    )
                    .clicked()
                    {
                        self.goto_page(self.current_page.saturating_sub(1));
                    }

                    let te = ui.add_enabled(
                        has_doc,
                        egui::TextEdit::singleline(&mut self.page_input)
                            .desired_width(36.0)
                            .horizontal_align(egui::Align::Center),
                    );
                    if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        if let Ok(p) = self.page_input.trim().parse::<usize>() {
                            if p >= 1 {
                                self.goto_page(p - 1);
                            }
                        }
                    }
                    ui.label(RichText::new(format!("/ {page_count}")).small().weak());

                    if icon_button(
                        ui,
                        Icon::ChevronRight,
                        false,
                        has_doc && self.current_page + 1 < page_count,
                        "下一页 (PageDown)",
                    )
                    .clicked()
                    {
                        self.goto_page(self.current_page + 1);
                    }

                    ui.separator();

                    // Zoom & View
                    if icon_button(ui, Icon::Minus, false, has_doc, "缩小 (Ctrl+-)").clicked() {
                        self.zoom = (self.zoom / 1.15).max(0.25);
                    }
                    let zoom_resp = ui.add_enabled(
                        has_doc,
                        egui::Button::new(format!("{:.0}%", self.zoom * 100.0)).frame(false),
                    );
                    if zoom_resp.on_hover_text("点击重置为 100% (Ctrl+0)").clicked() {
                        self.zoom = 1.0;
                    }
                    if icon_button(ui, Icon::Plus, false, has_doc, "放大 (Ctrl++)").clicked() {
                        self.zoom = (self.zoom * 1.15).min(4.0);
                    }
                    if icon_button(ui, Icon::FitWidth, false, has_doc, "适应宽度").clicked() {
                        if let Some(doc) = self.doc.as_ref() {
                            if let Ok((w_mm, _)) = doc.page_size_mm(self.current_page) {
                                let avail_w = ctx.screen_rect().width()
                                    - if self.show_sidebar { 264.0 } else { 40.0 };
                                let base_px = (w_mm as f32 / 25.4) * 96.0;
                                if base_px > 1.0 {
                                    self.zoom = ((avail_w - 36.0) / base_px).clamp(0.25, 4.0);
                                }
                            }
                        }
                    }
                    if icon_button(ui, Icon::RotateCw, false, has_doc, "顺时针旋转 90°").clicked() {
                        self.rotation_quads = (self.rotation_quads + 1) % 4;
                    }

                    let mode_icon = match self.view_mode {
                        ViewMode::Single => Icon::SinglePage,
                        ViewMode::Continuous => Icon::Continuous,
                    };
                    let mode_tip = match self.view_mode {
                        ViewMode::Single => "当前：单页模式（点击切换为连续滚动）",
                        ViewMode::Continuous => "当前：连续滚动（点击切换为单页模式）",
                    };
                    if icon_button(ui, mode_icon, self.view_mode == ViewMode::Continuous, has_doc, mode_tip)
                        .clicked()
                    {
                        self.view_mode = match self.view_mode {
                            ViewMode::Single => ViewMode::Continuous,
                            ViewMode::Continuous => ViewMode::Single,
                        };
                    }

                    // Right-aligned group: Find, Export (PDF/PNG), Signatures, Info, Theme
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        let theme_icon = if self.dark_mode { Icon::Sun } else { Icon::Moon };
                        let theme_tip = if self.dark_mode { "切换到浅色主题" } else { "切换到深色主题" };
                        if icon_button(ui, theme_icon, false, true, theme_tip).clicked() {
                            self.dark_mode = !self.dark_mode;
                        }

                        if icon_text_button(ui, Icon::Info, "信息", self.show_info_dialog, has_doc, None)
                            .on_hover_text("文档信息与解析警告")
                            .clicked()
                        {
                            self.show_info_dialog = !self.show_info_dialog;
                        }

                        let sig_badge = self.doc.as_ref().and_then(|d| {
                            if d.signatures.is_empty() {
                                None
                            } else if d.signatures.iter().all(|s| s.overall_valid) {
                                Some(Color32::from_rgb(22, 163, 74))
                            } else {
                                Some(Color32::from_rgb(217, 119, 6))
                            }
                        });
                        if icon_text_button(
                            ui,
                            Icon::ShieldCheck,
                            "签章",
                            self.show_signatures_dialog,
                            has_doc,
                            sig_badge,
                        )
                        .on_hover_text("电子签章与摘要校验")
                        .clicked()
                        {
                            self.show_signatures_dialog = !self.show_signatures_dialog;
                        }

                        let export_resp = icon_dropdown_button(
                            ui,
                            Icon::Export,
                            "导出",
                            self.show_export_menu,
                            has_doc,
                        )
                        .on_hover_text("另存为 PDF 或导出 PNG 图片");
                        let export_id = ui.make_persistent_id("export_popup");
                        if export_resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(export_id));
                        }
                        self.show_export_menu = ui.memory(|m| m.is_popup_open(export_id));
                        egui::popup::popup_below_widget(
                            ui,
                            export_id,
                            &export_resp,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(156.0);
                                if ui.button("另存为 PDF... (Ctrl+S)").clicked() {
                                    self.export_pdf();
                                }
                                ui.separator();
                                if ui.button("导出当前页 PNG...").clicked() {
                                    self.export_current_page_png();
                                }
                                if ui.button("批量导出全部 PNG...").clicked() {
                                    self.export_all_pages_png();
                                }
                            },
                        );

                        if icon_button(ui, Icon::Search, self.show_findbar, has_doc, "查找文字 (Ctrl+F)")
                            .clicked()
                        {
                            self.show_findbar = !self.show_findbar;
                        }
                    });
                });
            });
        let bar_rect = resp.response.rect;
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("toolbar_line")))
            .line_segment(
                [Pos2::new(bar_rect.left(), bar_rect.bottom()), Pos2::new(bar_rect.right(), bar_rect.bottom())],
                Stroke::new(1.0_f32, div),
            );
    }

    fn render_findbar(&mut self, ctx: &egui::Context) {
        if !self.show_findbar {
            return;
        }
        let div = self.divider_color();
        let resp = egui::TopBottomPanel::top("findbar")
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.faint_bg_color)
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let ic_rect = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover()).0;
                    paint_icon(ui.painter(), ic_rect, Icon::Search, ui.visuals().weak_text_color());

                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("输入关键字回车查找...")
                            .desired_width(220.0),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.run_search();
                    }
                    if ui.button("查找").clicked() {
                        self.run_search();
                    }
                    if !self.search_hits.is_empty() {
                        if icon_button(ui, Icon::ChevronLeft, false, true, "上一处").clicked() {
                            if self.active_hit == 0 {
                                self.active_hit = self.search_hits.len() - 1;
                            } else {
                                self.active_hit -= 1;
                            }
                            let p = self.search_hits[self.active_hit].page_index;
                            self.goto_page(p);
                        }
                        if icon_button(ui, Icon::ChevronRight, false, true, "下一处").clicked() {
                            self.active_hit = (self.active_hit + 1) % self.search_hits.len();
                            let p = self.search_hits[self.active_hit].page_index;
                            self.goto_page(p);
                        }
                        ui.label(
                            RichText::new(format!("{} / {}", self.active_hit + 1, self.search_hits.len()))
                                .small()
                                .weak(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, false, true, "关闭查找栏").clicked() {
                            self.show_findbar = false;
                        }
                    });
                });
            });
        let fr = resp.response.rect;
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("findbar_line")))
            .line_segment(
                [Pos2::new(fr.left(), fr.bottom()), Pos2::new(fr.right(), fr.bottom())],
                Stroke::new(1.0_f32, div),
            );
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        if !self.show_sidebar {
            return;
        }
        let div = self.divider_color();
        let pill_bg = self.pill_bg();
        let active_pill = if self.dark_mode {
            Color32::from_rgb(24, 24, 27)
        } else {
            Color32::WHITE
        };
        let resp = egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(240.0)
            .min_width(210.0)
            .max_width(360.0)
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(10, 10)),
            )
            .show(ctx, |ui| {
                // Modern flat segmented tab control inside a soft rounded pill track
                let tabs = [
                    (SidebarTab::Thumbnails, Icon::Thumbnails, "缩略图"),
                    (SidebarTab::Outline, Icon::Outline, "大纲"),
                    (SidebarTab::Layers, Icon::Layers, "图层"),
                    (SidebarTab::Attachments, Icon::Attachment, "附件"),
                ];
                egui::Frame::NONE
                    .fill(pill_bg)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        let avail_w = ui.available_width();
                        let tab_w = (avail_w - 6.0) / 4.0;
                        let tab_h = 42.0;

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (tab, icon, label) in tabs {
                                let active = self.sidebar_tab == tab;
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(tab_w, tab_h), Sense::click());
                                if active {
                                    ui.painter().rect_filled(
                                        rect.translate(Vec2::new(0.0, 1.0)),
                                        CornerRadius::same(6),
                                        Color32::from_black_alpha(if self.dark_mode { 45 } else { 14 }),
                                    );
                                    ui.painter()
                                        .rect_filled(rect, CornerRadius::same(6), active_pill);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(6),
                                        active_pill.gamma_multiply(0.5),
                                    );
                                }
                                let col = if active {
                                    ACCENT
                                } else {
                                    ui.visuals().weak_text_color()
                                };
                                let ic_rect = Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 14.0),
                                    Vec2::splat(14.0),
                                );
                                paint_icon(ui.painter(), ic_rect, icon, col);
                                let galley = ui.painter().layout_no_wrap(
                                    label.to_owned(),
                                    egui::FontId::proportional(11.0),
                                    col,
                                );
                                ui.painter().galley(
                                    Pos2::new(
                                        rect.center().x - galley.size().x * 0.5,
                                        rect.bottom() - 15.5,
                                    ),
                                    galley,
                                    col,
                                );
                                if resp.clicked() {
                                    self.sidebar_tab = tab;
                                }
                            }
                        });
                    });

                ui.add_space(10.0);

                egui::ScrollArea::vertical().show(ui, |ui| match self.sidebar_tab {
                    SidebarTab::Thumbnails => self.ui_thumbnails(ui, ctx),
                    SidebarTab::Outline => self.ui_outline(ui),
                    SidebarTab::Layers => self.ui_layers(ui),
                    SidebarTab::Attachments => self.ui_attachments(ui),
                });
            });
        let sr = resp.response.rect;
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("sidebar_line")))
            .line_segment(
                [Pos2::new(sr.right(), sr.top()), Pos2::new(sr.right(), sr.bottom())],
                Stroke::new(1.0_f32, div),
            );
    }

    fn ui_thumbnails(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let count = self.doc.as_ref().map(|d| d.page_count()).unwrap_or(0);
        if count == 0 {
            ui.add_space(28.0);
            ui.vertical_centered(|ui| {
                ui.weak("暂无页面");
            });
            return;
        }
        let inactive_border = self.divider_color();
        for i in 0..count {
            let is_active = i == self.current_page;
            let frame_stroke = if is_active {
                Stroke::new(2.0_f32, ACCENT)
            } else {
                Stroke::new(1.0_f32, inactive_border)
            };
            ui.vertical_centered(|ui| {
                if let Some(tex) = self.get_or_render_thumb_tex(ctx, i) {
                    let size = tex.size_vec2();
                    let max_w = (ui.available_width() - 32.0).clamp(90.0, 175.0);
                    let scale = (max_w / size.x.max(1.0)).min(1.0);
                    let display = size * scale;
                    let (rect, resp) = ui.allocate_exact_size(display, Sense::click());
                    ui.painter().rect_filled(
                        rect.translate(Vec2::new(0.0, 2.0)),
                        CornerRadius::same(4),
                        Color32::from_black_alpha(if self.dark_mode { 60 } else { 18 }),
                    );
                    ui.painter().image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.painter()
                        .rect_stroke(rect, CornerRadius::same(4), frame_stroke, egui::StrokeKind::Outside);
                    if resp.clicked() {
                        self.goto_page(i);
                    }
                }
                let lbl = format!("第 {} 页", i + 1);
                ui.label(if is_active {
                    RichText::new(lbl).small().strong().color(ACCENT)
                } else {
                    RichText::new(lbl).small().weak()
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
            ui.label(RichText::new("文档大纲").small().strong());
            ui.add_space(2.0);
            for item in &outlines {
                render_outline_node(ui, item, &mut jump_to);
            }
        }
        if !bookmarks.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("书签").small().strong());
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
        ui.label(RichText::new("显示图层").small().strong());
        ui.add_space(4.0);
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
                            match std::fs::write(&save_path, bytes) {
                                Ok(()) => self.status_message = format!("已保存附件: {}", save_path.display()),
                                Err(e) => self.error_banner = Some(format!("保存附件失败: {e}")),
                            }
                        }
                    }
                }
            });
        }
    }

    fn render_dialogs(&mut self, ctx: &egui::Context) {
        // Signatures modal window
        if self.show_signatures_dialog {
            let mut open = self.show_signatures_dialog;
            egui::Window::new("电子签章与摘要校验")
                .open(&mut open)
                .resizable(true)
                .default_width(420.0)
                .default_height(360.0)
                .show(ctx, |ui| {
                    let Some(doc) = self.doc.as_ref() else {
                        ui.weak("未打开文档");
                        return;
                    };
                    if doc.signatures.is_empty() {
                        ui.weak("当前文档不含电子签章或数字签名。");
                        return;
                    }
                    let sig_count = doc.signatures.len();
                    let mut seal_preview_items: Vec<(String, Option<(String, Vec<u8>)>)> = Vec::with_capacity(sig_count);
                    for sig in &doc.signatures {
                        seal_preview_items.push((sig.id.clone(), sig.seal_image.clone()));
                    }
                    for (sig_id, seal_opt) in seal_preview_items {
                        if !self.seal_textures.contains_key(&sig_id) {
                            if let Some((ext, bytes)) = seal_opt {
                                let img_opt = if ext == "ofd" {
                                    OfdDocument::open_bytes(bytes, "seal.ofd")
                                        .ok()
                                        .and_then(|d| {
                                            if d.page_count() > 0 {
                                                d.render_page_transparent(0, 120.0, LayerVisibility::default()).ok()
                                            } else {
                                                None
                                            }
                                        })
                                        .map(|r| {
                                            ColorImage::from_rgba_unmultiplied(
                                                [r.width as usize, r.height as usize],
                                                &r.rgba,
                                            )
                                        })
                                } else {
                                    image::load_from_memory(&bytes).ok().map(|im| {
                                        let rgba = im.to_rgba8();
                                        let (w, h) = rgba.dimensions();
                                        ColorImage::from_rgba_unmultiplied(
                                            [w as usize, h as usize],
                                            rgba.as_raw(),
                                        )
                                    })
                                };
                                if let Some(ci) = img_opt {
                                    let tex = ctx.load_texture(
                                        format!("seal-preview-{sig_id}"),
                                        ci,
                                        TextureOptions::LINEAR,
                                    );
                                    self.seal_textures.insert(sig_id, tex);
                                }
                            }
                        }
                    }

                    let Some(doc) = self.doc.as_ref() else { return; };
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for sig in &doc.signatures {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(tex) = self.seal_textures.get(&sig.id) {
                                        let sz = tex.size_vec2();
                                        let scale = (64.0 / sz.x.max(sz.y).max(1.0)).min(1.0);
                                        let draw_sz = sz * scale;
                                        egui::Frame::NONE
                                            .fill(Color32::WHITE)
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(egui::Margin::same(3))
                                            .show(ui, |ui| {
                                                ui.image(egui::load::SizedTexture::new(tex.id(), draw_sz));
                                            });
                                        ui.add_space(6.0);
                                    }
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!("签章 #{}", sig.id)).strong());
                                            if sig.overall_valid {
                                                ui.label(
                                                    RichText::new("摘要校验通过")
                                                        .small()
                                                        .color(Color32::from_rgb(22, 163, 74))
                                                        .strong(),
                                                );
                                            } else {
                                                ui.label(
                                                    RichText::new("校验未通过 / 不完整")
                                                        .small()
                                                        .color(Color32::from_rgb(217, 119, 6))
                                                        .strong(),
                                                );
                                            }
                                        });
                                        if !sig.provider_name.is_empty() {
                                            ui.label(format!("提供商: {}", sig.provider_name));
                                        }
                                        if !sig.sign_date.is_empty() {
                                            ui.label(format!("签署时间: {}", sig.sign_date));
                                        }
                                        if !sig.sign_method.is_empty() {
                                            ui.label(format!("签名算法: {}", sig.sign_method));
                                        }
                                        if let Some(ref cert) = sig.cert_summary {
                                            if !cert.subject.is_empty() {
                                                ui.label(RichText::new(format!("证书主题: {}", cert.subject)).small());
                                            }
                                            if !cert.issuer.is_empty() {
                                                ui.label(RichText::new(format!("颁发机构: {}", cert.issuer)).small());
                                            }
                                            if !cert.not_before.is_empty() || !cert.not_after.is_empty() {
                                                ui.label(
                                                    RichText::new(format!("有效期: {} 至 {}", cert.not_before, cert.not_after))
                                                        .small()
                                                        .weak(),
                                                );
                                            }
                                        }
                                    });
                                });
                                ui.add_space(4.0);
                                ui.label(RichText::new(format!("引用文件 ({} 项):", sig.references.len())).small().weak());
                                for r in &sig.references {
                                    let (tag, col) = match r.status {
                                        ReferenceStatus::Valid => ("OK", Color32::from_rgb(22, 163, 74)),
                                        ReferenceStatus::Mismatch => ("不匹配", Color32::from_rgb(220, 38, 38)),
                                        ReferenceStatus::MissingFile => ("缺失", Color32::from_rgb(217, 119, 6)),
                                        ReferenceStatus::UnsupportedAlgorithm => ("不支持算法", Color32::from_rgb(107, 114, 128)),
                                    };
                                    ui.label(
                                        RichText::new(format!("  [{tag}] ({}) {}", r.algorithm, r.file_ref))
                                            .small()
                                            .color(col),
                                    );
                                }
                            });
                            ui.add_space(6.0);
                        }
                    });
                });
            self.show_signatures_dialog = open;
        }

        // Info modal window
        if self.show_info_dialog {
            let mut open = self.show_info_dialog;
            egui::Window::new("文档信息")
                .open(&mut open)
                .resizable(true)
                .default_width(380.0)
                .show(ctx, |ui| {
                    let Some(doc) = self.doc.as_ref() else {
                        ui.weak("未打开文档");
                        return;
                    };
                    let info = doc.doc_info();
                    egui::Grid::new("doc_info_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.weak("文件名");
                            ui.label(&doc.file_name);
                            ui.end_row();
                            ui.weak("总页数");
                            ui.label(format!("{} 页", doc.page_count()));
                            ui.end_row();
                            if let Ok((w, h)) = doc.page_size_mm(self.current_page) {
                                ui.weak("当前页尺寸");
                                ui.label(format!("{w:.1} × {h:.1} mm"));
                                ui.end_row();
                            }
                            if !info.title.is_empty() {
                                ui.weak("标题");
                                ui.label(&info.title);
                                ui.end_row();
                            }
                            if !info.author.is_empty() {
                                ui.weak("作者");
                                ui.label(&info.author);
                                ui.end_row();
                            }
                            if !info.creator.is_empty() {
                                ui.weak("创建工具");
                                ui.label(format!("{} {}", info.creator, info.creator_version));
                                ui.end_row();
                            }
                            if !info.creation_date.is_empty() {
                                ui.weak("创建时间");
                                ui.label(&info.creation_date);
                                ui.end_row();
                            }
                            if !info.mod_date.is_empty() {
                                ui.weak("修改时间");
                                ui.label(&info.mod_date);
                                ui.end_row();
                            }
                            ui.weak("加密状态");
                            ui.label(&doc.encryption.detail);
                            ui.end_row();
                        });

                    let warnings = doc.warnings();
                    if !warnings.is_empty() {
                        ui.separator();
                        ui.label(
                            RichText::new(format!("解析警告 ({}):", warnings.len()))
                                .small()
                                .color(Color32::from_rgb(217, 119, 6)),
                        );
                        egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                            for w in warnings {
                                ui.label(RichText::new(format!("• [{}] {}", w.code, w.message)).small());
                            }
                        });
                    }
                });
            self.show_info_dialog = open;
        }

        // Password decryption modal window for encrypted OFD documents
        if let Some(enc_path) = self.pending_encrypted_path.clone() {
            let mut keep_open = true;
            let mut cancelled = false;
            let mut submit = false;
            let file_label = enc_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "document.ofd".to_string());

            egui::Window::new("输入加密文档口令")
                .open(&mut keep_open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(360.0)
                .show(ctx, |ui| {
                    ui.label(RichText::new(format!("文件「{file_label}」已使用 SM4 加密，请输入口令解密：")).small());
                    ui.add_space(8.0);
                    egui::Grid::new("decrypt_form_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("用户名 (可选)");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.decrypt_user_input)
                                    .hint_text("留空自动匹配")
                                    .desired_width(210.0),
                            );
                            ui.end_row();
                            ui.label("打开口令");
                            let pw = ui.add(
                                egui::TextEdit::singleline(&mut self.decrypt_password_input)
                                    .password(true)
                                    .hint_text("请输入口令...")
                                    .desired_width(210.0),
                            );
                            if pw.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                submit = true;
                            }
                            ui.end_row();
                        });

                    if let Some(ref err) = self.decrypt_error {
                        ui.add_space(6.0);
                        ui.colored_label(Color32::from_rgb(220, 38, 38), err);
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let ok_btn = egui::Button::new(RichText::new("解密并打开").color(Color32::WHITE))
                                .fill(ACCENT)
                                .corner_radius(CornerRadius::same(6));
                            if ui.add(ok_btn).clicked() {
                                submit = true;
                            }
                            if ui.button("取消").clicked() {
                                cancelled = true;
                            }
                        });
                    });
                });

            if !keep_open || cancelled {
                self.pending_encrypted_path = None;
                self.decrypt_password_input.clear();
                self.decrypt_error = None;
            } else if submit {
                self.try_decrypt_pending();
            }
        }
    }

    fn render_viewport(&mut self, ctx: &egui::Context) {
        let bg = self.canvas_bg();
        let chip_bg = if self.dark_mode {
            Color32::from_rgb(24, 24, 27)
        } else {
            Color32::WHITE
        };
        let div = self.divider_color();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(bg))
            .show(ctx, |ui| {
                if let Some(err) = self.error_banner.clone() {
                    egui::Frame::NONE
                        .fill(if self.dark_mode {
                            Color32::from_rgb(69, 10, 10)
                        } else {
                            Color32::from_rgb(254, 226, 226)
                        })
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(
                                    if self.dark_mode {
                                        Color32::from_rgb(254, 202, 202)
                                    } else {
                                        Color32::from_rgb(153, 27, 27)
                                    },
                                    err,
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icon_button(ui, Icon::Close, false, true, "关闭提示").clicked() {
                                        self.error_banner = None;
                                    }
                                });
                            });
                        });
                }

                let Some(page_count) = self.doc.as_ref().map(|d| d.page_count()) else {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            let top_pad = (ui.available_height() * 0.22).max(28.0);
                            ui.add_space(top_pad);
                            if let Some(ref logo) = self.logo_texture {
                                ui.image(egui::load::SizedTexture::new(logo.id(), Vec2::splat(72.0)));
                                ui.add_space(14.0);
                            }
                            ui.label(RichText::new("OFDRW-Viewer").size(22.0).strong());
                            ui.add_space(6.0);
                            ui.label(RichText::new("原生 OFD 版式文档阅读器 · 支持另存为 PDF 与签章校验").weak());
                            ui.add_space(20.0);
                            let btn = egui::Button::new(
                                RichText::new("打开 OFD 文件").size(13.5).color(Color32::WHITE),
                            )
                            .fill(ACCENT)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(160.0, 38.0));
                            if ui.add(btn).clicked() {
                                self.open_file_dialog();
                            }
                            ui.add_space(14.0);
                            ui.label(RichText::new("或直接拖拽 .ofd 文件至此窗口").small().weak());
                            ui.add_space(20.0);
                            // Subtle keyboard shortcut hint pills
                            ui.horizontal(|ui| {
                                let total_w = 276.0;
                                let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
                                ui.add_space(pad);
                                for (key, desc) in [("Ctrl+O", "打开"), ("Ctrl+S", "导出PDF"), ("Ctrl+F", "查找")] {
                                    egui::Frame::NONE
                                        .fill(chip_bg)
                                        .stroke(Stroke::new(1.0_f32, div))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(8, 4))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                ui.label(RichText::new(key).small().strong());
                                                ui.label(RichText::new(desc).small().weak());
                                            });
                                        });
                                }
                            });
                        });
                    });
                    return;
                };

                let base_dpi = 96.0 * self.zoom;
                let render_dpi = base_dpi.clamp(48.0, 288.0);

                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(18.0);
                        match self.view_mode {
                            ViewMode::Single => {
                                self.draw_page_card(ui, ctx, self.current_page, base_dpi, render_dpi);
                            }
                            ViewMode::Continuous => {
                                for i in 0..page_count {
                                    self.draw_page_card(ui, ctx, i, base_dpi, render_dpi);
                                    ui.add_space(16.0);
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

        // Soft layered flat elevation shadow
        ui.painter().rect_filled(
            rect.expand2(Vec2::new(4.0, 4.0)).translate(Vec2::new(0.0, 3.0)),
            CornerRadius::same(4),
            Color32::from_black_alpha(if self.dark_mode { 55 } else { 10 }),
        );
        ui.painter().rect_filled(
            rect.expand2(Vec2::new(1.0, 1.0)).translate(Vec2::new(0.0, 1.0)),
            CornerRadius::same(2),
            Color32::from_black_alpha(if self.dark_mode { 70 } else { 16 }),
        );
        ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::WHITE);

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
                    Color32::from_rgba_unmultiplied(245, 158, 11, 115)
                } else {
                    Color32::from_rgba_unmultiplied(253, 224, 71, 85)
                };
                ui.painter().rect_filled(hrect, CornerRadius::same(2), fill);
            }
        }
    }

    fn render_statusbar(&mut self, ctx: &egui::Context) {
        let div = self.divider_color();
        let resp = egui::TopBottomPanel::bottom("statusbar")
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.status_message).small().weak());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(doc) = self.doc.as_ref() {
                            if let Ok((w, h)) = doc.page_size_mm(self.current_page) {
                                ui.label(RichText::new(format!("{w:.1} × {h:.1} mm")).small().weak());
                            }
                        }
                    });
                });
            });
        let br = resp.response.rect;
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("statusbar_line")))
            .line_segment(
                [Pos2::new(br.left(), br.top()), Pos2::new(br.right(), br.top())],
                Stroke::new(1.0_f32, div),
            );
    }
}

impl eframe::App for OfdViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);
        self.handle_shortcuts(ctx);
        self.render_toolbar(ctx);
        self.render_findbar(ctx);
        self.render_sidebar(ctx);
        self.render_statusbar(ctx);
        self.render_viewport(ctx);
        self.render_dialogs(ctx);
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

fn load_window_icon() -> Option<IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture("app_logo", color_img, TextureOptions::LINEAR))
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
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("OFDRW-Viewer — OFD 阅读器")
        .with_inner_size([1020.0, 640.0])
        .with_min_inner_size([680.0, 460.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "ofdrw-viewer",
        options,
        Box::new(move |cc| Ok(Box::new(OfdViewerApp::new(cc, initial_file)))),
    )
}
