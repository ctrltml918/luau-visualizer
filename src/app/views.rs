use super::common::{byte_range_to_char_range, char_index_to_byte_offset};
use super::*;

impl AnalyzerApp {
    pub(super) fn draw_toolbar(&mut self, ctx: &egui::Context) {
        let show_hints = ctx.screen_rect().width() >= 720.0;
        let mut settings_clicked = false;
        let mut settings_rect = Rect::NOTHING;

        egui::TopBottomPanel::top("toolbar")
            .exact_height(28.0)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let inner = Rect::from_min_size(
                    Pos2::new(rect.left() + 8.0, rect.top()),
                    Vec2::new((rect.width() - 16.0).max(0.0), rect.height()),
                );
                let mut row = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                row.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);

                if text_button(&mut row, "paste")
                    .on_hover_text("paste luau source from the clipboard")
                    .clicked()
                {
                    self.paste();
                }
                if text_button(&mut row, "open")
                    .on_hover_text("open a .luau or .lua file")
                    .clicked()
                {
                    self.open_file();
                }
                if text_button(&mut row, "folder")
                    .on_hover_text("open a project folder for require resolution")
                    .clicked()
                {
                    self.open_project_folder();
                }
                if text_button_hint(&mut row, "analyze", show_hints.then_some("ctrl+enter"))
                    .on_hover_text("analyze now (Ctrl+Enter)")
                    .clicked()
                {
                    self.schedule_analyze(true);
                }
                if toggle_button(&mut row, "auto", self.auto_analyze)
                    .on_hover_text("re-analyze automatically while typing")
                    .clicked()
                {
                    self.auto_analyze = !self.auto_analyze;
                }

                row.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let resp =
                        toggle_button(ui, "settings", self.settings_open).on_hover_text("settings");
                    settings_rect = resp.rect;
                    if resp.clicked() {
                        settings_clicked = true;
                    }
                });
            });

        self.settings_rect = settings_rect;
        if settings_clicked {
            self.settings_open = !self.settings_open;
            self.settings_just_toggled = true;
        }
    }

    pub(super) fn draw_status_bar(&mut self, ctx: &egui::Context, is_wide: bool) {
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(24.0)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let painter = ui.painter().clone();
                let font = font_mono(11.0);
                let y = full.center().y + 0.5;
                let busy = self.analyzing || self.pending_analyze_at.is_some();
                let diags = self.combined_diagnostics();
                let errors = diags
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .count();
                let warnings = diags
                    .iter()
                    .filter(|d| d.severity == Severity::Warning)
                    .count();

                let (parse_text, parse_color) = if busy {
                    ("analyzing…".to_owned(), WARNING)
                } else {
                    match &self.result {
                        None => ("awaiting analysis".to_owned(), DIM),
                        Some(r) => {
                            let parse_err = r.diagnostics.iter().any(|d| {
                                d.source == DiagnosticSource::Parser
                                    && d.severity == Severity::Error
                            });
                            if parse_err {
                                ("parse error".to_owned(), ERROR)
                            } else {
                                ("parsed ok".to_owned(), TEXT)
                            }
                        }
                    }
                };
                let err_text = if is_wide {
                    format!("errors {errors}")
                } else {
                    format!("err {errors}")
                };
                let warn_text = if is_wide {
                    format!("warnings {warnings}")
                } else {
                    format!("warn {warnings}")
                };
                let err_color = if errors > 0 { ERROR } else { DIM };
                let warn_color = if warnings > 0 { WARNING } else { DIM };

                let globals = self
                    .result
                    .as_ref()
                    .map(|r| r.roblox_globals_used.as_slice())
                    .unwrap_or(&[]);
                let ctx_text = if globals.is_empty() {
                    if is_wide {
                        "roblox context: none".to_owned()
                    } else {
                        "luau".to_owned()
                    }
                } else {
                    let prefix = if is_wide { "roblox context: " } else { "rbx: " };
                    if globals.len() <= 2 {
                        format!("{prefix}{}", globals.join(", "))
                    } else {
                        format!("{prefix}{} +{}", globals[0], globals.len() - 1)
                    }
                };

                let view_tab = if is_wide || self.active_tab == ViewTab::Code {
                    self.wide_right_tab
                } else {
                    self.active_tab
                };
                let (node_text, zoom) = match view_tab {
                    ViewTab::Map => {
                        let n = self.result.as_ref().map(|r| r.map.nodes.len()).unwrap_or(0);
                        (format!("nodes {n}"), self.map_camera.zoom)
                    }
                    _ => {
                        let n = self
                            .result
                            .as_ref()
                            .and_then(|r| {
                                r.functions
                                    .iter()
                                    .find(|f| f.function_id == self.selected_function)
                            })
                            .map(|cfg| {
                                cfg.nodes
                                    .iter()
                                    .filter(|node| !self.cfg_hidden_nodes.contains(&node.id))
                                    .count()
                            })
                            .unwrap_or(0);
                        (format!("nodes {n}"), self.flow_camera.zoom)
                    }
                };
                let zoom_text = format!("zoom {:.0}%", zoom * 100.0);

                let measure = |text: &str| -> f32 {
                    if text.is_empty() {
                        return 0.0;
                    }
                    painter
                        .layout_no_wrap(text.to_owned(), font.clone(), DIM)
                        .size()
                        .x
                };
                let right_w = measure(&zoom_text);
                let right_x = full.right() - 8.0 - right_w;
                painter.text(
                    Pos2::new(right_x, y),
                    Align2::LEFT_CENTER,
                    &zoom_text,
                    font.clone(),
                    DIM,
                );

                let sep = " · ";
                let sep_w = measure(sep);
                let fixed_w = measure(&parse_text)
                    + measure(&err_text)
                    + measure(&warn_text)
                    + measure(&node_text)
                    + sep_w * 4.0;
                let left_x = full.left() + 8.0;
                let ctx_avail = (right_x - 16.0 - left_x - fixed_w).max(0.0);
                let ctx_shown = ellipsize_to_width(&painter, &ctx_text, &font, ctx_avail);

                let parts: [(&str, Color32); 9] = [
                    (&parse_text, parse_color),
                    (sep, BORDER),
                    (&err_text, err_color),
                    (sep, BORDER),
                    (&warn_text, warn_color),
                    (sep, BORDER),
                    (&ctx_shown, DIM),
                    (sep, BORDER),
                    (&node_text, DIM),
                ];
                let mut x = left_x;
                for (text, color) in parts {
                    if text.is_empty() {
                        continue;
                    }
                    painter.text(
                        Pos2::new(x, y),
                        Align2::LEFT_CENTER,
                        text,
                        font.clone(),
                        color,
                    );
                    x += measure(text);
                }

                let resp = ui.interact(full, ui.id().with("status_bar_hover"), Sense::hover());
                resp.on_hover_text(&self.status);
            });
    }

    pub(super) fn draw_settings_menu(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            self.settings_just_toggled = false;
            return;
        }

        let lines = self.source.split('\n').count().max(1);
        let (stmts, fns) = match &self.result {
            Some(r) => (r.statement_count, r.functions.len().saturating_sub(1)),
            None => (0, 0),
        };
        let menu_w = 328.0_f32;
        let pos = Pos2::new(
            (self.settings_rect.right() - menu_w).max(8.0),
            self.settings_rect.bottom() + 8.0,
        );
        let max_h = (ctx.screen_rect().bottom() - pos.y - 8.0).max(160.0);
        let typecheck_found = self.luau_analyze_bin.is_some();
        let external_count = self.external_diagnostics.len();

        let area = egui::Area::new(egui::Id::new("settings_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .default_size(Vec2::new(menu_w, max_h))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(RAISED)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(0))
                    .shadow(egui::epaint::Shadow::NONE)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(menu_w - 16.0);
                        ScrollArea::vertical()
                            .id_salt("settings_menu_scroll")
                            .max_height(max_h - 16.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.set_width(menu_w - 16.0 - 8.0);
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

                                ui.label(
                                    RichText::new("settings")
                                        .font(font_bold(FONT_SIZE))
                                        .color(TEXT),
                                );
                                ui.separator();

                                let section = |ui: &mut Ui, text: &str| {
                                    ui.label(
                                        RichText::new(text)
                                            .font(font_bold(11.0))
                                            .color(DIM),
                                    );
                                };

                                section(ui, "session");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                    if text_button_hint(ui, "save", Some("ctrl+s"))
                                        .on_hover_text("save changes back to the current file")
                                        .clicked()
                                    {
                                        self.save_file();
                                    }
                                    if text_button(ui, "save session")
                                        .on_hover_text(
                                            "store the current source and preferences locally",
                                        )
                                        .clicked()
                                    {
                                        self.save_local_session();
                                    }
                                    if text_button(ui, "clear saved")
                                        .on_hover_text("forget the saved local session")
                                        .clicked()
                                    {
                                        self.clear_local_session();
                                    }
                                });

                                section(ui, "format");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                    if text_button_hint(ui, "beautify now", Some("ctrl+shift+f"))
                                        .on_hover_text(
                                            "format source and insert --// section headers (Ctrl+Shift+F)",
                                        )
                                        .clicked()
                                    {
                                        self.beautify_now();
                                    }
                                    if toggle_button(ui, "auto format", self.auto_format)
                                        .on_hover_text(
                                            "beautify files when opened and snippets when pasted",
                                        )
                                        .clicked()
                                    {
                                        self.auto_format = !self.auto_format;
                                    }
                                });

                                section(ui, "typecheck");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                    if text_button(ui, "run typecheck")
                                        .on_hover_text(
                                            "run the official luau-analyze type and lint check",
                                        )
                                        .clicked()
                                    {
                                        self.run_external_typecheck();
                                    }
                                    if external_count > 0 {
                                        ui.label(
                                            RichText::new(format!("+{external_count} diagnostics"))
                                                .font(font_mono(11.0))
                                                .color(DIM),
                                        );
                                    }
                                });
                                ui.label(
                                    RichText::new(if typecheck_found {
                                        "luau-analyze cli detected on path"
                                    } else {
                                        "luau-analyze cli not found on path (optional)"
                                    })
                                    .font(font_regular(11.0))
                                    .color(DIM),
                                );

                                section(ui, "project");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                    if text_button(ui, "open folder…")
                                        .on_hover_text("open a project folder for require resolution")
                                        .clicked()
                                    {
                                        self.open_project_folder();
                                    }
                                    if self.project.is_some()
                                        && toggle_button(ui, "explorer", self.show_project_tree)
                                            .on_hover_text("toggle the project file explorer")
                                            .clicked()
                                    {
                                        self.show_project_tree = !self.show_project_tree;
                                    }
                                });

                                section(ui, "window & editor");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                    if toggle_button(ui, "always on top", self.always_on_top)
                                        .on_hover_text("keep this window above Roblox Studio")
                                        .clicked()
                                    {
                                        self.always_on_top = !self.always_on_top;
                                        let level = if self.always_on_top {
                                            WindowLevel::AlwaysOnTop
                                        } else {
                                            WindowLevel::Normal
                                        };
                                        ui.ctx()
                                            .send_viewport_cmd(ViewportCommand::WindowLevel(level));
                                    }
                                    if toggle_button(ui, "auto", self.auto_analyze)
                                        .on_hover_text("re-analyze automatically while typing")
                                        .clicked()
                                    {
                                        self.auto_analyze = !self.auto_analyze;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        RichText::new("code font size")
                                            .font(font_regular(11.0))
                                            .color(DIM),
                                    );
                                    ui.spacing_mut().slider_width = 112.0;
                                    ui.add(
                                        egui::Slider::new(&mut self.code_font_size, 11.0..=20.0)
                                            .show_value(true)
                                            .fixed_decimals(0),
                                    );
                                });

                                section(ui, "updates");
                                let update_state = self.update_state.clone();
                                let update_busy = matches!(
                                    update_state,
                                    UpdateStatus::Checking | UpdateStatus::Downloading(_)
                                );
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                    let check_label = if matches!(
                                        update_state,
                                        UpdateStatus::Checking
                                    ) {
                                        "checking…"
                                    } else {
                                        "check for updates"
                                    };
                                    let check_clicked = ui
                                        .add_enabled_ui(!update_busy, |ui| {
                                            text_button(ui, check_label)
                                        })
                                        .inner
                                        .on_hover_text(
                                            "check GitHub Releases for a newer version",
                                        )
                                        .clicked();
                                    if check_clicked {
                                        self.begin_update_check();
                                    }
                                    ui.label(
                                        RichText::new(format!("v{}", updater::CURRENT_VERSION))
                                            .font(font_mono(11.0))
                                            .color(DIM),
                                    );
                                });
                                match &update_state {
                                    UpdateStatus::Available(info) => {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                            if text_button(ui, "download update")
                                                .on_hover_text(
                                                    "download the installer to a temp folder",
                                                )
                                                .clicked()
                                            {
                                                self.begin_update_download(info.clone());
                                            }
                                            if text_button(ui, "release notes").clicked() {
                                                let _ = updater::open_url(&info.html_url);
                                            }
                                        });
                                    }
                                    UpdateStatus::Ready(info, installer) => {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
                                            if text_button(ui, "install & restart")
                                                .on_hover_text(
                                                    "run the installer silently and close this app",
                                                )
                                                .clicked()
                                            {
                                                let installer = installer.clone();
                                                self.install_ready_update(ui.ctx(), installer);
                                            }
                                            if text_button(ui, "release notes").clicked() {
                                                let _ = updater::open_url(&info.html_url);
                                            }
                                        });
                                    }
                                    _ => {}
                                }
                                let (update_line, update_color) = match &update_state {
                                    UpdateStatus::Idle => (
                                        "updates have not been checked yet".to_owned(),
                                        DIM,
                                    ),
                                    UpdateStatus::Checking => (
                                        "checking github releases…".to_owned(),
                                        DIM,
                                    ),
                                    UpdateStatus::UpToDate => (
                                        format!(
                                            "you are on the latest version (v{})",
                                            updater::CURRENT_VERSION
                                        ),
                                        TEXT,
                                    ),
                                    UpdateStatus::Available(info) => (
                                        format!(
                                            "version v{} is available ({})",
                                            info.version,
                                            info.asset_name
                                                .as_deref()
                                                .unwrap_or("no installer asset in release")
                                        ),
                                        TEXT,
                                    ),
                                    UpdateStatus::Downloading(info) => (
                                        format!("downloading v{} installer…", info.version),
                                        WARNING,
                                    ),
                                    UpdateStatus::Ready(info, installer) => (
                                        format!(
                                            "v{} downloaded: {}",
                                            info.version,
                                            installer
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("installer.exe")
                                        ),
                                        TEXT,
                                    ),
                                    UpdateStatus::Failed(err) => {
                                        (format!("update check failed: {err}"), ERROR)
                                    }
                                };
                                ui.label(
                                    RichText::new(update_line)
                                        .font(font_regular(11.0))
                                        .color(update_color),
                                );
                                if toggle_button(ui, "check on startup", self.auto_update)
                                    .on_hover_text("check GitHub Releases when the app starts")
                                    .clicked()
                                {
                                    self.auto_update = !self.auto_update;
                                }

                                ui.separator();
                                ui.label(
                                    RichText::new(format!(
                                        "{lines} lines · {fns} functions · {stmts} statements"
                                    ))
                                    .font(font_mono(11.0))
                                    .color(DIM),
                                );
                                ui.label(
                                    RichText::new(
                                        "ctrl+enter analyze · ctrl+s save · ctrl+shift+f beautify · f fit · esc clear",
                                    )
                                    .font(font_mono(11.0))
                                    .color(DIM),
                                );
                            });
                    });
            });

        if !self.settings_just_toggled {
            let menu_rect = area.response.rect;
            let escape = ctx.input(|i| i.key_pressed(Key::Escape));
            let clicked_outside = ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !menu_rect.contains(p) && !self.settings_rect.contains(p))
            });
            if escape || clicked_outside {
                self.settings_open = false;
            }
        }
        self.settings_just_toggled = false;
    }

    pub(super) fn draw_project_tree(&mut self, ctx: &egui::Context, is_wide: bool) {
        let Some(proj) = self.project.clone() else {
            return;
        };
        let mut open_req: Option<PathBuf> = None;
        let mut close_req = false;

        egui::SidePanel::left("project_tree_panel")
            .resizable(true)
            .default_width(if is_wide { 216.0 } else { 176.0 })
            .min_width(152.0)
            .max_width(336.0)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let (hrect, _) =
                    ui.allocate_exact_size(Vec2::new(full.width(), 32.0), Sense::hover());
                let painter = ui.painter().clone();
                let title_font = font_bold(FONT_SIZE);
                painter.text(
                    Pos2::new(hrect.left() + 8.0, hrect.center().y + 0.5),
                    Align2::LEFT_CENTER,
                    "explorer",
                    title_font.clone(),
                    TEXT,
                );
                let title_w = painter
                    .layout_no_wrap("explorer".to_owned(), title_font, TEXT)
                    .size()
                    .x;
                painter.text(
                    Pos2::new(hrect.left() + 8.0 + title_w + 8.0, hrect.center().y + 0.5),
                    Align2::LEFT_CENTER,
                    proj.files.len().to_string(),
                    font_mono(11.0),
                    DIM,
                );
                let close_rect = Rect::from_min_max(
                    Pos2::new((hrect.right() - 8.0 - 80.0).max(hrect.left()), hrect.top()),
                    Pos2::new(hrect.right() - 8.0, hrect.bottom()),
                );
                let mut close_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(close_rect)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if text_button(&mut close_ui, "close")
                    .on_hover_text("close explorer")
                    .clicked()
                {
                    close_req = true;
                }
                rule_h(&painter, hrect.left(), hrect.right(), hrect.bottom() - 0.5);

                let body = Rect::from_min_max(
                    Pos2::new(hrect.left(), hrect.bottom()),
                    Pos2::new(full.right(), full.bottom()),
                );
                if body.height() <= 16.0 {
                    return;
                }
                let content = body.shrink(8.0);
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(content)
                        .layout(Layout::top_down(Align::Min)),
                );
                child.set_clip_rect(body);
                let root_name = proj
                    .root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("project")
                    .to_owned();
                let painter = child.painter().clone();
                let shown_root = ellipsize_to_width(
                    &painter,
                    &root_name,
                    &font_regular(11.0),
                    child.available_width(),
                );
                child
                    .label(
                        RichText::new(shown_root)
                            .font(font_regular(11.0))
                            .color(DIM),
                    )
                    .on_hover_text(proj.root.display().to_string());
                child.add_space(8.0);
                ScrollArea::vertical()
                    .id_salt("project_tree_scroll")
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        if proj.files.is_empty() {
                            ui.label(
                                RichText::new("no .luau or .lua files found")
                                    .font(font_regular(11.0))
                                    .color(DIM),
                            );
                        }
                        for file in &proj.files {
                            let label = ellipsize(&proj.relative_label(file), 40);
                            let selected = self.path.as_ref() == Some(file);
                            if list_row(ui, &label, selected)
                                .on_hover_text(file.display().to_string())
                                .clicked()
                            {
                                open_req = Some(file.clone());
                            }
                        }
                    });
            });

        if close_req {
            self.show_project_tree = false;
        }
        if let Some(path) = open_req {
            self.open_path(path);
        }
    }

    pub(super) fn draw_source_pane(&mut self, ui: &mut Ui) {
        let full = ui.available_rect_before_wrap();
        if full.width() < 80.0 || full.height() < 80.0 {
            return;
        }
        let (title_rect, _) = ui.allocate_exact_size(Vec2::new(full.width(), 32.0), Sense::hover());
        let painter = ui.painter().clone();
        let file_name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_owned())
            .unwrap_or_else(|| "scratch.luau".to_owned());
        let title_font = font_bold(FONT_SIZE);
        let shown_title =
            ellipsize_to_width(&painter, &file_name, &title_font, title_rect.width() - 16.0);
        painter.text(
            Pos2::new(title_rect.left() + 8.0, title_rect.center().y + 0.5),
            Align2::LEFT_CENTER,
            shown_title,
            title_font,
            TEXT,
        );
        rule_h(
            &painter,
            title_rect.left(),
            title_rect.right(),
            title_rect.bottom() - 0.5,
        );

        let body = Rect::from_min_max(Pos2::new(full.left(), title_rect.bottom()), full.max);
        if body.height() < 48.0 || body.width() < 80.0 {
            return;
        }
        let content = body.shrink(8.0);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(content)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(body);

        let line_count = self.source.split('\n').count().max(1);
        let digits = line_count.to_string().len();
        let gutter_text = (1..=line_count)
            .map(|n| format!("{n:>digits$}"))
            .collect::<Vec<_>>()
            .join("\n");
        let font_size = self.code_font_size;

        ScrollArea::both()
            .id_salt("source_editor_scroll")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(&gutter_text)
                                .font(font_mono(font_size))
                                .color(DIM),
                        )
                        .selectable(false),
                    );
                    ui.add_space(8.0);

                    let mut layouter = |ui: &egui::Ui, buffer: &str, _wrap_width: f32| {
                        let job = highlight_luau(buffer, font_size);
                        ui.fonts(|fonts| fonts.layout_job(job))
                    };
                    let mut output = egui::TextEdit::multiline(&mut self.source)
                        .id(egui::Id::new("luau_source_editor"))
                        .font(font_mono(font_size))
                        .text_color(TEXT)
                        .desired_width(f32::INFINITY)
                        .desired_rows(line_count.max(1))
                        .lock_focus(true)
                        .frame(false)
                        .margin(Margin::ZERO)
                        .layouter(&mut layouter)
                        .show(ui);

                    if let Some(span) = self.pending_selection.take() {
                        let chars = byte_range_to_char_range(&self.source, &span);
                        output.state.cursor.set_char_range(Some(CCursorRange::two(
                            CCursor::new(chars.start),
                            CCursor::new(chars.end),
                        )));
                        output.response.request_focus();
                        output.state.store(ui.ctx(), output.response.id);
                    } else if output.response.clicked() {
                        if let Some(cursor) = output.state.cursor.char_range() {
                            let byte =
                                char_index_to_byte_offset(&self.source, cursor.primary.index);
                            if let Some(res) = &self.result {
                                if let Some(cfg) = res
                                    .functions
                                    .iter()
                                    .find(|f| f.function_id == self.selected_function)
                                {
                                    if let Some(nid) = find_cfg_node_at_byte(cfg, byte) {
                                        self.selected_cfg_node = Some((cfg.function_id, nid));
                                    }
                                }
                            }
                        }
                    }

                    if output.response.changed() {
                        self.schedule_analyze(false);
                    }
                });
            });
    }

    fn draw_strip_tabs(
        &mut self,
        ui: &mut Ui,
        title_rect: Rect,
        show_workspace_tabs: bool,
        is_narrow: bool,
    ) {
        let painter = ui.painter().clone();
        let scope_name = self
            .result
            .as_ref()
            .and_then(|r| {
                r.functions
                    .iter()
                    .find(|f| f.function_id == self.selected_function)
                    .map(|f| f.name.clone())
            })
            .unwrap_or_else(|| "<script>".to_owned());
        let tab = if show_workspace_tabs {
            self.wide_right_tab
        } else {
            self.active_tab
        };
        let title = if is_narrow {
            file_or_scratch_title(self)
        } else {
            let kind = if tab == ViewTab::Map { "map" } else { "flow" };
            format!("{kind}: {scope_name}")
        };
        let title_font = font_bold(FONT_SIZE);
        let tabs_reserve = if show_workspace_tabs {
            tab_button_width(&painter, "flow", self.wide_right_tab == ViewTab::Flow)
                + tab_button_width(&painter, "map", self.wide_right_tab == ViewTab::Map)
                + 16.0
        } else {
            0.0
        };
        let avail = (title_rect.width() - 16.0 - tabs_reserve).max(0.0);
        let shown = ellipsize_to_width(&painter, &title, &title_font, avail);
        painter.text(
            Pos2::new(title_rect.left() + 8.0, title_rect.center().y + 0.5),
            Align2::LEFT_CENTER,
            shown,
            title_font,
            TEXT,
        );
        rule_h(
            &painter,
            title_rect.left(),
            title_rect.right(),
            title_rect.bottom() - 0.5,
        );

        if show_workspace_tabs {
            let total = tab_button_width(&painter, "flow", false)
                + tab_button_width(&painter, "map", false)
                + 24.0;
            let area = Rect::from_min_max(
                Pos2::new(
                    (title_rect.right() - 8.0 - total).max(title_rect.left()),
                    title_rect.top(),
                ),
                Pos2::new(title_rect.right() - 8.0, title_rect.bottom()),
            );
            let mut tui = ui.new_child(
                UiBuilder::new()
                    .max_rect(area)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            tui.spacing_mut().item_spacing.x = 0.0;
            let map_resp = tab_button(&mut tui, "map", self.wide_right_tab == ViewTab::Map);
            let flow_resp = tab_button(&mut tui, "flow", self.wide_right_tab == ViewTab::Flow);
            if map_resp.clicked() {
                self.wide_right_tab = ViewTab::Map;
            }
            if flow_resp.clicked() {
                self.wide_right_tab = ViewTab::Flow;
            }
        }
    }

    pub(super) fn draw_workspace_panel(&mut self, ui: &mut Ui, show_tabs: bool) {
        let full = ui.available_rect_before_wrap();
        if full.width() < 120.0 || full.height() < 120.0 {
            return;
        }
        let (title_rect, _) = ui.allocate_exact_size(Vec2::new(full.width(), 32.0), Sense::hover());
        self.draw_strip_tabs(ui, title_rect, show_tabs, false);

        let body = Rect::from_min_max(Pos2::new(full.left(), title_rect.bottom()), full.max);
        if body.width() < 120.0 || body.height() < 96.0 {
            return;
        }
        let content = body.shrink(8.0);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(content)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(body);
        let tab = if show_tabs {
            self.wide_right_tab
        } else {
            self.active_tab
        };
        match tab {
            ViewTab::Map => self.draw_map_content(&mut child),
            _ => self.draw_flow_content(&mut child),
        }
    }

    pub(super) fn draw_narrow_shell(&mut self, ui: &mut Ui) {
        let full = ui.available_rect_before_wrap();
        if full.width() < 80.0 || full.height() < 80.0 {
            return;
        }
        let (strip, _) = ui.allocate_exact_size(Vec2::new(full.width(), 32.0), Sense::hover());
        let painter = ui.painter().clone();
        rule_h(&painter, strip.left(), strip.right(), strip.bottom() - 0.5);
        let tabs_rect = strip.shrink2(Vec2::new(8.0, 0.0));
        let mut tabs_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(tabs_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        tabs_ui.spacing_mut().item_spacing.x = 0.0;
        for (tab, label) in [
            (ViewTab::Code, "code"),
            (ViewTab::Flow, "flow"),
            (ViewTab::Map, "map"),
        ] {
            if tab_button(&mut tabs_ui, label, self.active_tab == tab).clicked() {
                self.active_tab = tab;
                if matches!(tab, ViewTab::Flow | ViewTab::Map) {
                    self.wide_right_tab = tab;
                }
            }
        }

        let body = Rect::from_min_max(Pos2::new(full.left(), strip.bottom()), full.max);
        if body.width() < 80.0 || body.height() < 60.0 {
            return;
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(body);
        match self.active_tab {
            ViewTab::Code => self.draw_source_pane(&mut child),
            ViewTab::Flow | ViewTab::Map => self.draw_workspace_panel(&mut child, false),
        }
    }
}

fn file_or_scratch_title(app: &AnalyzerApp) -> String {
    app.path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|s| s.to_owned())
        .unwrap_or_else(|| "scratch.luau".to_owned())
}

fn tab_button_width(painter: &egui::Painter, label: &str, active: bool) -> f32 {
    let shown = if active {
        format!("[{label}]")
    } else {
        label.to_owned()
    };
    painter
        .layout_no_wrap(shown, font_regular(FONT_SIZE), TEXT)
        .size()
        .x
        + 16.0
}
