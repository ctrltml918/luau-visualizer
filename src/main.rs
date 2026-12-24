mod analysis;
mod graph;
mod luau_analyze;
mod luau_bridge;
mod model;
mod persistence;
mod project;
mod ui;
mod walkthrough;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use analysis::BackgroundAnalyzer;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Key, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Vec2, ViewportCommand, WindowLevel,
    text::{CCursor, CCursorRange},
};
use graph::{
    GraphLayout, collapsible_regions, find_cfg_node_at_byte, layout_cfg_with_collapsed, layout_map,
};
use luau_analyze::{detect_luau_analyze, run_luau_analyze};
use model::{
    AnalysisResult, CfgEdgeKind, CfgGraph, CfgNodeKind, Diagnostic, FunctionId, MapEdgeKind,
    MapGraph, MapNodeKind, NodeId, Severity,
};
use persistence::{SavedSession, clear_session, load_session, save_session};
use project::ProjectIndex;
use ui::{
    ACCENT, ACCENT_LIGHT, BG, BORDER, BORDER_SOFT, BORDER_STRONG, BtnStyle, CANVAS_BG, CYAN,
    EDITOR_BG, ERROR, FAINT, Icon, MUTED, PANEL, PANEL_DEEP, ROSE, SUCCESS, SURFACE, TEXT, WALK_BG,
    WALKTHROUGH, WALKTHROUGH_LIGHT, WARNING, with_alpha,
};
use ui::{
    CardVisual, WorkspaceTab as ViewTab, badge, badge_sized, cubic_point, draw_dot_grid, draw_logo,
    edge_label_chip, ellipsize, file_row, font_mono, font_semibold, highlight_luau, icon_button,
    legend_item, paint_arrow_head, paint_card_node, paint_curve, paint_dashed_curve, paint_icon,
    pill_button, segmented_tabs, spinner, status_dot, switch_chip, toolbar_sep,
};
use walkthrough::WalkthroughState;

const STARTER_SOURCE: &str = r#"type PlayerData = {
	name: string,
	level: number,
}

local function formatRank(level: number): string
	if level >= 10 then
		return "Veteran"
	else
		return "Learner"
	end
end

local function describePlayer(player: PlayerData): string
	local rank = formatRank(player.level)
	local label = player.name .. " (" .. rank .. ")"

	for i = 1, 2 do
		print("Check " .. tostring(i) .. ": " .. label)
	end

	return label
end

local door = workspace:FindFirstChild("Door")
local color = door.BrickColor
print(describePlayer({ name = "Builder", level = 12 }), color)
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiagFilter {
    All,
    Errors,
    Warnings,
    Info,
}

#[derive(Clone, Copy, Debug)]
struct CanvasCamera {
    pan: Vec2,
    zoom: f32,
    needs_fit: bool,
}

impl Default for CanvasCamera {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            needs_fit: true,
        }
    }
}

impl CanvasCamera {
    fn to_screen(&self, canvas_center: Pos2, world: Pos2) -> Pos2 {
        canvas_center + (world.to_vec2() + self.pan) * self.zoom
    }

    fn fit(&mut self, rect: Rect, bounds: Rect) {
        let bw = bounds.width().max(1.0);
        let bh = bounds.height().max(1.0);
        let zx = (rect.width() * 0.94) / bw;
        let zy = (rect.height() * 0.92) / bh;
        self.zoom = zx.min(zy).clamp(0.28, 2.0);
        // Nudge the graph upward so the bottom-right stats chip never covers nodes.
        self.pan = -bounds.center().to_vec2() - Vec2::new(0.0, 15.0 / self.zoom);
        self.needs_fit = false;
    }

    fn zoom_at(&mut self, canvas_center: Pos2, pointer: Pos2, factor: f32) {
        let old_zoom = self.zoom;
        let new_zoom = (old_zoom * factor).clamp(0.25, 2.6);
        let world = (pointer - canvas_center) / old_zoom - self.pan;
        self.zoom = new_zoom;
        self.pan = (pointer - canvas_center) / new_zoom - world;
        self.needs_fit = false;
    }
}

struct AnalyzerApp {
    source: String,
    path: Option<PathBuf>,
    revision: u64,
    analyzed_revision: u64,
    pending_analyze_at: Option<Instant>,
    analyzing: bool,
    worker: BackgroundAnalyzer,
    result: Option<AnalysisResult>,

    active_tab: ViewTab,
    wide_right_tab: ViewTab,
    selected_function: FunctionId,
    selected_cfg_node: Option<(FunctionId, NodeId)>,
    selected_map_node: Option<NodeId>,
    pending_selection: Option<Range<usize>>,
    expanded_diag: Option<usize>,
    diag_filter: DiagFilter,
    diagnostics_open: bool,

    cfg_layout: GraphLayout,
    cfg_hidden_nodes: HashSet<NodeId>,
    collapsed_headers: HashSet<(FunctionId, NodeId)>,
    cfg_layout_fn: Option<FunctionId>,
    cfg_layout_rev: u64,
    map_layout: GraphLayout,
    map_layout_rev: u64,
    flow_camera: CanvasCamera,
    map_camera: CanvasCamera,
    flow_inspector_open: bool,

    walkthrough: WalkthroughState,
    show_technical: bool,

    project: Option<ProjectIndex>,
    show_project_tree: bool,
    luau_analyze_bin: Option<PathBuf>,
    external_diagnostics: Vec<Diagnostic>,

    always_on_top: bool,
    auto_analyze: bool,
    code_font_size: f32,
    status: String,
}

impl Default for AnalyzerApp {
    fn default() -> Self {
        let saved = load_session();
        let (source, always_on_top, auto_analyze, code_font_size, status) = match saved {
            Some(s) if !s.source.is_empty() => (
                s.source,
                s.always_on_top,
                s.auto_analyze,
                s.code_font_size.clamp(11.0, 22.0),
                "Restored saved local session".to_owned(),
            ),
            Some(s) => (
                STARTER_SOURCE.to_owned(),
                s.always_on_top,
                s.auto_analyze,
                s.code_font_size.clamp(11.0, 22.0),
                "Ready".to_owned(),
            ),
            None => (
                STARTER_SOURCE.to_owned(),
                false,
                true,
                13.0,
                "Analyzing starter snippet…".to_owned(),
            ),
        };

        let worker = BackgroundAnalyzer::new();
        let revision = 1;
        worker.submit(revision, source.clone());

        Self {
            source,
            path: None,
            revision,
            analyzed_revision: 0,
            pending_analyze_at: None,
            analyzing: true,
            worker,
            result: None,

            active_tab: ViewTab::Flow,
            wide_right_tab: ViewTab::Flow,
            selected_function: 0,
            selected_cfg_node: None,
            selected_map_node: None,
            pending_selection: None,
            expanded_diag: None,
            diag_filter: DiagFilter::All,
            diagnostics_open: true,

            cfg_layout: GraphLayout::empty(),
            cfg_hidden_nodes: HashSet::new(),
            collapsed_headers: HashSet::new(),
            cfg_layout_fn: None,
            cfg_layout_rev: 0,
            map_layout: GraphLayout::empty(),
            map_layout_rev: 0,
            flow_camera: CanvasCamera::default(),
            map_camera: CanvasCamera::default(),
            flow_inspector_open: false,

            walkthrough: WalkthroughState::default(),
            show_technical: false,

            project: None,
            show_project_tree: false,
            luau_analyze_bin: detect_luau_analyze(),
            external_diagnostics: Vec::new(),

            always_on_top,
            auto_analyze,
            code_font_size,
            status,
        }
    }
}

impl AnalyzerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::install_theme(&cc.egui_ctx);
        Self::default()
    }

    fn schedule_analyze(&mut self, immediate: bool) {
        self.revision = self.revision.wrapping_add(1);
        self.walkthrough.invalidate_if_stale(self.revision);
        if immediate {
            self.pending_analyze_at = None;
            self.analyzing = true;
            self.worker.submit(self.revision, self.source.clone());
            self.status = "Analyzing…".to_owned();
        } else if self.auto_analyze {
            self.pending_analyze_at = Some(Instant::now() + Duration::from_millis(260));
            self.status = "Waiting to analyze…".to_owned();
        } else {
            self.status = "Edited · click Analyze".to_owned();
        }
    }

    fn poll_analysis(&mut self) {
        if let Some(due) = self.pending_analyze_at {
            if Instant::now() >= due {
                self.pending_analyze_at = None;
                self.analyzing = true;
                self.worker.submit(self.revision, self.source.clone());
                self.status = "Analyzing…".to_owned();
            }
        }

        if let Some(res) = self.worker.poll_latest(self.revision) {
            self.analyzed_revision = res.revision;
            self.analyzing = false;
            let errs = res.error_count();
            let warns = res.warning_count();
            let warn_word = if warns == 1 { "warning" } else { "warnings" };
            let err_word = if errs == 1 { "error" } else { "errors" };
            let fn_count = res.functions.len().saturating_sub(1);
            let fn_word = if fn_count == 1 {
                "function"
            } else {
                "functions"
            };
            self.status = if errs > 0 {
                format!(
                    "{errs} {err_word}, {warns} {warn_word} · {:.1} ms",
                    res.parse_time_ms
                )
            } else if warns > 0 {
                format!(
                    "Parsed OK · {warns} {warn_word} · {:.1} ms",
                    res.parse_time_ms
                )
            } else {
                format!("Clean · {fn_count} {fn_word} · {:.1} ms", res.parse_time_ms)
            };

            if !res
                .functions
                .iter()
                .any(|f| f.function_id == self.selected_function)
            {
                self.selected_function = res
                    .functions
                    .get(1)
                    .or_else(|| res.functions.first())
                    .map(|f| f.function_id)
                    .unwrap_or(0);
                self.flow_camera.needs_fit = true;
            }
            self.cfg_layout_fn = None;
            self.map_layout_rev = 0;
            self.result = Some(res);
        }
    }

    fn open_project_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let index = ProjectIndex::scan(folder.clone());
        let count = index.files.len();
        self.project = Some(index);
        self.show_project_tree = true;
        self.status = format!("Indexed {count} Luau/Lua file(s) in {}", folder.display());
    }

    fn open_path(&mut self, path: PathBuf) {
        match fs::read_to_string(&path) {
            Ok(source) => {
                self.source = source;
                self.path = Some(path.clone());
                self.pending_selection = None;
                self.selected_cfg_node = None;
                self.selected_map_node = None;
                self.collapsed_headers.clear();
                self.external_diagnostics.clear();
                self.flow_camera.needs_fit = true;
                self.map_camera.needs_fit = true;
                self.status = format!("Opened {}", path.display());
                self.schedule_analyze(true);
            }
            Err(error) => {
                self.status = format!("Could not open file: {error}");
            }
        }
    }

    fn run_external_typecheck(&mut self) {
        let Some(bin) = self.luau_analyze_bin.clone() else {
            self.status = "luau-analyze CLI not found on PATH (optional)".to_owned();
            return;
        };
        match run_luau_analyze(&self.source, &bin) {
            Ok(res) => {
                self.external_diagnostics = res.diagnostics;
                self.diagnostics_open = true;
                self.status = res.summary;
            }
            Err(err) => {
                self.status = err;
            }
        }
    }

    fn open_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Luau source", &["luau", "lua"])
            .pick_file()
        else {
            return;
        };
        self.open_path(path);
    }

    fn paste(&mut self) {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) => {
                self.source = text;
                self.path = None;
                self.pending_selection = None;
                self.selected_cfg_node = None;
                self.selected_map_node = None;
                self.flow_camera.needs_fit = true;
                self.map_camera.needs_fit = true;
                self.status = "Pasted from clipboard".to_owned();
                self.schedule_analyze(true);
            }
            Err(error) => {
                self.status = format!("Clipboard unavailable: {error}");
            }
        }
    }

    fn clear(&mut self) {
        self.source.clear();
        self.path = None;
        self.pending_selection = None;
        self.selected_cfg_node = None;
        self.selected_map_node = None;
        self.walkthrough.exit();
        self.schedule_analyze(true);
    }

    fn save_local_session(&mut self) {
        let session = SavedSession {
            source: self.source.clone(),
            always_on_top: self.always_on_top,
            auto_analyze: self.auto_analyze,
            code_font_size: self.code_font_size,
        };
        match save_session(&session) {
            Ok(_) => self.status = "Saved session locally".to_owned(),
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    fn clear_local_session(&mut self) {
        match clear_session() {
            Ok(()) => self.status = "Cleared saved local session".to_owned(),
            Err(e) => self.status = format!("Clear failed: {e}"),
        }
    }

    fn ensure_cfg_layout(&mut self, cfg: &CfgGraph) {
        if self.cfg_layout_fn != Some(cfg.function_id)
            || self.cfg_layout_rev != self.analyzed_revision
        {
            let collapsed_for_fn: HashSet<NodeId> = self
                .collapsed_headers
                .iter()
                .filter(|(fid, _)| *fid == cfg.function_id)
                .map(|(_, nid)| *nid)
                .collect();
            let (layout, hidden) = layout_cfg_with_collapsed(cfg, &collapsed_for_fn);
            self.cfg_layout = layout;
            self.cfg_hidden_nodes = hidden;
            self.cfg_layout_fn = Some(cfg.function_id);
            self.cfg_layout_rev = self.analyzed_revision;
            self.flow_camera.needs_fit = true;
        }
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        let editor_focused =
            ctx.memory(|m| m.focused() == Some(egui::Id::new("luau_source_editor")));

        // Ctrl+Enter always triggers immediate analysis
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)) {
            self.schedule_analyze(true);
            return;
        }

        if editor_focused {
            return;
        }

        if ctx.input(|i| i.key_pressed(Key::F)) {
            self.flow_camera.needs_fit = true;
            self.map_camera.needs_fit = true;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.walkthrough.active {
                self.walkthrough.exit();
            } else {
                self.selected_cfg_node = None;
                self.selected_map_node = None;
            }
        }

        if self.walkthrough.active {
            if ctx.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)) {
                if let Some(res) = self.result.clone() {
                    self.walkthrough.next_default(&res);
                    self.sync_walkthrough_selection(&res);
                }
            } else if ctx.input(|i| i.key_pressed(Key::Backspace)) {
                if let Some(res) = self.result.clone() {
                    self.walkthrough.back();
                    self.sync_walkthrough_selection(&res);
                }
            }
        }

        // Cycle through visible CFG nodes with ArrowDown/J and ArrowUp/K
        let next = ctx.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::J));
        let prev = ctx.input(|i| i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::K));
        if (next || prev) && self.result.is_some() {
            let res = self.result.as_ref().unwrap();
            if let Some(cfg) = res
                .functions
                .iter()
                .find(|f| f.function_id == self.selected_function)
            {
                let visible: Vec<NodeId> = cfg
                    .nodes
                    .iter()
                    .filter(|n| !self.cfg_hidden_nodes.contains(&n.id))
                    .map(|n| n.id)
                    .collect();
                if !visible.is_empty() {
                    let cur_idx = self
                        .selected_cfg_node
                        .filter(|(fid, _)| *fid == cfg.function_id)
                        .and_then(|(_, nid)| visible.iter().position(|&v| v == nid));
                    let new_idx = match (cur_idx, next) {
                        (None, true) => 0,
                        (None, false) => visible.len() - 1,
                        (Some(i), true) => (i + 1) % visible.len(),
                        (Some(i), false) => (i + visible.len() - 1) % visible.len(),
                    };
                    let nid = visible[new_idx];
                    self.selected_cfg_node = Some((cfg.function_id, nid));
                    self.pending_selection = Some(cfg.nodes[nid].span.byte_range());
                }
            }
        }

        // C toggles collapse on selected branch/loop header
        if ctx.input(|i| i.key_pressed(Key::C)) {
            if let Some((fid, nid)) = self.selected_cfg_node {
                if !self.collapsed_headers.remove(&(fid, nid)) {
                    self.collapsed_headers.insert((fid, nid));
                }
                self.cfg_layout_fn = None;
            }
        }
    }

    fn ensure_map_layout(&mut self, map: &MapGraph) {
        if self.map_layout_rev != self.analyzed_revision {
            self.map_layout = layout_map(map);
            self.map_layout_rev = self.analyzed_revision;
            self.map_camera.needs_fit = true;
        }
    }
}

impl eframe::App for AnalyzerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_analysis();
        if self.analyzing || self.pending_analyze_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        ctx.set_visuals(ui::build_visuals());

        let screen_w = ctx.screen_rect().width();
        let is_wide = screen_w >= 860.0;

        self.handle_keyboard(ctx);
        self.draw_header(ctx);
        self.draw_action_bar(ctx);
        self.draw_diagnostics_drawer(ctx);
        self.draw_walkthrough_bar(ctx);

        if self.show_project_tree {
            self.draw_project_tree(ctx, is_wide);
        }

        if is_wide {
            egui::SidePanel::left("source_side_panel")
                .resizable(true)
                .default_width((screen_w * 0.43).clamp(360.0, 620.0))
                .max_width((screen_w - 300.0).max(320.0))
                .min_width(300.0)
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin {
                    left: 12,
                    right: 6,
                    top: 10,
                    bottom: 10,
                }))
                .show(ctx, |ui| {
                    self.draw_source_pane(ui);
                });

            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin {
                    left: 6,
                    right: 12,
                    top: 10,
                    bottom: 10,
                }))
                .show(ctx, |ui| {
                    segmented_tabs(
                        ui,
                        &mut self.wide_right_tab,
                        &[(ViewTab::Flow, "Flow"), (ViewTab::Map, "Map")],
                    );
                    ui.add_space(8.0);
                    match self.wide_right_tab {
                        ViewTab::Map => self.draw_map_pane(ui),
                        _ => self.draw_flow_pane(ui),
                    }
                });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin {
                    left: 10,
                    right: 10,
                    top: 8,
                    bottom: 8,
                }))
                .show(ctx, |ui| {
                    segmented_tabs(
                        ui,
                        &mut self.active_tab,
                        &[
                            (ViewTab::Code, "Code"),
                            (ViewTab::Flow, "Flow"),
                            (ViewTab::Map, "Map"),
                        ],
                    );
                    ui.add_space(8.0);
                    match self.active_tab {
                        ViewTab::Code => self.draw_source_pane(ui),
                        ViewTab::Flow => self.draw_flow_pane(ui),
                        ViewTab::Map => self.draw_map_pane(ui),
                    }
                });
        }
    }
}

impl AnalyzerApp {
    fn status_color(&self) -> (Color32, bool) {
        if self.analyzing || self.pending_analyze_at.is_some() {
            return (ACCENT_LIGHT, true);
        }
        match &self.result {
            Some(r) if r.error_count() > 0 => (ERROR, false),
            Some(r) if r.warning_count() > 0 => (WARNING, false),
            Some(_) => (SUCCESS, false),
            None => (FAINT, false),
        }
    }

    fn draw_header(&mut self, ctx: &egui::Context) {
        let compact = ctx.screen_rect().width() < 720.0;
        let (status_col, busy) = self.status_color();

        egui::TopBottomPanel::top("app_header")
            .exact_height(54.0)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(Margin {
                left: 14,
                right: 14,
                top: 0,
                bottom: 0,
            }))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().hline(
                    full.x_range(),
                    full.bottom() - 0.5,
                    Stroke::new(1.0_f32, BORDER_SOFT),
                );

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    draw_logo(ui.painter(), logo_rect);
                    ui.add_space(2.0);
                    ui.label(RichText::new("Luau").font(font_semibold(16.5)).color(TEXT));
                    if !compact {
                        ui.label(
                            RichText::new("Visual Analyzer")
                                .font(FontId::proportional(14.5))
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        badge(
                            ui,
                            "STATIC ANALYSIS",
                            ACCENT_LIGHT,
                            with_alpha(ACCENT, 24),
                            Some(with_alpha(ACCENT, 70)),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        let pin_style = if self.always_on_top {
                            BtnStyle::AccentSoft
                        } else {
                            BtnStyle::Secondary
                        };
                        let pin_resp = if compact {
                            icon_button(ui, Icon::Pin, pin_style, 28.0)
                        } else {
                            pill_button(
                                ui,
                                if self.always_on_top { "Pinned" } else { "Pin" },
                                Some(Icon::Pin),
                                pin_style,
                                28.0,
                            )
                        };
                        if pin_resp
                            .on_hover_text("Keep window above Roblox Studio")
                            .clicked()
                        {
                            self.always_on_top = !self.always_on_top;
                            let level = if self.always_on_top {
                                WindowLevel::AlwaysOnTop
                            } else {
                                WindowLevel::Normal
                            };
                            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
                        }

                        let max_chars = if compact { 32 } else { 58 };
                        let status_text = ellipsize(&self.status, max_chars);
                        egui::Frame::new()
                            .fill(BG)
                            .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
                            .corner_radius(20.0)
                            .inner_margin(Margin {
                                left: 10,
                                right: 12,
                                top: 5,
                                bottom: 5,
                            })
                            .show(ui, |ui| {
                                ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if busy {
                                        spinner(ui, ACCENT_LIGHT, 13.0);
                                    } else {
                                        status_dot(ui, status_col, 13.0);
                                    }
                                    ui.label(
                                        RichText::new(status_text)
                                            .font(FontId::proportional(11.5))
                                            .color(if busy { ACCENT_LIGHT } else { TEXT }),
                                    );
                                });
                            });
                    });
                });
            });
    }

    fn draw_action_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("action_bar")
            .frame(egui::Frame::new().fill(PANEL_DEEP).inner_margin(Margin {
                left: 12,
                right: 12,
                top: 8,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().hline(
                    full.x_range(),
                    full.bottom() - 0.5,
                    Stroke::new(1.0_f32, BORDER_SOFT),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);

                    if pill_button(ui, "Paste", Some(Icon::Clipboard), BtnStyle::Primary, 30.0)
                        .on_hover_text("Paste Luau source from the clipboard")
                        .clicked()
                    {
                        self.paste();
                    }
                    if pill_button(ui, "Open", Some(Icon::File), BtnStyle::Secondary, 30.0)
                        .on_hover_text("Open a .luau or .lua file")
                        .clicked()
                    {
                        self.open_file();
                    }
                    if pill_button(ui, "Folder", Some(Icon::Folder), BtnStyle::Secondary, 30.0)
                        .on_hover_text("Open a project folder for require resolution")
                        .clicked()
                    {
                        self.open_project_folder();
                    }
                    if self.project.is_some() {
                        let style = if self.show_project_tree {
                            BtnStyle::AccentSoft
                        } else {
                            BtnStyle::Secondary
                        };
                        if pill_button(ui, "Files", None, style, 30.0)
                            .on_hover_text("Toggle the project explorer")
                            .clicked()
                        {
                            self.show_project_tree = !self.show_project_tree;
                        }
                    }
                    if icon_button(ui, Icon::Trash, BtnStyle::Danger, 30.0)
                        .on_hover_text("Clear editor")
                        .clicked()
                    {
                        self.clear();
                    }

                    toolbar_sep(ui);

                    if pill_button(ui, "Analyze", Some(Icon::Play), BtnStyle::AccentSoft, 30.0)
                        .on_hover_text("Analyze now (Ctrl+Enter)")
                        .clicked()
                    {
                        self.schedule_analyze(true);
                    }
                    let typecheck_tip = if self.luau_analyze_bin.is_some() {
                        "Run the official luau-analyze type and lint check"
                    } else {
                        "luau-analyze CLI not found on PATH (optional)"
                    };
                    if pill_button(ui, "Types", Some(Icon::Check), BtnStyle::Secondary, 30.0)
                        .on_hover_text(typecheck_tip)
                        .clicked()
                    {
                        self.run_external_typecheck();
                    }
                    if switch_chip(ui, "Auto", self.auto_analyze, 30.0)
                        .on_hover_text("Re-analyze automatically while typing")
                        .clicked()
                    {
                        self.auto_analyze = !self.auto_analyze;
                    }

                    toolbar_sep(ui);

                    ui.scope(|ui| {
                        ui.style_mut().spacing.button_padding = Vec2::new(10.0, 6.0);
                        ui.menu_button(
                            RichText::new("Session")
                                .font(font_semibold(11.8))
                                .color(MUTED),
                            |ui| {
                                ui.set_min_width(215.0);
                                ui.label(
                                    RichText::new("SESSION")
                                        .font(font_semibold(9.5))
                                        .color(FAINT),
                                );
                                if ui.button("Save session locally").clicked() {
                                    self.save_local_session();
                                    ui.close_menu();
                                }
                                if ui.button("Clear saved session").clicked() {
                                    self.clear_local_session();
                                    ui.close_menu();
                                }
                                ui.separator();
                                ui.label(
                                    RichText::new("Code font size")
                                        .font(FontId::proportional(11.5))
                                        .color(MUTED),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.code_font_size, 11.0..=20.0)
                                        .show_value(true),
                                );
                            },
                        );
                    });

                    let lines = self.source.split('\n').count().max(1);
                    let (stmts, fns) = match &self.result {
                        Some(r) => (r.statement_count, r.functions.len().saturating_sub(1)),
                        None => (0, 0),
                    };
                    if ui.available_width() > 190.0 {
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{lines} lines   ·   {fns} functions   ·   {stmts} statements"
                                ))
                                .font(FontId::proportional(11.0))
                                .color(MUTED),
                            );
                        });
                    }
                });
            });
    }

    fn draw_project_tree(&mut self, ctx: &egui::Context, is_wide: bool) {
        let Some(proj) = self.project.clone() else {
            return;
        };
        let mut open_req: Option<PathBuf> = None;

        egui::SidePanel::left("project_tree_panel")
            .resizable(true)
            .default_width(if is_wide { 214.0 } else { 170.0 })
            .min_width(150.0)
            .max_width(340.0)
            .frame(egui::Frame::new().fill(PANEL_DEEP).inner_margin(Margin {
                left: 10,
                right: 10,
                top: 12,
                bottom: 10,
            }))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().vline(
                    full.right() + 0.5,
                    full.y_range(),
                    Stroke::new(1.0_f32, BORDER_SOFT),
                );

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_icon(ui.painter(), Icon::Folder, ir.center(), ACCENT_LIGHT, 14.0);
                    ui.label(
                        RichText::new("Explorer")
                            .font(font_semibold(12.5))
                            .color(TEXT),
                    );
                    badge(
                        ui,
                        &proj.files.len().to_string(),
                        MUTED,
                        SURFACE,
                        Some(BORDER),
                    );
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, BtnStyle::Ghost, 24.0)
                            .on_hover_text("Close explorer")
                            .clicked()
                        {
                            self.show_project_tree = false;
                        }
                    });
                });
                ui.add_space(4.0);

                let root_name = proj
                    .root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Project")
                    .to_owned();
                ui.horizontal(|ui| {
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(ellipsize(&root_name, 26))
                            .font(font_semibold(10.8))
                            .color(MUTED),
                    )
                    .on_hover_text(proj.root.display().to_string());
                });
                ui.add_space(4.0);

                ScrollArea::vertical()
                    .id_salt("project_tree_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if proj.files.is_empty() {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("No .luau or .lua files found.")
                                    .font(FontId::proportional(11.5))
                                    .color(FAINT),
                            );
                        }
                        for file in &proj.files {
                            let label = ellipsize(&proj.relative_label(file), 34);
                            let selected = self.path.as_ref() == Some(file);
                            if file_row(ui, &label, selected)
                                .on_hover_text(file.display().to_string())
                                .clicked()
                            {
                                open_req = Some(file.clone());
                            }
                        }
                    });
            });

        if let Some(path) = open_req {
            self.open_path(path);
        }
    }

    fn draw_source_pane(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        if avail.x < 40.0 || avail.y < 60.0 {
            return;
        }
        // A 1px frame stroke adds 2px to the frame's outer size; compensate so the
        // resizable side panel does not grow a little every repaint.
        let inner = Vec2::new((avail.x - 2.0).max(20.0), (avail.y - 2.0).max(20.0));

        egui::Frame::new()
            .fill(EDITOR_BG)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(14.0)
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_min_size(inner);
                ui.set_max_width(inner.x);

                // File header strip
                ui.add_space(11.0);
                ui.horizontal(|ui| {
                    ui.add_space(13.0);
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                    paint_icon(ui.painter(), Icon::Code, ir.center(), ACCENT_LIGHT, 14.0);

                    let name = self
                        .path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("scratch.luau")
                        .to_owned();
                    ui.label(
                        RichText::new(ellipsize(&name, 28))
                            .font(font_semibold(13.0))
                            .color(TEXT),
                    );
                    badge(
                        ui,
                        "LUAU",
                        ACCENT_LIGHT,
                        with_alpha(ACCENT, 24),
                        Some(with_alpha(ACCENT, 65)),
                    );

                    if let Some(path) = &self.path {
                        if ui.available_width() > 300.0 {
                            let parent = path
                                .parent()
                                .map(|p| p.to_string_lossy().replace('\\', "/"))
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(ellipsize(&parent, 34))
                                    .font(FontId::proportional(10.8))
                                    .color(FAINT),
                            );
                        }
                    }

                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(13.0);
                        if let Some(res) = &self.result {
                            let globals = &res.roblox_globals_used;
                            if !globals.is_empty() {
                                let label = if globals.len() <= 2 {
                                    format!("Roblox · {}", globals.join(", "))
                                } else {
                                    format!("Roblox · {} +{}", globals[0], globals.len() - 1)
                                };
                                ui.label(
                                    RichText::new(label)
                                        .font(FontId::proportional(11.0))
                                        .color(MUTED),
                                )
                                .on_hover_text(format!(
                                    "Roblox globals detected: {}",
                                    globals.join(", ")
                                ));
                                status_dot(ui, CYAN, 12.0);
                            } else if ui.available_width() > 150.0 {
                                ui.label(
                                    RichText::new("Standalone Luau")
                                        .font(FontId::proportional(11.0))
                                        .color(FAINT),
                                );
                            }
                        }
                    });
                });
                ui.add_space(10.0);

                // Divider between header and code
                let divider_y = ui.cursor().top();
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    divider_y,
                    Stroke::new(1.0_f32, BORDER_SOFT),
                );
                ui.add_space(1.0);

                let line_count = self.source.split('\n').count().max(1);
                let gutter_text = (1..=line_count)
                    .map(|n| format!("{n:>3}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let font_size = self.code_font_size;

                ScrollArea::both()
                    .id_salt("source_editor_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(10.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(11.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(gutter_text)
                                        .font(font_mono(font_size))
                                        .color(FAINT),
                                )
                                .selectable(false),
                            );
                            ui.add_space(14.0);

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
                                    let byte = char_index_to_byte_offset(
                                        &self.source,
                                        cursor.primary.index,
                                    );
                                    if let Some(res) = &self.result {
                                        if let Some(cfg) = res
                                            .functions
                                            .iter()
                                            .find(|f| f.function_id == self.selected_function)
                                        {
                                            if let Some(nid) = find_cfg_node_at_byte(cfg, byte) {
                                                self.selected_cfg_node =
                                                    Some((cfg.function_id, nid));
                                            }
                                        }
                                    }
                                }
                            }

                            if output.response.changed() {
                                self.schedule_analyze(false);
                            }
                            ui.add_space(12.0);
                        });
                        ui.add_space(10.0);
                    });
            });
    }

    fn draw_flow_pane(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.result.clone() else {
            draw_empty_state(
                ui,
                Icon::Flow,
                "Analyzing source…",
                "Building control-flow graphs in the background.",
            );
            return;
        };

        if result.functions.is_empty() {
            draw_empty_state(
                ui,
                Icon::Flow,
                "No functions yet",
                "Paste Luau code to build a control-flow diagram.",
            );
            return;
        }

        // Toolbar: function picker + canvas controls
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new("FUNCTION")
                    .font(font_semibold(9.5))
                    .color(FAINT),
            );
            let current_name = result
                .functions
                .iter()
                .find(|f| f.function_id == self.selected_function)
                .map(|f| f.name.as_str())
                .unwrap_or("<script>")
                .to_owned();

            ui.scope(|ui| {
                ui.spacing_mut().button_padding = Vec2::new(10.0, 6.0);
                ui.spacing_mut().interact_size.y = 30.0;
                egui::ComboBox::from_id_salt("cfg_fn_selector")
                    .width(200.0)
                    .selected_text(
                        RichText::new(current_name)
                            .font(font_mono(11.8))
                            .color(TEXT),
                    )
                    .show_ui(ui, |ui| {
                        for f in &result.functions {
                            let label = format!("{}   ·   {} nodes", f.name, f.nodes.len());
                            if ui
                                .selectable_value(
                                    &mut self.selected_function,
                                    f.function_id,
                                    RichText::new(label).font(font_mono(11.5)),
                                )
                                .changed()
                            {
                                self.flow_camera.needs_fit = true;
                            }
                        }
                    });
            });

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if icon_button(ui, Icon::Fit, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Fit graph to view (F)")
                    .clicked()
                {
                    self.flow_camera.needs_fit = true;
                }
                if icon_button(ui, Icon::Plus, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Zoom in")
                    .clicked()
                {
                    self.flow_camera.zoom = (self.flow_camera.zoom * 1.18).min(2.6);
                    self.flow_camera.needs_fit = false;
                }
                ui.label(
                    RichText::new(format!("{:.0}%", self.flow_camera.zoom * 100.0))
                        .font(font_mono(10.5))
                        .color(FAINT),
                );
                if icon_button(ui, Icon::Minus, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Zoom out")
                    .clicked()
                {
                    self.flow_camera.zoom = (self.flow_camera.zoom / 1.18).max(0.25);
                    self.flow_camera.needs_fit = false;
                }
                toolbar_sep(ui);

                let has_collapsed = self
                    .collapsed_headers
                    .iter()
                    .any(|(fid, _)| *fid == self.selected_function);
                if has_collapsed {
                    if pill_button(ui, "Expand all", None, BtnStyle::Ghost, 28.0).clicked() {
                        self.collapsed_headers
                            .retain(|(fid, _)| *fid != self.selected_function);
                        self.cfg_layout_fn = None;
                    }
                } else if let Some(cfg) = result
                    .functions
                    .iter()
                    .find(|f| f.function_id == self.selected_function)
                {
                    if cfg.nodes.len() > 8
                        && pill_button(ui, "Collapse all", None, BtnStyle::Ghost, 28.0)
                            .on_hover_text("Collapse branches and loops")
                            .clicked()
                    {
                        let regions = collapsible_regions(cfg);
                        for header in regions.keys() {
                            self.collapsed_headers.insert((cfg.function_id, *header));
                        }
                        self.cfg_layout_fn = None;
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
        let reserve = if has_inspector { 104.0 } else { 0.0 };
        let canvas_height = (ui.available_height() - reserve).max(170.0);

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
        painter.rect_filled(rect, 14.0, CANVAS_BG);
        draw_dot_grid(
            &painter,
            rect.shrink(1.0),
            self.flow_camera.pan,
            self.flow_camera.zoom,
        );
        painter.rect_stroke(rect, 14.0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);
        let canvas = painter.with_clip_rect(rect.shrink(1.0));
        let center = rect.center();
        let zoom = self.flow_camera.zoom;
        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let pointer_pos = response.interact_pointer_pos();

        // Edges (non-visited first so walkthrough edges draw on top)
        let mut labels: Vec<(Pos2, &'static str, Color32)> = Vec::new();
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
                    WALKTHROUGH_LIGHT
                } else {
                    match edge.kind {
                        CfgEdgeKind::Next => Color32::from_rgb(64, 84, 112),
                        CfgEdgeKind::True => SUCCESS,
                        CfgEdgeKind::False => ERROR,
                        CfgEdgeKind::LoopEnter => ACCENT,
                        CfgEdgeKind::LoopExit => MUTED,
                        CfgEdgeKind::LoopBack | CfgEdgeKind::Continue => WARNING,
                        CfgEdgeKind::Break => ERROR,
                    }
                };
                let stroke = Stroke::new(if visited { 2.2 } else { 1.45_f32 }, color);
                let arrow = (7.5 * zoom).clamp(6.0, 8.6);
                let (p0, c1, c2, p3, label_pos) = if edge.kind.is_back_edge() {
                    let start = self
                        .flow_camera
                        .to_screen(center, from_l.rect.right_center());
                    let end = self.flow_camera.to_screen(center, to_l.rect.right_center());
                    let push = (46.0 * zoom).max(26.0) + (start.y - end.y).abs() * 0.08;
                    let c1 = start + Vec2::new(push, 0.0);
                    let c2 = end + Vec2::new(push, 0.0);
                    let mid = cubic_point(start, c1, c2, end, 0.5)
                        + Vec2::new((12.0 * zoom).clamp(7.0, 14.0), 0.0);
                    (start, c1, c2, end, mid)
                } else {
                    let start = self
                        .flow_camera
                        .to_screen(center, from_l.rect.center_bottom());
                    let end = self.flow_camera.to_screen(center, to_l.rect.center_top());
                    let dy = end.y - start.y;
                    let c1 = start + Vec2::new(0.0, dy * 0.5);
                    let c2 = end - Vec2::new(0.0, dy * 0.5);
                    let mid = cubic_point(start, c1, c2, end, 0.5);
                    (start, c1, c2, end, mid)
                };
                paint_curve(&canvas, p0, c1, c2, p3, stroke);
                paint_arrow_head(&canvas, c2, p3, color, arrow);
                if !edge.kind.label().is_empty() {
                    labels.push((label_pos, edge.kind.label(), color));
                }
            }
        }

        // Nodes
        let wt_current = self.walkthrough.current().and_then(|s| {
            if s.function_id == cfg.function_id {
                Some(s.node_id)
            } else {
                None
            }
        });
        let mut clicked_node: Option<(NodeId, Range<usize>)> = None;
        let visible_count = cfg
            .nodes
            .iter()
            .filter(|n| !self.cfg_hidden_nodes.contains(&n.id))
            .count();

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
            let is_wt_current = wt_current == Some(node.id);
            let is_wt_visited = self.walkthrough.is_node_visited(cfg.function_id, node.id);
            let hovered = hover_pos.is_some_and(|p| node_rect.contains(p)) && !response.dragged();

            let (accent, kind_label, pill) = cfg_kind_style(node.kind);
            let is_collapsed = self.collapsed_headers.contains(&(cfg.function_id, node.id));
            let display_label = if is_collapsed {
                let count = regions.get(&node.id).map(|v| v.len()).unwrap_or(0);
                format!("▸ {}  +{count}", node.label)
            } else if regions.contains_key(&node.id) {
                format!("▾ {}", node.label)
            } else {
                node.label.clone()
            };

            paint_card_node(
                &canvas,
                node_rect,
                &CardVisual {
                    accent,
                    badge: kind_label,
                    label: &display_label,
                    selected: is_selected,
                    hovered,
                    current: is_wt_current,
                    visited: is_wt_visited,
                    warning: node.unreachable,
                    pill,
                    zoom,
                    clip: rect.shrink(1.0),
                },
            );

            if response.clicked() {
                if let Some(pos) = pointer_pos {
                    if node_rect.contains(pos) {
                        clicked_node = Some((node.id, node.span.byte_range()));
                    }
                }
            }
        }

        // Edge labels float above nodes so branches stay readable.
        for (pos, label, color) in labels {
            edge_label_chip(&canvas, pos, label, color, zoom);
        }

        // Canvas overlays
        if rect.width() > 390.0 {
            canvas.text(
                Pos2::new(rect.left() + 16.0, rect.bottom() - 15.0),
                Align2::LEFT_BOTTOM,
                "Drag to pan  ·  Scroll to zoom  ·  Click a node to inspect",
                FontId::proportional(10.2),
                FAINT,
            );
        }
        paint_canvas_stat(
            &canvas,
            rect,
            &format!("{} nodes  ·  {:.0}%", visible_count, zoom * 100.0),
        );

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
        ui.add_space(6.0);
        let (accent, kind_label, _) = cfg_kind_style(node.kind);
        let mut clear_selection = false;
        let mut toggle_collapse = false;
        let mut open_function: Option<FunctionId> = None;

        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(12.0)
            .inner_margin(Margin {
                left: 14,
                right: 9,
                top: 9,
                bottom: 9,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    badge_sized(
                        ui,
                        kind_label,
                        accent,
                        with_alpha(accent, 26),
                        Some(with_alpha(accent, 85)),
                        9.2,
                        18.0,
                    );
                    ui.label(
                        RichText::new(format!("line {}", node.span.line))
                            .font(font_mono(10.5))
                            .color(MUTED),
                    );
                    if node.unreachable {
                        badge(
                            ui,
                            "UNREACHABLE",
                            WARNING,
                            with_alpha(WARNING, 24),
                            Some(with_alpha(WARNING, 80)),
                        );
                    }
                    if regions.contains_key(&node_id) {
                        let is_col = self.collapsed_headers.contains(&(cfg.function_id, node_id));
                        let label = if is_col {
                            "Expand block"
                        } else {
                            "Collapse block"
                        };
                        if pill_button(ui, label, None, BtnStyle::Secondary, 24.0)
                            .on_hover_text("Toggle block (C)")
                            .clicked()
                        {
                            toggle_collapse = true;
                        }
                    }
                    if node.target_function.is_some()
                        && pill_button(
                            ui,
                            "Open function",
                            Some(Icon::Flow),
                            BtnStyle::Secondary,
                            24.0,
                        )
                        .clicked()
                    {
                        open_function = node.target_function;
                    }

                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(ui, Icon::Close, BtnStyle::Ghost, 24.0)
                            .on_hover_text("Clear selection (Esc)")
                            .clicked()
                        {
                            clear_selection = true;
                        }
                        ui.checkbox(
                            &mut self.show_technical,
                            RichText::new("Technical")
                                .font(FontId::proportional(10.5))
                                .color(FAINT),
                        );
                    });
                });
                ui.add_space(3.0);
                ui.label(
                    RichText::new(&node.explanation)
                        .font(FontId::proportional(12.0))
                        .color(TEXT),
                );
                if self.show_technical {
                    ui.label(
                        RichText::new(format!(
                            "{} · bytes {}..{}",
                            node.detail, node.span.start, node.span.end
                        ))
                        .font(font_mono(10.4))
                        .color(MUTED),
                    );
                }
            });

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

    fn draw_map_pane(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.result.clone() else {
            draw_empty_state(
                ui,
                Icon::Map,
                "Analyzing source…",
                "Mapping functions, types, globals, and dependencies.",
            );
            return;
        };
        if result.map.nodes.is_empty() {
            draw_empty_state(
                ui,
                Icon::Map,
                "Nothing to map yet",
                "Paste Luau code to see its structure and dependencies.",
            );
            return;
        }
        self.ensure_map_layout(&result.map);

        let panel_w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new("Dependency map")
                    .font(font_semibold(12.0))
                    .color(TEXT),
            );
            if panel_w > 610.0 {
                ui.add_space(6.0);
                legend_item(ui, "Contains", BORDER_STRONG, false);
                legend_item(ui, "Calls", ACCENT, true);
                legend_item(ui, "Requires", WARNING, true);
                legend_item(ui, "Events", WALKTHROUGH, true);
            }
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if icon_button(ui, Icon::Fit, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Fit map to view (F)")
                    .clicked()
                {
                    self.map_camera.needs_fit = true;
                }
                if icon_button(ui, Icon::Plus, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Zoom in")
                    .clicked()
                {
                    self.map_camera.zoom = (self.map_camera.zoom * 1.18).min(2.8);
                    self.map_camera.needs_fit = false;
                }
                ui.label(
                    RichText::new(format!("{:.0}%", self.map_camera.zoom * 100.0))
                        .font(font_mono(10.5))
                        .color(FAINT),
                );
                if icon_button(ui, Icon::Minus, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Zoom out")
                    .clicked()
                {
                    self.map_camera.zoom = (self.map_camera.zoom / 1.18).max(0.25);
                    self.map_camera.needs_fit = false;
                }
            });
        });
        ui.add_space(8.0);

        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), ui.available_height().max(180.0)),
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
        painter.rect_filled(rect, 14.0, CANVAS_BG);
        draw_dot_grid(
            &painter,
            rect.shrink(1.0),
            self.map_camera.pan,
            self.map_camera.zoom,
        );
        painter.rect_stroke(rect, 14.0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);
        let canvas = painter.with_clip_rect(rect.shrink(1.0));
        let center = rect.center();
        let zoom = self.map_camera.zoom;
        let pointer_pos = response.interact_pointer_pos();
        let hover_pos = ui.input(|i| i.pointer.hover_pos());

        // Edges
        for edge in &result.map.edges {
            let (Some(a), Some(b)) = (
                self.map_layout.nodes.get(&edge.from),
                self.map_layout.nodes.get(&edge.to),
            ) else {
                continue;
            };
            let p0 = self
                .map_camera
                .to_screen(center, a.rect.right_center() + Vec2::new(0.0, 0.5));
            let p3 = self.map_camera.to_screen(center, b.rect.left_center());
            let dx = (p3.x - p0.x).max(28.0);
            let c1 = p0 + Vec2::new(dx * 0.48, 0.0);
            let c2 = p3 - Vec2::new(dx * 0.48, 0.0);
            if edge.kind.is_structural() {
                paint_curve(
                    &canvas,
                    p0,
                    c1,
                    c2,
                    p3,
                    Stroke::new(1.35_f32, BORDER_STRONG),
                );
            } else {
                let col = match edge.kind {
                    MapEdgeKind::Calls => ACCENT,
                    MapEdgeKind::Requires => WARNING,
                    MapEdgeKind::UsesGlobal => Color32::from_rgb(138, 154, 178),
                    MapEdgeKind::ConnectsEvent => WALKTHROUGH,
                    MapEdgeKind::Contains => BORDER_STRONG,
                };
                paint_dashed_curve(
                    &canvas,
                    p0,
                    c1,
                    c2,
                    p3,
                    Stroke::new(1.45_f32, col),
                    5.5,
                    4.0,
                );
                paint_arrow_head(&canvas, c2, p3, col, 6.0);
            }
        }

        let mut open_required_file: Option<PathBuf> = None;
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
            let (accent, kind_label, pill) = map_kind_style(node.kind, resolved_require.is_some());
            let hovered = hover_pos.is_some_and(|p| node_rect.contains(p)) && !response.dragged();

            paint_card_node(
                &canvas,
                node_rect,
                &CardVisual {
                    accent,
                    badge: kind_label,
                    label: &node.label,
                    selected: is_selected,
                    hovered,
                    current: false,
                    visited: false,
                    warning: false,
                    pill,
                    zoom,
                    clip: rect.shrink(1.0),
                },
            );

            if response.clicked() {
                if let Some(pos) = pointer_pos {
                    if node_rect.contains(pos) {
                        self.selected_map_node = Some(node.id);
                        if let Some(target) = resolved_require {
                            open_required_file = Some(target);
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

        if rect.width() > 330.0 {
            canvas.text(
                Pos2::new(rect.left() + 16.0, rect.bottom() - 15.0),
                Align2::LEFT_BOTTOM,
                "Click a node to jump to its source",
                FontId::proportional(10.2),
                FAINT,
            );
        }
        paint_canvas_stat(
            &canvas,
            rect,
            &format!("{} nodes  ·  {:.0}%", result.map.nodes.len(), zoom * 100.0),
        );

        if let Some(path) = open_required_file {
            self.open_path(path);
        }
    }

    fn draw_walkthrough_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("walkthrough_bar")
            .frame(
                egui::Frame::new()
                    .fill(WALK_BG)
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 7,
                        bottom: 7,
                    })
                    .stroke(Stroke::new(1.0_f32, with_alpha(WALKTHROUGH, 34))),
            )
            .show(ctx, |ui| {
                let Some(result) = self.result.clone() else {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            Icon::Sparkle,
                            ir.center(),
                            with_alpha(WALKTHROUGH, 120),
                            13.5,
                        );
                        ui.label(
                            RichText::new("Static walkthrough is ready once analysis finishes.")
                                .font(FontId::proportional(11.5))
                                .color(MUTED),
                        );
                    });
                    return;
                };

                if !self.walkthrough.active {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            Icon::Sparkle,
                            ir.center(),
                            WALKTHROUGH_LIGHT,
                            13.5,
                        );
                        ui.label(
                            RichText::new("Walkthrough")
                                .font(font_semibold(12.0))
                                .color(WALKTHROUGH_LIGHT),
                        );
                        ui.label(
                            RichText::new(ellipsize(&self.walkthrough.status_note, 76))
                                .font(FontId::proportional(11.5))
                                .color(MUTED),
                        )
                        .on_hover_text(&self.walkthrough.status_note);
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if pill_button(
                                ui,
                                "Start walkthrough",
                                Some(Icon::Play),
                                BtnStyle::Violet,
                                28.0,
                            )
                            .on_hover_text(
                                "Step through the selected function without executing code",
                            )
                            .clicked()
                            {
                                self.walkthrough.start(&result, self.selected_function);
                                self.sync_walkthrough_selection(&result);
                            }
                        });
                    });
                    return;
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_icon(
                        ui.painter(),
                        Icon::Sparkle,
                        ir.center(),
                        WALKTHROUGH_LIGHT,
                        13.5,
                    );
                    ui.label(
                        RichText::new("Walkthrough")
                            .font(font_semibold(12.0))
                            .color(WALKTHROUGH_LIGHT),
                    );

                    let back_clicked = ui
                        .add_enabled_ui(self.walkthrough.cursor > 0, |ui| {
                            pill_button(
                                ui,
                                "Back",
                                Some(Icon::ChevronLeft),
                                BtnStyle::Secondary,
                                28.0,
                            )
                        })
                        .inner
                        .clicked();
                    if back_clicked {
                        self.walkthrough.back();
                        self.sync_walkthrough_selection(&result);
                    }

                    let choices = self.walkthrough.outgoing_choices(&result);
                    if choices.len() > 1 {
                        for edge in &choices {
                            let label = if edge.kind.label().is_empty() {
                                "Next"
                            } else {
                                edge.kind.label()
                            };
                            if pill_button(
                                ui,
                                label,
                                Some(Icon::ChevronRight),
                                BtnStyle::Violet,
                                28.0,
                            )
                            .clicked()
                            {
                                self.walkthrough.step_edge(&result, edge);
                                self.sync_walkthrough_selection(&result);
                            }
                        }
                    } else if pill_button(
                        ui,
                        "Next",
                        Some(Icon::ChevronRight),
                        BtnStyle::Secondary,
                        28.0,
                    )
                    .clicked()
                    {
                        self.walkthrough.next_default(&result);
                        self.sync_walkthrough_selection(&result);
                    }

                    if self.walkthrough.can_enter_call(&result).is_some()
                        && self.walkthrough.can_enter_call(&result).is_some()
                    {
                        let name = self.walkthrough.can_enter_call(&result).unwrap().1;
                        let label = format!("Enter {}", ellipsize(&name, 18));
                        if pill_button(ui, &label, Some(Icon::Flow), BtnStyle::Violet, 28.0)
                            .on_hover_text("Step into this call with its own call-stack frame")
                            .clicked()
                        {
                            self.walkthrough.enter_call(&result);
                            self.sync_walkthrough_selection(&result);
                        }
                    }

                    if pill_button(ui, "Restart", None, BtnStyle::Ghost, 28.0).clicked() {
                        self.walkthrough.restart(&result, self.selected_function);
                        self.sync_walkthrough_selection(&result);
                    }
                    if pill_button(ui, "Exit", None, BtnStyle::Ghost, 28.0).clicked() {
                        self.walkthrough.exit();
                    }

                    ui.separator();
                    ui.label(
                        RichText::new(ellipsize(&self.walkthrough.status_note, 72))
                            .font(FontId::proportional(11.3))
                            .color(MUTED),
                    )
                    .on_hover_text(&self.walkthrough.status_note);
                });

                if let Some(snap) = self.walkthrough.current() {
                    if !snap.env.is_empty() || !snap.call_stack.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            badge(
                                ui,
                                &format!("DEPTH {}", snap.call_stack.len() + 1),
                                WALKTHROUGH_LIGHT,
                                with_alpha(WALKTHROUGH, 34),
                                Some(with_alpha(WALKTHROUGH, 90)),
                            );
                            for (name, val) in snap.env.iter().take(7) {
                                let col = if val.is_unknown { WARNING } else { SUCCESS };
                                egui::Frame::new()
                                    .fill(with_alpha(SURFACE, 210))
                                    .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
                                    .corner_radius(6.0)
                                    .inner_margin(Margin {
                                        left: 7,
                                        right: 7,
                                        top: 2,
                                        bottom: 2,
                                    })
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(
                                            RichText::new(name).font(font_mono(10.2)).color(MUTED),
                                        );
                                        ui.label(
                                            RichText::new("=").font(font_mono(10.2)).color(FAINT),
                                        );
                                        ui.label(
                                            RichText::new(ellipsize(&val.summary, 26))
                                                .font(font_mono(10.2))
                                                .color(col),
                                        );
                                    });
                            }
                        });
                    }
                }
            });
    }

    fn sync_walkthrough_selection(&mut self, result: &AnalysisResult) {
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

    fn draw_diagnostics_drawer(&mut self, ctx: &egui::Context) {
        let all_diags: Vec<Diagnostic> = match &self.result {
            Some(r) => r
                .diagnostics
                .iter()
                .chain(self.external_diagnostics.iter())
                .cloned()
                .collect(),
            None => self.external_diagnostics.clone(),
        };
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

        egui::TopBottomPanel::bottom("diagnostics")
            .resizable(open)
            .default_height(170.0)
            .min_height(38.0)
            .max_height(360.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin { left: 14, right: 14, top: 7, bottom: 7 })
                    .stroke(Stroke::new(1.0_f32, BORDER_SOFT)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let chevron = if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    if pill_button(ui, "Diagnostics", Some(chevron), BtnStyle::GhostStrong, 26.0)
                        .clicked()
                    {
                        self.diagnostics_open = !self.diagnostics_open;
                    }
                    ui.add_space(2.0);

                    if errors > 0 {
                        badge(
                            ui,
                            &format!("{errors} error{}", if errors == 1 { "" } else { "s" }),
                            ERROR,
                            with_alpha(ERROR, 26),
                            Some(with_alpha(ERROR, 72)),
                        );
                    }
                    if warnings > 0 {
                        badge(
                            ui,
                            &format!("{warnings} warning{}", if warnings == 1 { "" } else { "s" }),
                            WARNING,
                            with_alpha(WARNING, 24),
                            Some(with_alpha(WARNING, 70)),
                        );
                    }
                    if infos > 0 {
                        badge(
                            ui,
                            &format!("{infos} info"),
                            ACCENT_LIGHT,
                            with_alpha(ACCENT, 24),
                            Some(with_alpha(ACCENT, 65)),
                        );
                    }
                    if errors == 0 && warnings == 0 && infos == 0 && self.result.is_some() {
                        badge(
                            ui,
                            "All clear",
                            SUCCESS,
                            with_alpha(SUCCESS, 24),
                            Some(with_alpha(SUCCESS, 70)),
                        );
                    }

                    if open {
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if ui.available_width() > 300.0 {
                                let mk = |name: &str, count: usize| format!("{name} {count}");
                                let mut filter_btn = |ui: &mut egui::Ui,
                                                      filter: DiagFilter,
                                                      label: String,
                                                      count: usize| {
                                    let selected = self.diag_filter == filter;
                                    let style = if selected {
                                        BtnStyle::AccentSoft
                                    } else {
                                        BtnStyle::Ghost
                                    };
                                    if pill_button(ui, &label, None, style, 24.0).clicked() {
                                        self.diag_filter = filter;
                                    }
                                    let _ = count;
                                };
                                filter_btn(ui, DiagFilter::Info, mk("Info", infos), infos);
                                filter_btn(
                                    ui,
                                    DiagFilter::Warnings,
                                    mk("Warnings", warnings),
                                    warnings,
                                );
                                filter_btn(ui, DiagFilter::Errors, mk("Errors", errors), errors);
                                filter_btn(
                                    ui,
                                    DiagFilter::All,
                                    mk("All", all_diags.len()),
                                    all_diags.len(),
                                );
                            }
                        });
                    }
                });

                if !open {
                    return;
                }

                ui.add_space(6.0);
                if self.result.is_none() {
                    ui.label(
                        RichText::new("Analyzing source…")
                            .font(FontId::proportional(11.8))
                            .color(MUTED),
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
                    ui.label(
                        RichText::new(
                            "No diagnostics match this filter. A clean report does not prove runtime correctness in Roblox.",
                        )
                        .font(FontId::proportional(11.8))
                        .color(MUTED),
                    );
                    return;
                }

                ScrollArea::vertical()
                    .id_salt("diagnostics_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (idx, diag) in filtered {
                            let expanded = self.expanded_diag == Some(idx);
                            let sev_color = match diag.severity {
                                Severity::Error => ERROR,
                                Severity::Warning => WARNING,
                                Severity::Info => ACCENT_LIGHT,
                            };
                            let loc = diag
                                .line
                                .map(|l| format!("line {l}"))
                                .unwrap_or_else(|| "document".to_owned());
                            let frame = egui::Frame::new()
                                .fill(if expanded { SURFACE } else { CANVAS_BG })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if expanded {
                                        with_alpha(sev_color, 110)
                                    } else {
                                        BORDER_SOFT
                                    },
                                ))
                                .corner_radius(9.0)
                                .inner_margin(Margin { left: 12, right: 12, top: 8, bottom: 8 });
                            let frame_resp = frame.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    let (dr, _) =
                                        ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dr.center(),
                                        6.5,
                                        with_alpha(sev_color, 42),
                                    );
                                    ui.painter().circle_filled(dr.center(), 3.0, sev_color);
                                    ui.label(
                                        RichText::new(&diag.title)
                                            .font(font_semibold(12.2))
                                            .color(TEXT),
                                    );
                                    badge(
                                        ui,
                                        &loc,
                                        MUTED,
                                        with_alpha(SURFACE, 220),
                                        Some(BORDER_SOFT),
                                    );
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (cr, _) = ui.allocate_exact_size(
                                            Vec2::splat(16.0),
                                            Sense::hover(),
                                        );
                                        paint_icon(
                                            ui.painter(),
                                            if expanded {
                                                Icon::ChevronDown
                                            } else {
                                                Icon::ChevronRight
                                            },
                                            cr.center(),
                                            FAINT,
                                            11.0,
                                        );
                                        let meta = format!(
                                            "{}  ·  {}",
                                            diag.source.label(),
                                            diag.confidence.label()
                                        );
                                        if ui.available_width() > meta.len() as f32 * 6.2 {
                                            ui.label(
                                                RichText::new(meta)
                                                    .font(FontId::proportional(10.5))
                                                    .color(FAINT),
                                            );
                                        }
                                    });
                                });
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(&diag.message)
                                        .font(FontId::proportional(11.8))
                                        .color(MUTED),
                                );

                                if expanded {
                                    ui.add_space(7.0);
                                    egui::Frame::new()
                                        .fill(PANEL_DEEP)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
                                        .corner_radius(8.0)
                                        .inner_margin(Margin {
                                            left: 11,
                                            right: 11,
                                            top: 9,
                                            bottom: 9,
                                        })
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            diag_section(ui, "WHY", &diag.explanation, TEXT);
                                            ui.add_space(5.0);
                                            diag_section(
                                                ui,
                                                "SUGGESTED INVESTIGATION",
                                                &diag.suggestion,
                                                Color32::from_rgb(176, 236, 218),
                                            );
                                            ui.add_space(6.0);
                                            diag_inline(
                                                ui,
                                                "EVIDENCE",
                                                &ellipsize(&diag.evidence, 140),
                                            );
                                            diag_inline(
                                                ui,
                                                "DETAIL",
                                                &ellipsize(&diag.technical_detail, 160),
                                            );
                                        });
                                }
                            });

                            if frame_resp
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.expanded_diag = if expanded { None } else { Some(idx) };
                                self.pending_selection = Some(diag.span.clone());
                                if let Some(fid) = diag.cfg_function {
                                    self.selected_function = fid;
                                    self.flow_camera.needs_fit = true;
                                }
                                if let (Some(fid), Some(nid)) = (diag.cfg_function, diag.cfg_node)
                                {
                                    self.selected_cfg_node = Some((fid, nid));
                                }
                            }
                        }
                    });
            });
    }
}

fn diag_section(ui: &mut egui::Ui, label: &str, text: &str, color: Color32) {
    ui.label(RichText::new(label).font(font_semibold(9.2)).color(FAINT));
    ui.label(
        RichText::new(text)
            .font(FontId::proportional(11.8))
            .color(color),
    );
}

fn diag_inline(ui: &mut egui::Ui, label: &str, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(label).font(font_semibold(9.2)).color(FAINT));
        ui.label(RichText::new(text).font(font_mono(10.3)).color(MUTED));
    });
}

fn cfg_kind_style(kind: CfgNodeKind) -> (Color32, &'static str, bool) {
    match kind {
        CfgNodeKind::Start => (SUCCESS, "START", true),
        CfgNodeKind::Exit => (ERROR, "EXIT", true),
        CfgNodeKind::Statement => (Color32::from_rgb(122, 150, 196), "STATEMENT", false),
        CfgNodeKind::Condition => (ACCENT, "DECISION", false),
        CfgNodeKind::LoopHeader => (WARNING, "LOOP", false),
        CfgNodeKind::Call => (CYAN, "CALL", false),
        CfgNodeKind::Return => (ERROR, "RETURN", false),
        CfgNodeKind::Break => (WARNING, "BREAK", false),
        CfgNodeKind::Continue => (WARNING, "CONTINUE", false),
    }
}

fn map_kind_style(kind: MapNodeKind, resolved_require: bool) -> (Color32, &'static str, bool) {
    match kind {
        MapNodeKind::File => (ACCENT, "FILE", true),
        MapNodeKind::Section => (Color32::from_rgb(122, 146, 182), "SECTION", false),
        MapNodeKind::Function => (SUCCESS, "FUNCTION", false),
        MapNodeKind::TypeAlias => (WALKTHROUGH, "TYPE", false),
        MapNodeKind::Variable => (Color32::from_rgb(126, 174, 240), "VARIABLE", false),
        MapNodeKind::Require if resolved_require => (SUCCESS, "REQUIRE", false),
        MapNodeKind::Require => (WARNING, "REQUIRE", false),
        MapNodeKind::ExternalGlobal => (MUTED, "GLOBAL", false),
        MapNodeKind::EventConnection => (ROSE, "EVENT", false),
    }
}

fn draw_empty_state(ui: &mut egui::Ui, icon: Icon, title: &str, body: &str) {
    let rect = ui.available_rect_before_wrap();
    let painter = ui.painter();
    let c = rect.center();
    let icon_center = Pos2::new(c.x, c.y - 30.0);
    painter.circle_filled(icon_center, 26.0, with_alpha(SURFACE, 210));
    painter.circle_stroke(icon_center, 26.0, Stroke::new(1.0_f32, BORDER));
    paint_icon(painter, icon, icon_center, ACCENT_LIGHT, 20.0);
    painter.text(
        Pos2::new(c.x, c.y + 12.0),
        Align2::CENTER_CENTER,
        title,
        font_semibold(14.0),
        TEXT,
    );
    painter.text(
        Pos2::new(c.x, c.y + 32.0),
        Align2::CENTER_CENTER,
        body,
        FontId::proportional(11.8),
        MUTED,
    );
}

fn paint_canvas_stat(painter: &egui::Painter, rect: Rect, text: &str) {
    let galley = painter.layout_no_wrap(text.to_owned(), font_mono(10.0), MUTED);
    let size = Vec2::new(galley.size().x + 18.0, galley.size().y + 9.0);
    let chip = Rect::from_center_size(
        Pos2::new(
            rect.right() - 11.0 - size.x * 0.5,
            rect.bottom() - 10.0 - size.y * 0.5,
        ),
        size,
    );
    painter.rect_filled(chip, 7.0, with_alpha(PANEL_DEEP, 232));
    painter.rect_stroke(
        chip,
        7.0,
        Stroke::new(1.0_f32, BORDER_SOFT),
        StrokeKind::Inside,
    );
    painter.galley(chip.center() - galley.size() * 0.5, galley, MUTED);
}

fn byte_range_to_char_range(source: &str, bytes: &Range<usize>) -> Range<usize> {
    let start = source
        .char_indices()
        .take_while(|(byte, _)| *byte < bytes.start)
        .count();
    let end = source
        .char_indices()
        .take_while(|(byte, _)| *byte < bytes.end)
        .count();
    start..end
}

fn char_index_to_byte_offset(source: &str, char_idx: usize) -> usize {
    source
        .char_indices()
        .nth(char_idx)
        .map(|(byte, _)| byte)
        .unwrap_or(source.len())
}

#[cfg(test)]
mod tests {
    use super::{byte_range_to_char_range, char_index_to_byte_offset};

    #[test]
    fn converts_utf8_byte_spans_to_editor_character_indices() {
        let source = "A雪\nx";
        let range = source.find('x').unwrap()..source.len();

        assert_eq!(byte_range_to_char_range(source, &range), 3..4);
        assert_eq!(
            char_index_to_byte_offset(source, 3),
            source.find('x').unwrap()
        );
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Luau Visual Analyzer")
            .with_inner_size(Vec2::new(1220.0, 820.0))
            .with_min_inner_size(Vec2::new(460.0, 560.0)),
        ..Default::default()
    };

    eframe::run_native(
        "Luau Visual Analyzer",
        options,
        Box::new(|creation_context| Ok(Box::new(AnalyzerApp::new(creation_context)))),
    )
}
