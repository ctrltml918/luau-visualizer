use super::*;

impl AnalyzerApp {
    pub(super) fn draw_diagnostics_drawer(&mut self, ctx: &egui::Context, is_wide: bool) {
        let all_diags = self.combined_diagnostics();
        let errors = all_diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let warnings = all_diags
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count();
        let infos = all_diags
            .iter()
            .filter(|d| d.severity == Severity::Info)
            .count();
        let open = self.diagnostics_open;
        let result_snapshot = self.result.clone();
        let internal_count = self
            .result
            .as_ref()
            .map(|r| r.diagnostics.len())
            .unwrap_or(0);
        let fixable_count = self
            .quick_fixes
            .iter()
            .filter(|group| !group.is_empty())
            .count();
        let mut pending_fix: Option<Vec<TextEdit>> = None;
        let mut pending_fix_all = false;

        let mut panel = egui::TopBottomPanel::bottom("diagnostics");
        if open {
            panel = panel
                .resizable(true)
                .default_height(164.0)
                .min_height(96.0)
                .max_height(440.0);
        } else {
            panel = panel.resizable(false).exact_height(28.0);
        }

        panel
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                ui.set_min_height(ui.available_height());
                let full = ui.max_rect();
                let inner = if open {
                    Rect::from_min_max(
                        Pos2::new(full.left() + 8.0, full.top() + 4.0),
                        Pos2::new(full.right() - 8.0, full.bottom() - 8.0),
                    )
                } else {
                    Rect::from_min_max(
                        Pos2::new(full.left() + 8.0, full.top() + 2.0),
                        Pos2::new(full.right() - 8.0, full.bottom() - 2.0),
                    )
                };
                if inner.width() < 40.0 || inner.height() < 16.0 {
                    return;
                }
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::top_down(Align::Min)),
                );
                child.set_clip_rect(full);
                child.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                let ui = &mut child;

                // Row 1: panel title + walkthrough entry / controls.
                let (row1, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());

                let mut left_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(row1)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                left_ui.spacing_mut().item_spacing.x = 0.0;
                if panel_title_button(&mut left_ui, "diagnostics").clicked() {
                    self.diagnostics_open = !self.diagnostics_open;
                }
                if !open {
                    let summary = if result_snapshot.is_none() {
                        "analyzing…".to_owned()
                    } else if errors > 0 || warnings > 0 || infos > 0 {
                        format!("errors {errors} · warnings {warnings}")
                    } else {
                        "all clear".to_owned()
                    };
                    left_ui.add_space(8.0);
                    left_ui.label(
                        RichText::new(ellipsize(&summary, 48))
                            .font(font_mono(11.0))
                            .color(DIM),
                    );
                }

                let mut right_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(row1)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                right_ui.spacing_mut().item_spacing.x = 0.0;
                if self.walkthrough.active {
                    if is_wide {
                        if let Some(res) = result_snapshot.as_ref() {
                            self.walkthrough_controls_rtl(&mut right_ui, res);
                        }
                    } else if !open {
                        right_ui.label(
                            RichText::new("walkthrough")
                                .font(font_mono(11.0))
                                .color(DIM),
                        );
                    }
                } else if text_button(&mut right_ui, "start walkthrough")
                    .on_hover_text("step through the selected function without executing code")
                    .clicked()
                {
                    if let Some(res) = result_snapshot.as_ref() {
                        self.walkthrough.start(res, self.selected_function);
                        self.sync_walkthrough_selection(res);
                    }
                }

                if !open {
                    return;
                }

                // Row 2: filters + fix all.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                    let all_label = format!("all {}", all_diags.len());
                    if toggle_button(ui, &all_label, self.diag_filter == DiagFilter::All).clicked()
                    {
                        self.diag_filter = DiagFilter::All;
                    }
                    let err_label = format!("errors {errors}");
                    if toggle_button(ui, &err_label, self.diag_filter == DiagFilter::Errors)
                        .clicked()
                    {
                        self.diag_filter = DiagFilter::Errors;
                    }
                    let warn_label = format!("warnings {warnings}");
                    if toggle_button(ui, &warn_label, self.diag_filter == DiagFilter::Warnings)
                        .clicked()
                    {
                        self.diag_filter = DiagFilter::Warnings;
                    }
                    let info_label = format!("info {infos}");
                    if toggle_button(ui, &info_label, self.diag_filter == DiagFilter::Info)
                        .clicked()
                    {
                        self.diag_filter = DiagFilter::Info;
                    }
                    if fixable_count > 0 {
                        ui.add_space(8.0);
                        let label = format!("fix all ({fixable_count})");
                        if text_button(ui, &label)
                            .on_hover_text("apply the first quick fix for every fixable diagnostic")
                            .clicked()
                        {
                            pending_fix_all = true;
                        }
                    }
                });

                if self.walkthrough.active {
                    if !is_wide {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                            if let Some(res) = result_snapshot.as_ref() {
                                self.walkthrough_controls(ui, res);
                            }
                        });
                    }
                    self.draw_walkthrough_status(ui);
                }

                let divider_y = ui.cursor().top() + 2.0;
                rule_h(ui.painter(), inner.left(), inner.right(), divider_y);
                ui.add_space(4.0);

                if result_snapshot.is_none() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("analyzing source…")
                            .font(font_regular(12.0))
                            .color(DIM),
                    );
                    return;
                }

                let filtered: Vec<(usize, &Diagnostic)> = all_diags
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| match self.diag_filter {
                        DiagFilter::All => true,
                        DiagFilter::Errors => d.severity == Severity::Error,
                        DiagFilter::Warnings => d.severity == Severity::Warning,
                        DiagFilter::Info => d.severity == Severity::Info,
                    })
                    .collect();

                if filtered.is_empty() {
                    let clean = all_diags.is_empty();
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(if clean {
                            "all clear — no diagnostics found"
                        } else {
                            "no diagnostics match this filter"
                        })
                        .font(font_regular(12.5))
                        .color(TEXT),
                    );
                    ui.label(
                        RichText::new(if clean {
                            "a clean static report does not prove runtime correctness in roblox."
                        } else {
                            "switch the filter above to see the other diagnostics."
                        })
                        .font(font_regular(11.5))
                        .color(DIM),
                    );
                    return;
                }

                let scroll_h = ui.available_height().max(24.0);
                ScrollArea::vertical()
                    .id_salt("diagnostics_scroll")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);

                        let row_font = font_mono(12.0);
                        let char_w = ui
                            .painter()
                            .layout_no_wrap("0".to_owned(), row_font.clone(), TEXT)
                            .size()
                            .x;
                        let sev_col = char_w * 4.0;
                        let line_col = char_w * 4.0;
                        let gap = 8.0;

                        for (idx, diag) in filtered {
                            let selected = self.expanded_diag == Some(idx);
                            let card_fixes: Vec<FixSuggestion> = if idx < internal_count {
                                self.quick_fixes.get(idx).cloned().unwrap_or_default()
                            } else {
                                Vec::new()
                            };

                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 24.0),
                                Sense::click(),
                            );
                            let painter = ui.painter().clone();
                            let hovered = row_resp.hovered();
                            if selected || hovered {
                                painter.rect_filled(row_rect, 0.0, RAISED);
                            }
                            if selected {
                                painter.rect_filled(
                                    Rect::from_min_size(
                                        row_rect.min,
                                        Vec2::new(2.0, row_rect.height()),
                                    ),
                                    0.0,
                                    ACCENT,
                                );
                            }

                            // Inline fix button on the right.
                            let mut fix_clicked: Option<Vec<TextEdit>> = None;
                            let mut fix_rect = Rect::NOTHING;
                            if let Some(first) = card_fixes.first() {
                                let area = Rect::from_min_max(
                                    row_rect.min,
                                    Pos2::new(
                                        (row_rect.right() - 8.0).max(row_rect.left()),
                                        row_rect.max.y,
                                    ),
                                );
                                let mut fix_ui = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(area)
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                fix_ui.spacing_mut().item_spacing.x = 0.0;
                                let resp = text_button(&mut fix_ui, "fix").on_hover_text(format!(
                                    "quick fix: {}",
                                    lower_first(&first.title)
                                ));
                                fix_rect = resp.rect;
                                if resp.clicked() {
                                    fix_clicked = Some(first.edits.clone());
                                }
                            }

                            let (sev_label, sev_color) = match diag.severity {
                                Severity::Error => ("err", ERROR),
                                Severity::Warning => ("warn", WARNING),
                                Severity::Info => ("info", SYN_TYPE),
                            };
                            let y = row_rect.center().y + 0.5;
                            let x0 = row_rect.left() + 8.0;
                            let tp = painter.with_clip_rect(row_rect.intersect(ui.clip_rect()));
                            tp.text(
                                Pos2::new(x0, y),
                                Align2::LEFT_CENTER,
                                sev_label,
                                row_font.clone(),
                                sev_color,
                            );
                            let line_right = x0 + sev_col + gap + line_col;
                            let line_text = diag
                                .line
                                .map(|l| format!("{l:>4}"))
                                .unwrap_or_else(|| "   -".to_owned());
                            tp.text(
                                Pos2::new(line_right, y),
                                Align2::RIGHT_CENTER,
                                line_text,
                                row_font.clone(),
                                DIM,
                            );
                            let msg_x = line_right + gap;
                            let msg_right = if fix_rect.is_finite() {
                                fix_rect.left() - 8.0
                            } else {
                                row_rect.right() - 8.0
                            };
                            let msg_avail = (msg_right - msg_x).max(0.0);
                            let msg_font = font_regular(12.5);
                            let shown =
                                ellipsize_to_width(&painter, &diag.message, &msg_font, msg_avail);
                            if !shown.is_empty() {
                                tp.text(
                                    Pos2::new(msg_x, y),
                                    Align2::LEFT_CENTER,
                                    shown,
                                    msg_font,
                                    TEXT,
                                );
                            }

                            let pointer_outside_fix = !fix_rect.is_finite()
                                || ui
                                    .input(|i| i.pointer.interact_pos())
                                    .is_none_or(|p| !fix_rect.contains(p));
                            let row_clicked = row_resp.clicked() && pointer_outside_fix;
                            let _ = row_resp.on_hover_text(&diag.message);

                            let fix_was_clicked = fix_clicked.is_some();
                            if let Some(edits) = fix_clicked {
                                pending_fix = Some(edits);
                            }
                            if row_clicked && !fix_was_clicked {
                                let now_expanded = !selected;
                                self.expanded_diag = if now_expanded { Some(idx) } else { None };
                                if now_expanded {
                                    self.pending_selection = Some(diag.span.clone());
                                    if let Some(fid) = diag.cfg_function {
                                        self.selected_function = fid;
                                        self.flow_camera.needs_fit = true;
                                    }
                                    if let (Some(fid), Some(nid)) =
                                        (diag.cfg_function, diag.cfg_node)
                                    {
                                        self.selected_cfg_node = Some((fid, nid));
                                    }
                                }
                            }

                            let now_selected = self.expanded_diag == Some(idx);
                            if now_selected {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 2.0);
                                        if !card_fixes.is_empty() {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                                                for fix in &card_fixes {
                                                    let label =
                                                        format!("fix: {}", lower_first(&fix.title));
                                                    if text_button(ui, &label)
                                                        .on_hover_text(&fix.detail)
                                                        .clicked()
                                                    {
                                                        pending_fix = Some(fix.edits.clone());
                                                    }
                                                }
                                            });
                                        }
                                        detail_section(ui, "why", &diag.explanation, TEXT, false);
                                        if !diag.suggestion.trim().is_empty() {
                                            detail_section(
                                                ui,
                                                "suggest",
                                                &diag.suggestion,
                                                TEXT,
                                                false,
                                            );
                                        }
                                        if !diag.evidence.trim().is_empty() {
                                            detail_section(
                                                ui,
                                                "evidence",
                                                &diag.evidence,
                                                DIM,
                                                true,
                                            );
                                        }
                                        if !diag.technical_detail.trim().is_empty() {
                                            detail_section(
                                                ui,
                                                "detail",
                                                &diag.technical_detail,
                                                DIM,
                                                true,
                                            );
                                        }
                                    });
                                });
                                ui.add_space(8.0);
                            }
                        }
                    });
            });

        if pending_fix_all {
            self.fix_all_now();
        } else if let Some(edits) = pending_fix {
            self.apply_quickfix_edits(edits);
        }
    }
}

fn panel_title_button(ui: &mut Ui, label: &str) -> Response {
    let font = font_bold(FONT_SIZE);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT);
    let width = galley.size().x + 16.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, RAISED);
    }
    ui.painter().text(
        rect.center() + Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        label,
        font,
        TEXT,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn detail_section(ui: &mut Ui, caption: &str, text: &str, color: Color32, mono: bool) {
    ui.label(RichText::new(caption).font(font_bold(10.5)).color(DIM));
    let font = if mono {
        font_mono(11.0)
    } else {
        font_regular(12.5)
    };
    ui.label(RichText::new(text).font(font).color(color));
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}
