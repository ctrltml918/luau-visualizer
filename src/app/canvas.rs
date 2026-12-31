use super::*;

impl AnalyzerApp {
    pub(super) fn draw_flow_content(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.result.clone() else {
            draw_empty_state(
                ui,
                "analyzing source…",
                "building control-flow graphs in the background.",
            );
            return;
        };

        if result.functions.is_empty() {
            draw_empty_state(
                ui,
                "no functions yet",
                "paste luau code to build a control-flow diagram.",
            );
            return;
        }

        let area = ui.max_rect();
        if area.width() < 80.0 || area.height() < 90.0 {
            return;
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(area)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(area);
        let ui = &mut child;

        // Controls: function picker + canvas actions.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let current_name = result
                .functions
                .iter()
                .find(|f| f.function_id == self.selected_function)
                .map(|f| f.name.as_str())
                .unwrap_or("<script>")
                .to_owned();

            let combo_w = (ui.available_width() - 292.0).clamp(112.0, 176.0);
            egui::ComboBox::from_id_salt("cfg_fn_selector")
                .width(combo_w)
                .selected_text(
                    RichText::new(current_name)
                        .font(font_mono(12.0))
                        .color(TEXT),
                )
                .show_ui(ui, |ui| {
                    for f in &result.functions {
                        let label = format!("{}  ·  {} nodes", f.name, f.nodes.len());
                        if ui
                            .selectable_value(
                                &mut self.selected_function,
                                f.function_id,
                                RichText::new(label).font(font_mono(12.0)),
                            )
                            .changed()
                        {
                            self.flow_camera.needs_fit = true;
                        }
                    }
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if text_button(ui, "+").on_hover_text("zoom in").clicked() {
                    self.flow_camera.zoom = (self.flow_camera.zoom * 1.18).min(2.6);
                    self.flow_camera.needs_fit = false;
                }
                let (zr, _) = ui.allocate_exact_size(Vec2::new(48.0, 24.0), Sense::hover());
                ui.painter().text(
                    zr.center() + Vec2::new(0.0, 0.5),
                    Align2::CENTER_CENTER,
                    format!("{:.0}%", self.flow_camera.zoom * 100.0),
                    font_mono(11.0),
                    DIM,
                );
                if text_button(ui, "-").on_hover_text("zoom out").clicked() {
                    self.flow_camera.zoom = (self.flow_camera.zoom / 1.18).max(0.25);
                    self.flow_camera.needs_fit = false;
                }
                if text_button_hint(ui, "fit", Some("f"))
                    .on_hover_text("fit graph to view (F)")
                    .clicked()
                {
                    self.flow_camera.needs_fit = true;
                }
                ui.add_space(8.0);

                let has_collapsed = self
                    .collapsed_headers
                    .iter()
                    .any(|(fid, _)| *fid == self.selected_function);
                if has_collapsed {
                    if text_button(ui, "expand all").clicked() {
                        self.collapsed_headers
                            .retain(|(fid, _)| *fid != self.selected_function);
                        self.cfg_layout_fn = None;
                    }
                } else if let Some(cfg) = result
                    .functions
                    .iter()
                    .find(|f| f.function_id == self.selected_function)
                {
                    if cfg.nodes.len() > 8 {
                        if text_button(ui, "collapse all")
                            .on_hover_text("collapse branches and loops")
                            .clicked()
                        {
                            let regions = collapsible_regions(cfg);
                            for header in regions.keys() {
                                self.collapsed_headers.insert((cfg.function_id, *header));
                            }
                            self.cfg_layout_fn = None;
                        }
                    }
                }
            });
        });
        ui.add_space(8.0);

        let Some(cfg) = result
            .functions
            .iter()
            .find(|f| f.function_id == self.selected_function)
        else {
            return;
        };
        self.ensure_cfg_layout(cfg);
        let regions: HashMap<NodeId, Vec<NodeId>> = collapsible_regions(cfg);
        let has_inspector = self
            .selected_cfg_node
            .is_some_and(|(fid, nid)| fid == cfg.function_id && nid < cfg.nodes.len());
        if has_inspector != self.flow_inspector_open {
            self.flow_inspector_open = has_inspector;
            self.flow_camera.needs_fit = true;
        }
        let reserve = if has_inspector { 116.0 } else { 0.0 };
        let canvas_height = (ui.available_height() - reserve).max(120.0);

        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), canvas_height),
            Sense::click_and_drag(),
        );
        if self.flow_camera.needs_fit {
            self.flow_camera.fit(rect, self.cfg_layout.bounds);
        }
        if response.dragged() {
            self.flow_camera.pan += response.drag_delta() / self.flow_camera.zoom;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = if scroll > 0.0 { 1.1 } else { 0.91 };
                let pointer = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
                self.flow_camera.zoom_at(rect.center(), pointer, factor);
            }
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, BG);
        let canvas = painter.with_clip_rect(rect);
        let center = rect.center();
        let zoom = self.flow_camera.zoom;
        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let pointer_pos = response.interact_pointer_pos();

        // Orthogonal edges (non-visited first so walkthrough edges draw on top).
        let mut labels: Vec<(Pos2, String, Color32)> = Vec::new();
        for pass in 0..2 {
            for edge in &cfg.edges {
                let visited = self
                    .walkthrough
                    .is_edge_visited(cfg.function_id, edge.from, edge.to);
                if visited != (pass == 1) {
                    continue;
                }
                let (Some(from_l), Some(to_l)) = (
                    self.cfg_layout.nodes.get(&edge.from),
                    self.cfg_layout.nodes.get(&edge.to),
                ) else {
                    continue;
                };
                let color = if visited {
                    EDGE_VISITED
                } else {
                    match edge.kind {
                        CfgEdgeKind::Next => EDGE_NEXT,
                        CfgEdgeKind::True => EDGE_TRUE,
                        CfgEdgeKind::False => EDGE_FALSE,
                        CfgEdgeKind::LoopEnter => EDGE_LOOP,
                        CfgEdgeKind::LoopExit => EDGE_EXIT,
                        CfgEdgeKind::LoopBack => EDGE_CONTINUE,
                        CfgEdgeKind::Continue => EDGE_CONTINUE,
                        CfgEdgeKind::Break => EDGE_BREAK,
                    }
                };
                let width = if visited { 2.0_f32 } else { 1.25_f32 };
                let arrow = (7.0 * zoom).clamp(5.0, 9.0);

                let (points, label_pos) = if edge.kind.is_back_edge() {
                    let start = self
                        .flow_camera
                        .to_screen(center, from_l.rect.right_center());
                    let end = self.flow_camera.to_screen(center, to_l.rect.right_center());
                    let push_x = start.x.max(end.x) + (28.0 * zoom).max(16.0);
                    let points = vec![
                        start,
                        Pos2::new(push_x, start.y),
                        Pos2::new(push_x, end.y),
                        end,
                    ];
                    let label_pos = Pos2::new(push_x, (start.y + end.y) * 0.5);
                    (points, label_pos)
                } else {
                    let start = self
                        .flow_camera
                        .to_screen(center, from_l.rect.center_bottom());
                    let end = self.flow_camera.to_screen(center, to_l.rect.center_top());
                    if (start.x - end.x).abs() < 1.0 {
                        let label_pos = Pos2::new(start.x, (start.y + end.y) * 0.5);
                        (vec![start, end], label_pos)
                    } else {
                        let mid_y = (start.y + end.y) * 0.5;
                        let label_pos = Pos2::new((start.x + end.x) * 0.5, mid_y);
                        (
                            vec![
                                start,
                                Pos2::new(start.x, mid_y),
                                Pos2::new(end.x, mid_y),
                                end,
                            ],
                            label_pos,
                        )
                    }
                };
                paint_edge_line(&canvas, &points, color, width);
                if points.len() >= 2 {
                    let n = points.len();
                    paint_arrow_head(&canvas, points[n - 2], points[n - 1], color, arrow);
                }
                if !edge.kind.label().is_empty() {
                    labels.push((label_pos, edge.kind.label().to_lowercase(), color));
                }
            }
        }

        // Single-line nodes.
        let wt_current = self.walkthrough.current().and_then(|s| {
            if s.function_id == cfg.function_id {
                Some(s.node_id)
            } else {
                None
            }
        });
        let mut clicked_node: Option<(NodeId, Range<usize>)> = None;
        let mut hover_tip: Option<String> = None;

        for node in &cfg.nodes {
            if self.cfg_hidden_nodes.contains(&node.id) {
                continue;
            }
            let Some(layout) = self.cfg_layout.nodes.get(&node.id) else {
                continue;
            };
            let node_rect = Rect::from_min_max(
                self.flow_camera.to_screen(center, layout.rect.min),
                self.flow_camera.to_screen(center, layout.rect.max),
            );

            let is_selected = self.selected_cfg_node == Some((cfg.function_id, node.id));
            let is_wt_visited = self.walkthrough.is_node_visited(cfg.function_id, node.id);
            let hovered = hover_pos.is_some_and(|p| node_rect.contains(p)) && !response.dragged();

            let is_collapsed = self.collapsed_headers.contains(&(cfg.function_id, node.id));
            let branch_count = regions.get(&node.id).map(|v| v.len()).unwrap_or(0);
            let display_label = if is_collapsed {
                format!("{}  +{branch_count}", node.label)
            } else {
                node.label.clone()
            };
            let prefix = cfg_prefix(node.kind);

            let truncated = paint_node(
                &canvas,
                node_rect,
                &NodeVisual {
                    prefix,
                    label: &display_label,
                    border: cfg_node_color(node.kind),
                    selected: is_selected,
                    hovered,
                    visited: is_wt_visited,
                    unreachable: node.unreachable,
                    zoom,
                    clip: rect,
                },
            );

            if hovered && (truncated || is_collapsed) {
                let mut tip = format!("{} · line {}", node.label, node.span.line);
                if is_collapsed {
                    tip.push_str(&format!(" · {branch_count} hidden"));
                }
                hover_tip = Some(tip);
            }

            if response.clicked() {
                if let Some(pos) = pointer_pos {
                    if node_rect.contains(pos) {
                        clicked_node = Some((node.id, node.span.byte_range()));
                    }
                }
            }
            let _ = wt_current;
        }

        for (pos, label, color) in labels {
            paint_edge_label(&canvas, pos, &label, color, zoom);
        }

        if rect.width() > 340.0 {
            paint_canvas_hint(
                &canvas,
                rect,
                "drag pan · scroll zoom · click node to inspect",
            );
        }
        if let Some(tip) = hover_tip {
            egui::show_tooltip_at_pointer(
                ui.ctx(),
                ui.layer_id(),
                ui.id().with("cfg_node_tooltip"),
                |ui| {
                    ui.label(RichText::new(tip).font(font_mono(11.0)).color(TEXT));
                },
            );
        }

        if let Some((nid, span)) = clicked_node {
            self.selected_cfg_node = Some((cfg.function_id, nid));
            self.pending_selection = Some(span);
        }

        if let Some((fid, nid)) = self.selected_cfg_node {
            if fid == cfg.function_id {
                self.draw_cfg_inspector(ui, cfg, &regions, nid);
            }
        }
    }

    fn draw_cfg_inspector(
        &mut self,
        ui: &mut egui::Ui,
        cfg: &CfgGraph,
        regions: &HashMap<NodeId, Vec<NodeId>>,
        node_id: NodeId,
    ) {
        let Some(node) = cfg.nodes.get(node_id) else {
            return;
        };
        let top = ui.cursor().top();
        let full = ui.max_rect();
        rule_h(ui.painter(), full.left(), full.right(), top);
        ui.add_space(8.0);

        let mut clear_selection = false;
        let mut toggle_collapse = false;
        let mut open_function: Option<FunctionId> = None;
        let border = cfg_node_color(node.kind);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            ui.label(
                RichText::new(cfg_prefix(node.kind))
                    .font(font_mono(12.0))
                    .color(border),
            );
            ui.label(
                RichText::new(format!("line {}", node.span.line))
                    .font(font_mono(11.0))
                    .color(DIM),
            );
            if node.unreachable {
                ui.label(
                    RichText::new("unreachable")
                        .font(font_mono(11.0))
                        .color(WARNING),
                );
            }
            if regions.contains_key(&node_id) {
                let is_col = self.collapsed_headers.contains(&(cfg.function_id, node_id));
                let label = if is_col {
                    "expand block"
                } else {
                    "collapse block"
                };
                if text_button(ui, label)
                    .on_hover_text("toggle block (C)")
                    .clicked()
                {
                    toggle_collapse = true;
                }
            }
            if node.target_function.is_some() && text_button(ui, "open function").clicked() {
                open_function = node.target_function;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if text_button(ui, "close")
                    .on_hover_text("clear selection (Esc)")
                    .clicked()
                {
                    clear_selection = true;
                }
                if toggle_button(ui, "technical", self.show_technical)
                    .on_hover_text("show byte span and node detail")
                    .clicked()
                {
                    self.show_technical = !self.show_technical;
                }
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(&node.explanation)
                .font(font_regular(12.5))
                .color(TEXT),
        );
        if self.show_technical {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!(
                    "{} · bytes {}..{}",
                    node.detail, node.span.start, node.span.end
                ))
                .font(font_mono(10.5))
                .color(DIM),
            );
        }

        if clear_selection {
            self.selected_cfg_node = None;
        }
        if toggle_collapse {
            if !self.collapsed_headers.remove(&(cfg.function_id, node_id)) {
                self.collapsed_headers.insert((cfg.function_id, node_id));
            }
            self.cfg_layout_fn = None;
        }
        if let Some(target_fn) = open_function {
            self.selected_function = target_fn;
            self.flow_camera.needs_fit = true;
        }
    }

    pub(super) fn draw_map_content(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.result.clone() else {
            draw_empty_state(
                ui,
                "analyzing source…",
                "mapping functions, types, globals, and dependencies.",
            );
            return;
        };
        if result.map.nodes.is_empty() {
            draw_empty_state(
                ui,
                "nothing to map yet",
                "paste luau code to see its structure and dependencies.",
            );
            return;
        }
        self.ensure_map_layout(&result.map);

        let area = ui.max_rect();
        if area.width() < 80.0 || area.height() < 90.0 {
            return;
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(area)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(area);
        let ui = &mut child;

        let panel_w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if panel_w > 560.0 {
                legend_item(ui, "contains", EDGE_STRUCTURE);
                legend_item(ui, "calls", EDGE_CALL);
                legend_item(ui, "requires", EDGE_REQUIRE);
                legend_item(ui, "events", EDGE_EVENT);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if text_button(ui, "+").on_hover_text("zoom in").clicked() {
                    self.map_camera.zoom = (self.map_camera.zoom * 1.18).min(2.8);
                    self.map_camera.needs_fit = false;
                }
                let (zr, _) = ui.allocate_exact_size(Vec2::new(48.0, 24.0), Sense::hover());
                ui.painter().text(
                    zr.center() + Vec2::new(0.0, 0.5),
                    Align2::CENTER_CENTER,
                    format!("{:.0}%", self.map_camera.zoom * 100.0),
                    font_mono(11.0),
                    DIM,
                );
                if text_button(ui, "-").on_hover_text("zoom out").clicked() {
                    self.map_camera.zoom = (self.map_camera.zoom / 1.18).max(0.25);
                    self.map_camera.needs_fit = false;
                }
                if text_button_hint(ui, "fit", Some("f"))
                    .on_hover_text("fit map to view (F)")
                    .clicked()
                {
                    self.map_camera.needs_fit = true;
                }
            });
        });
        ui.add_space(8.0);

        let height = ui.available_height().max(160.0);
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            Sense::click_and_drag(),
        );
        if self.map_camera.needs_fit {
            self.map_camera.fit(rect, self.map_layout.bounds);
        }
        if response.dragged() {
            self.map_camera.pan += response.drag_delta() / self.map_camera.zoom;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = if scroll > 0.0 { 1.1 } else { 0.91 };
                let pointer = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
                self.map_camera.zoom_at(rect.center(), pointer, factor);
            }
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, BG);
        let canvas = painter.with_clip_rect(rect);
        let center = rect.center();
        let zoom = self.map_camera.zoom;
        let pointer_pos = response.interact_pointer_pos();
        let hover_pos = ui.input(|i| i.pointer.hover_pos());

        // Straight connectors; structural containment edges draw first.
        for pass in 0..2 {
            let structural = pass == 0;
            for edge in &result.map.edges {
                if edge.kind.is_structural() != structural {
                    continue;
                }
                let (Some(a), Some(b)) = (
                    self.map_layout.nodes.get(&edge.from),
                    self.map_layout.nodes.get(&edge.to),
                ) else {
                    continue;
                };
                let p0 = self
                    .map_camera
                    .to_screen(center, rect_edge_point(a.rect, b.rect.center()));
                let p3 = self
                    .map_camera
                    .to_screen(center, rect_edge_point(b.rect, a.rect.center()));
                if (p3 - p0).length() < 1.0 {
                    continue;
                }
                let color = map_edge_color(edge.kind);
                let width = if structural { 1.0_f32 } else { 1.25_f32 };
                paint_edge_line(&canvas, &[p0, p3], color, width);
                paint_arrow_head(&canvas, p0, p3, color, (6.5 * zoom).clamp(5.0, 8.0));
            }
        }

        let map_hub = map_hub_id(&result.map);
        let section_order = map_section_order(&result.map);
        let section_numbers: HashMap<NodeId, usize> = section_order
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i + 1))
            .collect();
        let mut open_required_file: Option<PathBuf> = None;
        let mut hover_tip: Option<String> = None;

        for node in &result.map.nodes {
            let Some(layout) = self.map_layout.nodes.get(&node.id) else {
                continue;
            };
            let node_rect = Rect::from_min_max(
                self.map_camera.to_screen(center, layout.rect.min),
                self.map_camera.to_screen(center, layout.rect.max),
            );
            let is_selected = self.selected_map_node == Some(node.id);
            let resolved_require = if node.kind == MapNodeKind::Require {
                self.project
                    .as_ref()
                    .and_then(|p| p.resolve_require(self.path.as_deref(), &node.label))
            } else {
                None
            };
            let hovered = hover_pos.is_some_and(|p| node_rect.contains(p)) && !response.dragged();

            let display_label = if node.kind == MapNodeKind::Section {
                match section_numbers.get(&node.id) {
                    Some(n) => format!("{n}. {}", node.label),
                    None => node.label.clone(),
                }
            } else {
                node.label.clone()
            };
            let require_exact = if node.kind == MapNodeKind::Require {
                Some(resolved_require.as_ref().is_some_and(|r| !r.is_guess))
            } else {
                None
            };
            let prefix = map_prefix(node.kind, require_exact);
            let border = match node.kind {
                MapNodeKind::Require if require_exact == Some(false) => WARNING,
                _ => map_node_color(node.kind),
            };

            let truncated = paint_node(
                &canvas,
                node_rect,
                &NodeVisual {
                    prefix,
                    label: &display_label,
                    border,
                    selected: is_selected,
                    hovered,
                    visited: false,
                    unreachable: false,
                    zoom,
                    clip: rect,
                },
            );

            if hovered {
                let is_hub = Some(node.id) == map_hub;
                if truncated || is_hub || node.kind == MapNodeKind::Require {
                    let mut tip = if is_hub {
                        format!(
                            "{} · {} section{}",
                            node.label,
                            section_numbers.len(),
                            if section_numbers.len() == 1 { "" } else { "s" }
                        )
                    } else {
                        format!("{} · {}", prefix, node.label)
                    };
                    if let Some(resolved) = &resolved_require {
                        tip.push_str(&format!(" → {}", resolved.path.display()));
                    }
                    hover_tip = Some(tip);
                }
            }

            if response.clicked() {
                if let Some(pos) = pointer_pos {
                    if node_rect.contains(pos) {
                        self.selected_map_node = Some(node.id);
                        if let Some(target) = resolved_require {
                            open_required_file = Some(target.path);
                        } else if let Some(span) = &node.span {
                            self.pending_selection = Some(span.byte_range());
                        }
                        if let Some(fid) = node.function_id {
                            self.selected_function = fid;
                        }
                    }
                }
            }
        }

        if rect.width() > 340.0 {
            paint_canvas_hint(&canvas, rect, "drag pan · scroll zoom · click node to jump");
        }
        if let Some(tip) = hover_tip {
            egui::show_tooltip_at_pointer(
                ui.ctx(),
                ui.layer_id(),
                ui.id().with("map_node_tooltip"),
                |ui| {
                    ui.label(RichText::new(tip).font(font_mono(11.0)).color(TEXT));
                },
            );
        }

        if let Some(path) = open_required_file {
            self.open_path(path);
        }
    }

    pub(super) fn sync_walkthrough_selection(&mut self, result: &AnalysisResult) {
        if let Some(snap) = self.walkthrough.current() {
            self.selected_function = snap.function_id;
            self.selected_cfg_node = Some((snap.function_id, snap.node_id));
            if let Some(cfg) = result
                .functions
                .iter()
                .find(|f| f.function_id == snap.function_id)
            {
                if let Some(node) = cfg.nodes.get(snap.node_id) {
                    self.pending_selection = Some(node.span.byte_range());
                }
            }
        }
    }

    pub(super) fn walkthrough_controls(&mut self, ui: &mut egui::Ui, result: &AnalysisResult) {
        let can_back = self.walkthrough.cursor > 0;
        if ui
            .add_enabled_ui(can_back, |ui| text_button(ui, "back"))
            .inner
            .on_hover_text("back (Backspace)")
            .clicked()
        {
            self.walkthrough.back();
            self.sync_walkthrough_selection(result);
        }

        let choices = self.walkthrough.outgoing_choices(result);
        if choices.len() > 1 {
            for edge in &choices {
                let raw = edge.kind.label();
                let label = if raw.is_empty() {
                    "next".to_owned()
                } else {
                    raw.to_lowercase()
                };
                if text_button(ui, &label).clicked() {
                    self.walkthrough.step_edge(result, edge);
                    self.sync_walkthrough_selection(result);
                }
            }
        } else if text_button(ui, "next")
            .on_hover_text("next step (Space/Enter)")
            .clicked()
        {
            self.walkthrough.next_default(result);
            self.sync_walkthrough_selection(result);
        }

        if let Some((_, name)) = self.walkthrough.can_enter_call(result) {
            let label = format!("enter {}", ellipsize(&name, 18));
            if text_button(ui, &label)
                .on_hover_text("step into this call with its own call-stack frame")
                .clicked()
            {
                self.walkthrough.enter_call(result);
                self.sync_walkthrough_selection(result);
            }
        }

        if text_button(ui, "restart").clicked() {
            self.walkthrough.restart(result, self.selected_function);
            self.sync_walkthrough_selection(result);
        }
        if text_button(ui, "exit").clicked() {
            self.walkthrough.exit();
        }
    }

    pub(super) fn walkthrough_controls_rtl(&mut self, ui: &mut egui::Ui, result: &AnalysisResult) {
        let mut do_exit = false;
        let mut do_restart = false;
        let mut do_enter = false;
        let mut clicked_choice: Option<usize> = None;
        let mut do_next = false;
        let mut do_back = false;

        if text_button(ui, "exit").clicked() {
            do_exit = true;
        }
        if text_button(ui, "restart").clicked() {
            do_restart = true;
        }
        if let Some((_, name)) = self.walkthrough.can_enter_call(result) {
            let label = format!("enter {}", ellipsize(&name, 16));
            if text_button(ui, &label)
                .on_hover_text("step into this call with its own call-stack frame")
                .clicked()
            {
                do_enter = true;
            }
        }
        let choices = self.walkthrough.outgoing_choices(result);
        if choices.len() > 1 {
            for (i, edge) in choices.iter().enumerate() {
                let raw = edge.kind.label();
                let label = if raw.is_empty() {
                    "next".to_owned()
                } else {
                    raw.to_lowercase()
                };
                if text_button(ui, &label).clicked() {
                    clicked_choice = Some(i);
                }
            }
        } else if text_button(ui, "next")
            .on_hover_text("next step (Space/Enter)")
            .clicked()
        {
            do_next = true;
        }
        let can_back = self.walkthrough.cursor > 0;
        if ui
            .add_enabled_ui(can_back, |ui| text_button(ui, "back"))
            .inner
            .on_hover_text("back (Backspace)")
            .clicked()
        {
            do_back = true;
        }

        if do_exit {
            self.walkthrough.exit();
        }
        if do_restart {
            self.walkthrough.restart(result, self.selected_function);
            self.sync_walkthrough_selection(result);
        }
        if do_enter {
            self.walkthrough.enter_call(result);
            self.sync_walkthrough_selection(result);
        }
        if let Some(i) = clicked_choice {
            if let Some(edge) = choices.get(i) {
                self.walkthrough.step_edge(result, edge);
                self.sync_walkthrough_selection(result);
            }
        }
        if do_next {
            self.walkthrough.next_default(result);
            self.sync_walkthrough_selection(result);
        }
        if do_back {
            self.walkthrough.back();
            self.sync_walkthrough_selection(result);
        }
    }

    pub(super) fn draw_walkthrough_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            ui.label(
                RichText::new("walkthrough")
                    .font(font_bold(12.0))
                    .color(TEXT),
            );
            ui.label(
                RichText::new(ellipsize(&self.walkthrough.status_note, 90))
                    .font(font_regular(11.5))
                    .color(DIM),
            )
            .on_hover_text(&self.walkthrough.status_note);
            if let Some(snap) = self.walkthrough.current() {
                ui.label(
                    RichText::new(format!("depth {}", snap.call_stack.len() + 1))
                        .font(font_mono(11.0))
                        .color(DIM),
                );
                for (name, val) in snap.env.iter().take(8) {
                    let col = if val.is_unknown { WARNING } else { TEXT };
                    ui.label(
                        RichText::new(format!("{name}={}", ellipsize(&val.summary, 24)))
                            .font(font_mono(11.0))
                            .color(col),
                    )
                    .on_hover_text(format!("{name} = {}", val.summary));
                }
            }
        });
    }
}

fn cfg_node_color(kind: CfgNodeKind) -> Color32 {
    match kind {
        CfgNodeKind::Start | CfgNodeKind::Exit => NODE_ENTRY,
        CfgNodeKind::Statement => NODE_NEUTRAL,
        CfgNodeKind::Condition | CfgNodeKind::Break | CfgNodeKind::Continue => NODE_CONTROL,
        CfgNodeKind::LoopHeader => NODE_LOOP,
        CfgNodeKind::Call => NODE_CALL,
        CfgNodeKind::Return => NODE_RETURN,
    }
}

fn map_node_color(kind: MapNodeKind) -> Color32 {
    match kind {
        MapNodeKind::File => NODE_ENTRY,
        MapNodeKind::Section => NODE_CONTROL,
        MapNodeKind::Function => NODE_CALL,
        MapNodeKind::TypeAlias => NODE_TYPE,
        MapNodeKind::Variable => NODE_VARIABLE,
        MapNodeKind::Require => NODE_LOOP,
        MapNodeKind::ExternalGlobal => NODE_NEUTRAL,
        MapNodeKind::EventConnection => NODE_CONTROL,
    }
}

fn map_edge_color(kind: MapEdgeKind) -> Color32 {
    match kind {
        MapEdgeKind::Contains => EDGE_STRUCTURE,
        MapEdgeKind::Calls => EDGE_CALL,
        MapEdgeKind::Requires => EDGE_REQUIRE,
        MapEdgeKind::UsesGlobal => EDGE_GLOBAL,
        MapEdgeKind::ConnectsEvent => EDGE_EVENT,
    }
}

fn draw_empty_state(ui: &mut egui::Ui, title: &str, body: &str) {
    let rect = ui.available_rect_before_wrap();
    let painter = ui.painter();
    let c = rect.center();
    painter.text(
        Pos2::new(c.x, c.y - 8.0),
        Align2::CENTER_CENTER,
        title,
        font_regular(13.0),
        TEXT,
    );
    painter.text(
        Pos2::new(c.x, c.y + 14.0),
        Align2::CENTER_CENTER,
        ellipsize_to_width(
            painter,
            body,
            &font_regular(11.5),
            (rect.width() - 32.0).max(60.0),
        ),
        font_regular(11.5),
        DIM,
    );
}
