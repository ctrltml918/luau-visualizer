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
    self, Align, Align2, Color32, CursorIcon, FontId, Key, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand,
    WindowLevel,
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
#[allow(unused_imports)]
use ui::{
    ACCENT_LIGHT, AMBER, AMBER_BG, AMBER_BORDER, AMBER_SOFT, AMBER_TEXT, BG, BLUE, BORDER, BORDER_DARK,
    BORDER_SOFT, BORDER_STRONG, BtnStyle, CANVAS_BG, CYAN, CYAN_BG, CYAN_BRIGHT, CYAN_DIM,
    EDITOR_BG, EDITOR_INNER, ERROR, FAINT, GREEN_BG, GREEN_BORDER, HEADER_BG, Icon, LIME, LIME_BG,
    LIME_BRIGHT, LIME_DEEP, MUTED, PANEL, PANEL_DEEP, PANEL_SOFT, PANEL_TOP, RED, RED_BG,
    RED_BORDER, RED_BRIGHT, ROSE, SKY, SUCCESS, SURFACE, SURFACE_ACTIVE, SURFACE_HOVER,
    SURFACE_TOP, TEXT, WALKTHROUGH, WALKTHROUGH_LIGHT, WALK_BG, WARNING, WARNING_SOFT,
    WARNING_TEXT, with_alpha,
};
#[allow(unused_imports)]
use ui::{
    CardVisual, WorkspaceTab as ViewTab, badge, badge_sized, cubic_point, draw_dot_grid, draw_logo,
    edge_label_chip, ellipsize, file_row, font_bold, font_display, font_mono, font_regular,
    font_semibold, highlight_luau, icon_button, legend_item, mix, paint_arrow_head, paint_card_node,
    paint_chip, paint_corner_brackets, paint_curve, paint_dashed_curve, paint_icon, paint_panel_box,
    paint_surface_box, paint_text_tracked, pill_button, segmented_tabs, spinner, status_dot,
    switch_chip, toolbar_sep,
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
    settings_open: bool,
    settings_just_toggled: bool,
    gear_rect: Rect,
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
                12.4,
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
            settings_open: false,
            settings_just_toggled: false,
            gear_rect: Rect::NOTHING,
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

        if self.show_project_tree {
            self.draw_project_tree(ctx, is_wide);
        }

        if is_wide {
            egui::SidePanel::left("source_side_panel")
                .resizable(true)
                .default_width((screen_w * 0.425).clamp(380.0, 660.0))
                .max_width((screen_w - 360.0).max(320.0))
                .min_width(300.0)
                .frame(
                    egui::Frame::new().fill(BG).inner_margin(Margin {
                        left: 18,
                        right: 6,
                        top: 0,
                        bottom: 12,
                    }),
                )
                .show(ctx, |ui| {
                    let full = ui.available_rect_before_wrap();
                    ui.expand_to_include_rect(full);
                    self.draw_source_pane(ui);
                });

            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin {
                    left: 6,
                    right: 18,
                    top: 0,
                    bottom: 12,
                }))
                .show(ctx, |ui| {
                    self.draw_workspace_panel(ui, true);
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
                        ViewTab::Flow | ViewTab::Map => self.draw_workspace_panel(ui, false),
                    }
                });
        }

        self.draw_settings_menu(ctx);
    }
}

impl AnalyzerApp {
    fn draw_header(&mut self, ctx: &egui::Context) {
        let compact = ctx.screen_rect().width() < 720.0;
        let mut gear_clicked = false;
        let mut gear_rect = Rect::NOTHING;

        egui::TopBottomPanel::top("app_header")
            .exact_height(70.0)
            .frame(egui::Frame::new().fill(HEADER_BG).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let painter = ui.painter().clone();

                // Fine diagonal hatch texture across the header strip.
                let hatch = Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 3));
                let step = 7.0_f32;
                let mut x = full.left() - full.height();
                while x < full.right() {
                    painter.line_segment(
                        [
                            Pos2::new(x, full.bottom()),
                            Pos2::new(x + full.height(), full.top()),
                        ],
                        hatch,
                    );
                    x += step;
                }
                // Slight vignette at the very top.
                painter.rect_filled(
                    Rect::from_min_max(full.left_top(), Pos2::new(full.right(), full.top() + 16.0)),
                    0.0,
                    Color32::from_black_alpha(36),
                );
                painter.hline(
                    full.x_range(),
                    full.bottom() - 0.5,
                    Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 37)),
                );

                let content = full.shrink2(Vec2::new(18.0, 0.0));
                let row_h = 34.0_f32;
                let row = Rect::from_min_size(
                    Pos2::new(content.left(), full.center().y - row_h * 0.5),
                    Vec2::new(content.width(), row_h),
                );
                let logo_rect = Rect::from_min_size(row.min, Vec2::splat(34.0));
                draw_logo(&painter, logo_rect);

                let title_x = logo_rect.right() + 13.0;
                if compact {
                    paint_text_tracked(
                        &painter,
                        Pos2::new(title_x, row.center().y + 0.5),
                        Align2::LEFT_CENTER,
                        "LUAU VISUAL ANALYZER",
                        font_display(20.0),
                        Color32::from_rgb(244, 244, 241),
                        0.4,
                    );
                } else {
                    paint_text_tracked(
                        &painter,
                        Pos2::new(title_x, row.center().y + 1.0),
                        Align2::LEFT_CENTER,
                        "LUAU VISUAL ANALYZER",
                        font_display(26.5),
                        Color32::from_rgb(244, 244, 241),
                        0.45,
                    );
                }

                // Gear button at the far right.
                let gear_size = 34.0_f32;
                let gear = Rect::from_min_size(
                    Pos2::new(row.right() - gear_size, row.top()),
                    Vec2::splat(gear_size),
                );
                let gear_resp = ui.interact(gear, ui.id().with("settings_gear"), Sense::click());
                let hovered = gear_resp.hovered();
                let pressed = gear_resp.is_pointer_button_down_on();
                let (top, bottom, border) = if self.settings_open || pressed {
                    (
                        Color32::from_rgb(44, 44, 42),
                        Color32::from_rgb(32, 32, 31),
                        Color32::from_rgb(14, 14, 14),
                    )
                } else if hovered {
                    (
                        Color32::from_rgb(66, 66, 63),
                        Color32::from_rgb(44, 44, 42),
                        Color32::from_rgb(16, 16, 15),
                    )
                } else {
                    (
                        Color32::from_rgb(56, 56, 54),
                        Color32::from_rgb(35, 35, 34),
                        Color32::from_rgb(12, 12, 12),
                    )
                };
                paint_surface_box(
                    &painter,
                    gear,
                    6.0,
                    top,
                    bottom,
                    border,
                    Some(ui::button_shadow()),
                );
                paint_icon(
                    &painter,
                    Icon::Gear,
                    gear.center(),
                    if self.settings_open {
                        LIME
                    } else {
                        Color32::from_rgb(184, 184, 178)
                    },
                    17.0,
                );
                if gear_resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Settings")
                    .clicked()
                {
                    gear_clicked = true;
                }
                gear_rect = gear;
            });

        self.gear_rect = gear_rect;
        if gear_clicked {
            self.settings_open = !self.settings_open;
            self.settings_just_toggled = true;
        }
    }

    fn draw_settings_menu(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            self.settings_just_toggled = false;
            return;
        }

        let lines = self.source.split('\n').count().max(1);
        let (stmts, fns) = match &self.result {
            Some(r) => (r.statement_count, r.functions.len().saturating_sub(1)),
            None => (0, 0),
        };
        let menu_w = 316.0_f32;
        let pos = Pos2::new(
            (self.gear_rect.right() - menu_w).max(10.0),
            self.gear_rect.bottom() + 17.0,
        );
        let typecheck_found = self.luau_analyze_bin.is_some();
        let external_count = self.external_diagnostics.len();

        let area = egui::Area::new(egui::Id::new("settings_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(26, 26, 25))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(68, 68, 64)))
                    .corner_radius(10.0)
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 26,
                        spread: 0,
                        color: Color32::from_black_alpha(180),
                    })
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(menu_w - 28.0);
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

                        ui.label(RichText::new("SETTINGS").font(font_display(17.0)).color(TEXT));
                        ui.add(egui::Separator::default().spacing(1.0));

                        let section = |ui: &mut egui::Ui, text: &str| {
                            ui.add_space(1.0);
                            ui.label(
                                RichText::new(text)
                                    .font(font_semibold(9.4))
                                    .color(FAINT),
                            );
                        };

                        section(ui, "SESSION");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if pill_button(ui, "Save session", None, BtnStyle::Secondary, 30.0)
                                .on_hover_text("Store the current source and preferences locally")
                                .clicked()
                            {
                                self.save_local_session();
                            }
                            if pill_button(ui, "Clear saved", None, BtnStyle::Ghost, 30.0)
                                .on_hover_text("Forget the saved local session")
                                .clicked()
                            {
                                self.clear_local_session();
                            }
                        });

                        section(ui, "TYPECHECK");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if pill_button(
                                ui,
                                "Run typecheck",
                                Some(Icon::Check),
                                BtnStyle::Secondary,
                                30.0,
                            )
                            .on_hover_text("Run the official luau-analyze type and lint check")
                            .clicked()
                            {
                                self.run_external_typecheck();
                            }
                            if external_count > 0 {
                                badge(
                                    ui,
                                    &format!("+{external_count}"),
                                    CYAN_BRIGHT,
                                    with_alpha(CYAN, 30),
                                    Some(with_alpha(CYAN, 90)),
                                );
                            }
                        });
                        ui.label(
                            RichText::new(if typecheck_found {
                                "luau-analyze CLI detected on PATH"
                            } else {
                                "luau-analyze CLI not found on PATH (optional)"
                            })
                            .font(font_regular(10.5))
                            .color(FAINT),
                        );

                        section(ui, "PROJECT");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if pill_button(
                                ui,
                                "Open folder…",
                                Some(Icon::Folder),
                                BtnStyle::Secondary,
                                30.0,
                            )
                            .on_hover_text("Open a project folder for require resolution")
                            .clicked()
                            {
                                self.open_project_folder();
                            }
                            if self.project.is_some()
                                && switch_chip(ui, "Explorer", self.show_project_tree, 30.0)
                                    .on_hover_text("Toggle the project file explorer")
                                    .clicked()
                            {
                                self.show_project_tree = !self.show_project_tree;
                            }
                        });

                        section(ui, "WINDOW & EDITOR");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if switch_chip(ui, "Always on top", self.always_on_top, 30.0)
                                .on_hover_text("Keep this window above Roblox Studio")
                                .clicked()
                            {
                                self.always_on_top = !self.always_on_top;
                                let level = if self.always_on_top {
                                    WindowLevel::AlwaysOnTop
                                } else {
                                    WindowLevel::Normal
                                };
                                ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                            }
                            if switch_chip(ui, "Auto", self.auto_analyze, 30.0)
                                .on_hover_text("Re-analyze automatically while typing")
                                .clicked()
                            {
                                self.auto_analyze = !self.auto_analyze;
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                RichText::new("Code font size")
                                    .font(font_regular(11.5))
                                    .color(MUTED),
                            );
                            ui.scope(|ui| {
                                let v = &mut ui.style_mut().visuals.widgets;
                                for w in [
                                    &mut v.inactive,
                                    &mut v.hovered,
                                    &mut v.active,
                                ] {
                                    w.bg_fill = Color32::from_rgb(58, 58, 55);
                                    w.bg_stroke = Stroke::NONE;
                                }
                                v.inactive.fg_stroke.color = Color32::from_rgb(190, 190, 184);
                                v.hovered.fg_stroke.color = LIME;
                                v.active.fg_stroke.color = LIME;
                                ui.spacing_mut().slider_width = 112.0;
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.code_font_size,
                                        11.0..=20.0,
                                    )
                                    .show_value(true)
                                    .fixed_decimals(0),
                                );
                            });
                        });

                        ui.add(egui::Separator::default().spacing(1.0));
                        ui.label(
                            RichText::new(format!(
                                "{lines} lines  ·  {fns} functions  ·  {stmts} statements"
                            ))
                            .font(font_regular(11.0))
                            .color(MUTED),
                        );
                        ui.label(
                            RichText::new("Ctrl+Enter analyze  ·  F fit graph  ·  Esc clear selection")
                                .font(font_regular(10.0))
                                .color(FAINT),
                        );
                    });
            });

        if !self.settings_just_toggled {
            let menu_rect = area.response.rect;
            let escape = ctx.input(|i| i.key_pressed(Key::Escape));
            let clicked_outside = ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !menu_rect.contains(p) && !self.gear_rect.contains(p))
            });
            if escape || clicked_outside {
                self.settings_open = false;
            }
        }
        self.settings_just_toggled = false;
    }

    fn draw_status_pill(&mut self, ui: &mut Ui) {
        let busy = self.analyzing || self.pending_analyze_at.is_some();
        let (text, fg, bg, border) = if busy {
            (
                "Analyzing…".to_owned(),
                AMBER_TEXT,
                Color32::from_rgb(42, 35, 22),
                Color32::from_rgb(96, 78, 44),
            )
        } else {
            match &self.result {
                Some(r) if r.error_count() > 0 => {
                    let e = r.error_count();
                    let w = r.warning_count();
                    let mut parts = vec![format!("{e} error{}", if e == 1 { "" } else { "s" })];
                    if w > 0 {
                        parts.push(format!("{w} warning{}", if w == 1 { "" } else { "s" }));
                    }
                    (
                        parts.join(" · "),
                        Color32::from_rgb(255, 166, 160),
                        RED_BG,
                        RED_BORDER,
                    )
                }
                Some(r) if r.warning_count() > 0 => {
                    let w = r.warning_count();
                    (
                        format!("Parsed OK · {w} warning{}", if w == 1 { "" } else { "s" }),
                        Color32::from_rgb(233, 184, 98),
                        Color32::from_rgb(54, 41, 24),
                        Color32::from_rgb(112, 86, 42),
                    )
                }
                Some(_) => (
                    "Parsed OK · clean".to_owned(),
                    Color32::from_rgb(150, 222, 184),
                    GREEN_BG,
                    GREEN_BORDER,
                ),
                None => (
                    "Awaiting analysis".to_owned(),
                    MUTED,
                    Color32::from_rgb(34, 34, 33),
                    BORDER,
                ),
            }
        };

        let font = font_semibold(12.3);
        let galley = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), Color32::WHITE);
        let pad_l = if busy { 13.0 } else { 13.0 };
        let width = pad_l + galley.size().x + 13.0;
        let h = 29.0_f32;
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 6.5, bg);
        p.rect_stroke(
            rect,
            6.5,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        p.line_segment(
            [
                Pos2::new(rect.left() + 6.0, rect.top() + 1.3),
                Pos2::new(rect.right() - 6.0, rect.top() + 1.3),
            ],
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 13)),
        );
        if busy {
            let c = Pos2::new(rect.left() + pad_l + 4.0, rect.center().y);
            let time = ui.ctx().input(|i| i.time) as f32;
            let start = time * 5.0;
            let mut prev: Option<Pos2> = None;
            for step in 0..=12 {
                let t = start + step as f32 / 12.0 * std::f32::consts::TAU * 0.75;
                let pt = c + Vec2::new(t.cos(), t.sin()) * 4.0;
                if let Some(pr) = prev {
                    p.line_segment([pr, pt], Stroke::new(1.5_f32, fg));
                }
                prev = Some(pt);
            }
            p.text(
                Pos2::new(rect.left() + pad_l + 13.0, rect.center().y + 0.3),
                Align2::LEFT_CENTER,
                &text,
                font,
                fg,
            );
        } else {
            p.text(
                Pos2::new(rect.left() + pad_l, rect.center().y + 0.3),
                Align2::LEFT_CENTER,
                &text,
                font,
                fg,
            );
        }
        let tip = self.status.clone();
        response.on_hover_text(tip);
    }

    fn draw_action_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("action_bar")
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin {
                left: 18,
                right: 18,
                top: 15,
                bottom: 12,
            }))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(31, 31, 30))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(58, 58, 55)))
                    .corner_radius(8.0)
                    .shadow(ui::panel_shadow())
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        top: 11,
                        bottom: 11,
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(9.0, 8.0);
                            let h = 34.0_f32;

                            if pill_button(ui, "Paste", Some(Icon::Clipboard), BtnStyle::Primary, h)
                                .on_hover_text("Paste Luau source from the clipboard")
                                .clicked()
                            {
                                self.paste();
                            }
                            if pill_button(ui, "Open", Some(Icon::File), BtnStyle::Secondary, h)
                                .on_hover_text("Open a .luau or .lua file")
                                .clicked()
                            {
                                self.open_file();
                            }
                            if pill_button(ui, "Folder", Some(Icon::Folder), BtnStyle::Secondary, h)
                                .on_hover_text("Open a project folder for require resolution")
                                .clicked()
                            {
                                self.open_project_folder();
                            }
                            ui.add_space(2.0);
                            if pill_button(ui, "Analyze", Some(Icon::Key), BtnStyle::Lime, h)
                                .on_hover_text("Analyze now (Ctrl+Enter)")
                                .clicked()
                            {
                                self.schedule_analyze(true);
                            }
                            if switch_chip(ui, "Auto", self.auto_analyze, h)
                                .on_hover_text("Re-analyze automatically while typing")
                                .clicked()
                            {
                                self.auto_analyze = !self.auto_analyze;
                            }
                            ui.add_space(4.0);
                            self.draw_status_pill(ui);
                        });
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
        let avail = ui.available_rect_before_wrap();
        if avail.width() < 80.0 || avail.height() < 140.0 {
            return;
        }
        let overhang = 16.0_f32;
        let panel = Rect::from_min_max(
            Pos2::new(avail.left(), avail.top() + overhang),
            avail.right_bottom(),
        );
        if panel.height() < 90.0 {
            return;
        }
        let painter = ui.painter().clone();

        // ---- Panel body ----
        paint_surface_box(
            &painter,
            panel,
            10.0,
            Color32::from_rgb(31, 31, 30),
            Color32::from_rgb(25, 25, 24),
            Color32::from_rgb(52, 52, 49),
            Some(ui::panel_shadow()),
        );

        // ---- Overhanging file tab ----
        let file_name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_owned())
            .unwrap_or_else(|| "scratch.luau".to_owned());
        let display_name = ellipsize(&file_name.to_uppercase(), 24);
        let tab_font = font_display(16.5);
        let tab_text_w = painter
            .layout_no_wrap(display_name.clone(), tab_font.clone(), Color32::WHITE)
            .size()
            .x;
        let tab_h = 34.0_f32;
        let tab_left = panel.left() + 3.0;
        let tab_top = panel.top() - overhang;
        let tab_right = (tab_left + 15.0 + 14.0 + 8.0 + tab_text_w + 24.0)
            .min(panel.left() + panel.width() * 0.62);
        let tab = Rect::from_min_max(
            Pos2::new(tab_left, tab_top),
            Pos2::new(tab_right, tab_top + tab_h),
        );
        let slant = 18.0_f32;
        let tl = tab.left();
        let tr = tab.right();
        let tt = tab.top();
        let tb = tab.bottom();
        let tab_poly = vec![
            Pos2::new(tl, tb),
            Pos2::new(tl, tt + 5.0),
            Pos2::new(tl + 1.5, tt + 2.0),
            Pos2::new(tl + 4.5, tt),
            Pos2::new(tr - slant, tt),
            Pos2::new(tr - slant + 2.0, tt + 1.2),
            Pos2::new(tr, tb),
        ];
        // soft drop shadow under the tab
        painter.add(
            egui::epaint::Shadow {
                offset: [0, 3],
                blur: 8,
                spread: 0,
                color: Color32::from_black_alpha(130),
            }
            .as_shape(tab.shrink2(Vec2::new(2.0, 0.0)), 3.0),
        );
        painter.add(egui::Shape::convex_polygon(
            tab_poly.clone(),
            Color32::from_rgb(38, 38, 36),
            Stroke::NONE,
        ));
        // lower gradient half
        let mid_y = tt + tab_h * 0.48;
        let lower = vec![
            Pos2::new(tl, tb),
            Pos2::new(tl, mid_y),
            Pos2::new(tr - slant * 0.52, mid_y),
            Pos2::new(tr, tb),
        ];
        painter.add(egui::Shape::convex_polygon(
            lower,
            Color32::from_rgb(21, 21, 20),
            Stroke::NONE,
        ));
        // outline
        painter.add(egui::Shape::closed_line(
            tab_poly,
            Stroke::new(1.0_f32, Color32::from_rgb(9, 9, 9)),
        ));
        // top gloss
        painter.line_segment(
            [
                Pos2::new(tl + 5.0, tt + 1.3),
                Pos2::new(tr - slant - 1.0, tt + 1.3),
            ],
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 34)),
        );
        // torn-tape decoration near the slanted edge
        let tape_shift = (tab_text_w - 36.0).clamp(0.0, 140.0);
        let tape_x = tab.left() + 44.0 + tape_shift;
        painter.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(tape_x, tt + 5.5),
                Pos2::new(tape_x + 15.0, tt + 5.5),
                Pos2::new(tape_x + 26.0, tt + 12.5),
                Pos2::new(tape_x + 11.0, tt + 12.5),
            ],
            Color32::from_rgb(62, 62, 58),
            Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(tape_x + 6.0, tt + 8.5),
                Pos2::new(tape_x + 20.0, tt + 8.5),
                Pos2::new(tape_x + 27.0, tt + 13.5),
                Pos2::new(tape_x + 13.0, tt + 13.5),
            ],
            Color32::from_rgb(86, 86, 80),
            Stroke::NONE,
        ));
        // cyan code glyph + label
        paint_icon(
            &painter,
            Icon::Code,
            Pos2::new(tl + 15.0 + 6.0, tt + tab_h * 0.5),
            Color32::from_rgb(94, 204, 228),
            14.0,
        );
        paint_text_tracked(
            &painter,
            Pos2::new(tl + 15.0 + 14.0 + 8.0, tt + tab_h * 0.5 + 0.8),
            Align2::LEFT_CENTER,
            &display_name,
            tab_font,
            Color32::from_rgb(240, 240, 236),
            0.55,
        );

        // ---- Context chip (Roblox · workspace) ----
        let globals = self
            .result
            .as_ref()
            .map(|r| r.roblox_globals_used.clone())
            .unwrap_or_default();
        let chip_text = if globals.is_empty() {
            "Standalone Luau".to_owned()
        } else if globals.len() <= 2 {
            format!("Roblox · {}", globals.join(", "))
        } else {
            format!("Roblox · {} +{}", globals[0], globals.len() - 1)
        };
        let chip_font = font_semibold(11.0);
        let chip_text_w = painter
            .layout_no_wrap(chip_text.clone(), chip_font.clone(), Color32::WHITE)
            .size()
            .x;
        let chip_w = 12.0 + 8.0 + 6.0 + chip_text_w + 13.0;
        let chip_h = 24.0_f32;
        let chip_rect = Rect::from_min_size(
            Pos2::new(panel.right() - 12.0 - chip_w, panel.top() + 5.0),
            Vec2::new(chip_w, chip_h),
        );
        if chip_rect.left() > tab.right() + 8.0 {
            painter.rect_filled(chip_rect, chip_h * 0.5, Color32::from_rgb(21, 21, 21));
            painter.rect_stroke(
                chip_rect,
                chip_h * 0.5,
                Stroke::new(1.0_f32, Color32::from_rgb(47, 47, 45)),
                StrokeKind::Inside,
            );
            let dot = Pos2::new(chip_rect.left() + 12.0 + 4.0, chip_rect.center().y);
            painter.circle_filled(dot, 7.0, with_alpha(BLUE, 46));
            painter.circle_filled(dot, 3.3, Color32::from_rgb(126, 208, 246));
            painter.text(
                Pos2::new(chip_rect.left() + 12.0 + 8.0 + 6.0, chip_rect.center().y + 0.3),
                Align2::LEFT_CENTER,
                &chip_text,
                chip_font,
                Color32::from_rgb(164, 164, 160),
            );
        }

        // ---- Editor inset ----
        let editor_rect = Rect::from_min_max(
            Pos2::new(panel.left() + 14.0, panel.top() + 42.0),
            Pos2::new(panel.right() - 14.0, panel.bottom() - 14.0),
        );
        if editor_rect.height() < 40.0 || editor_rect.width() < 60.0 {
            return;
        }
        painter.rect_filled(editor_rect, 8.0, Color32::from_rgb(18, 18, 18));
        painter.rect_stroke(
            editor_rect,
            8.0,
            Stroke::new(1.0_f32, Color32::from_rgb(46, 46, 43)),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                Pos2::new(editor_rect.left() + 8.0, editor_rect.top() + 1.2),
                Pos2::new(editor_rect.right() - 8.0, editor_rect.top() + 1.2),
            ],
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 7)),
        );
        // Dot-matrix ornament in the top-right corner.
        for row in 0..4 {
            for col in 0..6 {
                let alpha = (104 - col * 10 - row * 7).clamp(20, 100) as u8;
                let pos = Pos2::new(
                    editor_rect.right() - 19.0 - col as f32 * 7.0,
                    editor_rect.top() + 12.0 + row as f32 * 7.0,
                );
                painter.circle_filled(
                    pos,
                    1.15,
                    with_alpha(Color32::from_rgb(108, 112, 108), alpha),
                );
            }
        }

        // Acid-lime corner brackets on the panel corners.
        paint_corner_brackets(
            &painter,
            panel.shrink(0.5),
            LIME,
            15.0,
            3.6,
            true,
            true,
        );

        // ---- Code editor ----
        let line_count = self.source.split('\n').count().max(1);
        let gutter_text = (1..=line_count)
            .map(|n| format!("{n:>2}"))
            .collect::<Vec<_>>()
            .join("\n");
        let font_size = self.code_font_size;

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(editor_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(editor_rect.shrink(1.0));
        egui::Frame::new()
            .fill(Color32::TRANSPARENT)
            .inner_margin(Margin {
                left: 6,
                right: 8,
                top: 8,
                bottom: 8,
            })
            .show(&mut child, |ui| {
                ScrollArea::both()
                    .id_salt("source_editor_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&gutter_text)
                                        .font(font_mono(font_size))
                                        .color(Color32::from_rgb(96, 96, 91)),
                                )
                                .selectable(false),
                            );
                            ui.add_space(7.0);

                            let mut layouter = |ui: &egui::Ui, buffer: &str, _wrap_width: f32| {
                                let job = highlight_luau(buffer, font_size);
                                ui.fonts(|fonts| fonts.layout_job(job))
                            };
                            let mut output = egui::TextEdit::multiline(&mut self.source)
                                .id(egui::Id::new("luau_source_editor"))
                                .font(font_mono(font_size))
                                .text_color(Color32::from_rgb(233, 233, 230))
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
                    });
            });
    }

    fn draw_workspace_panel(&mut self, ui: &mut egui::Ui, show_tabs: bool) {
        let panel = ui.available_rect_before_wrap();
        if panel.width() < 120.0 || panel.height() < 120.0 {
            return;
        }
        let painter = ui.painter().clone();
        paint_surface_box(
            &painter,
            panel,
            10.0,
            Color32::from_rgb(32, 32, 31),
            Color32::from_rgb(25, 25, 24),
            Color32::from_rgb(52, 52, 49),
            Some(ui::panel_shadow()),
        );
        let header_h = 46.0_f32;
        let header = Rect::from_min_size(panel.min, Vec2::new(panel.width(), header_h));
        painter.hline(
            panel.x_range(),
            header.bottom() - 0.5,
            Stroke::new(1.0_f32, Color32::from_rgb(44, 44, 42)),
        );

        let tab = if show_tabs {
            self.wide_right_tab
        } else {
            self.active_tab
        };
        let scope_name = self
            .result
            .as_ref()
            .and_then(|r| {
                r.functions
                    .iter()
                    .find(|f| f.function_id == self.selected_function)
                    .map(|f| f.name.clone())
            })
            .unwrap_or_else(|| "<script>".to_owned())
            .to_uppercase();
        let (title, icon) = match tab {
            ViewTab::Map => (format!("STRUCTURE MAP // {scope_name}"), Icon::Map),
            _ => (format!("FLOW TOPOLOGY // {scope_name}"), Icon::Flow),
        };
        let compact_header = panel.width() < 600.0;
        let icon_center = Pos2::new(panel.left() + 22.0, header.center().y);
        paint_icon(
            &painter,
            icon,
            icon_center,
            Color32::from_rgb(210, 210, 204),
            16.0,
        );
        let title_font = font_display(if compact_header { 15.5 } else { 17.5 });
        let char_w = title_font.size * 0.56;
        let title_avail = panel.width() - 56.0;
        let title_text = ellipsize(&title, ((title_avail.max(70.0)) / char_w) as usize);
        let title_rect = paint_text_tracked(
            &painter,
            Pos2::new(icon_center.x + 17.0, header.center().y + 0.6),
            Align2::LEFT_CENTER,
            &title_text,
            title_font,
            Color32::from_rgb(244, 244, 240),
            0.65,
        );

        if show_tabs {
            let tab_h = 28.0_f32;
            let pad = 3.0_f32;
            let font = font_display(14.0);
            let measure_tab = |label: &str| -> f32 {
                let tw = painter
                    .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
                    .size()
                    .x;
                9.0 + 13.0 + 6.0 + tw + 10.0
            };
            let flow_w = measure_tab("FLOW");
            let map_w = measure_tab("MAP");
            let container_w = pad * 2.0 + flow_w + 2.0 + map_w;
            let wanted_left = title_rect.right() + 16.0;
            let container_left = if wanted_left + container_w <= panel.right() - 12.0 {
                wanted_left
            } else {
                panel.right() - 12.0 - container_w
            };
            let container = Rect::from_min_size(
                Pos2::new(
                    container_left,
                    header.center().y - (tab_h + pad * 2.0) * 0.5,
                ),
                Vec2::new(container_w, tab_h + pad * 2.0),
            );
            painter.rect_filled(container, 7.0, Color32::from_rgb(27, 27, 26));
            painter.rect_stroke(
                container,
                7.0,
                Stroke::new(1.0_f32, Color32::from_rgb(54, 54, 51)),
                StrokeKind::Inside,
            );
            let flow_rect = Rect::from_min_size(
                Pos2::new(container.left() + pad, container.top() + pad),
                Vec2::new(flow_w, tab_h),
            );
            let map_rect = Rect::from_min_size(
                Pos2::new(flow_rect.right() + 2.0, container.top() + pad),
                Vec2::new(map_w, tab_h),
            );
            let mut clicked_tab: Option<ViewTab> = None;
            for (rect, tab_id, label, tab_icon, selected) in [
                (flow_rect, ViewTab::Flow, "FLOW", Icon::Flow, tab == ViewTab::Flow),
                (map_rect, ViewTab::Map, "MAP", Icon::Map, tab == ViewTab::Map),
            ] {
                let resp = ui.interact(rect, ui.id().with(("workspace_tab", label)), Sense::click());
                let hovered = resp.hovered();
                if selected {
                    paint_surface_box(
                        &painter,
                        rect,
                        5.0,
                        Color32::from_rgb(226, 251, 88),
                        Color32::from_rgb(190, 231, 24),
                        Color32::from_rgb(112, 140, 12),
                        Some(egui::epaint::Shadow {
                            offset: [0, 2],
                            blur: 5,
                            spread: 0,
                            color: Color32::from_black_alpha(110),
                        }),
                    );
                } else if hovered {
                    painter.rect_filled(rect, 5.0, Color32::from_rgb(46, 46, 44));
                }
                let fg = if selected {
                    Color32::from_rgb(16, 18, 4)
                } else if hovered {
                    TEXT
                } else {
                    Color32::from_rgb(160, 160, 155)
                };
                paint_icon(
                    &painter,
                    tab_icon,
                    Pos2::new(rect.left() + 9.0 + 6.5, rect.center().y),
                    fg,
                    13.0,
                );
                paint_text_tracked(
                    &painter,
                    Pos2::new(rect.left() + 9.0 + 13.0 + 6.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    font.clone(),
                    fg,
                    0.5,
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    clicked_tab = Some(tab_id);
                }
            }
            if let Some(t) = clicked_tab {
                self.wide_right_tab = t;
            }
        }

        let content_rect = Rect::from_min_max(
            Pos2::new(panel.left(), header.bottom()),
            panel.right_bottom(),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(content_rect);
        match tab {
            ViewTab::Map => self.draw_map_content(&mut child),
            _ => self.draw_flow_content(&mut child),
        }
    }

    fn draw_flow_content(&mut self, ui: &mut egui::Ui) {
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

        let mut area = ui.max_rect();
        area = Rect::from_min_max(
            Pos2::new(area.left() + 14.0, area.top() + 10.0),
            Pos2::new(area.right() - 14.0, area.bottom() - 14.0),
        );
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

        // Toolbar: function picker + canvas controls
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let (lr, _) = ui.allocate_exact_size(Vec2::new(66.0, 18.0), Sense::hover());
            paint_text_tracked(
                ui.painter(),
                Pos2::new(lr.left(), lr.center().y),
                Align2::LEFT_CENTER,
                "FUNCTION:",
                font_semibold(10.2),
                Color32::from_rgb(154, 154, 149),
                1.0,
            );
            let current_name = result
                .functions
                .iter()
                .find(|f| f.function_id == self.selected_function)
                .map(|f| f.name.as_str())
                .unwrap_or("<script>")
                .to_owned();

            ui.scope(|ui| {
                let v = &mut ui.style_mut().visuals.widgets;
                let dark = Color32::from_rgb(24, 24, 23);
                let edge = Color32::from_rgb(58, 58, 55);
                for w in [
                    &mut v.inactive,
                    &mut v.open,
                    &mut v.hovered,
                    &mut v.active,
                ] {
                    w.corner_radius = egui::CornerRadius::from(5.0);
                }
                v.inactive.bg_fill = dark;
                v.inactive.weak_bg_fill = dark;
                v.inactive.bg_stroke = Stroke::new(1.0_f32, edge);
                v.hovered.bg_fill = Color32::from_rgb(34, 34, 32);
                v.hovered.weak_bg_fill = Color32::from_rgb(34, 34, 32);
                v.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(82, 82, 76));
                v.active.bg_fill = Color32::from_rgb(38, 38, 36);
                v.active.weak_bg_fill = Color32::from_rgb(38, 38, 36);
                v.open.bg_fill = Color32::from_rgb(34, 34, 32);
                v.open.weak_bg_fill = Color32::from_rgb(34, 34, 32);
                ui.spacing_mut().button_padding = Vec2::new(10.0, 6.0);
                ui.spacing_mut().interact_size.y = 30.0;
                egui::ComboBox::from_id_salt("cfg_fn_selector")
                    .width(174.0)
                    .selected_text(
                        RichText::new(current_name)
                            .font(font_mono(12.0))
                            .color(Color32::from_rgb(236, 236, 232)),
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

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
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
                let (zr, _) = ui.allocate_exact_size(Vec2::new(42.0, 28.0), Sense::hover());
                ui.painter().text(
                    zr.center() + Vec2::new(0.0, 0.3),
                    Align2::CENTER_CENTER,
                    format!("{:.0}%", self.flow_camera.zoom * 100.0),
                    font_regular(11.2),
                    Color32::from_rgb(166, 166, 162),
                );
                if icon_button(ui, Icon::Minus, BtnStyle::Secondary, 28.0)
                    .on_hover_text("Zoom out")
                    .clicked()
                {
                    self.flow_camera.zoom = (self.flow_camera.zoom / 1.18).max(0.25);
                    self.flow_camera.needs_fit = false;
                }
                ui.add_space(4.0);

                let has_collapsed = self
                    .collapsed_headers
                    .iter()
                    .any(|(fid, _)| *fid == self.selected_function);
                if has_collapsed {
                    if pill_button(ui, "Expand all", None, BtnStyle::Ghost, 26.0).clicked() {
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
                        && pill_button(ui, "Collapse all", None, BtnStyle::Ghost, 26.0)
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
        ui.add_space(10.0);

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
        painter.rect_filled(rect, 8.0, Color32::from_rgb(17, 18, 17));
        draw_dot_grid(
            &painter,
            rect.shrink(1.0),
            self.flow_camera.pan,
            self.flow_camera.zoom,
        );
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.0_f32, Color32::from_rgb(44, 46, 44)),
            StrokeKind::Inside,
        );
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
                        CfgEdgeKind::Next => Color32::from_rgb(88, 152, 160),
                        CfgEdgeKind::True => Color32::from_rgb(118, 220, 170),
                        CfgEdgeKind::False => ERROR,
                        CfgEdgeKind::LoopEnter => LIME,
                        CfgEdgeKind::LoopExit => Color32::from_rgb(138, 138, 133),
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
            paint_canvas_hint(
                &canvas,
                rect,
                "Drag to pan  ·  Scroll to zoom  ·  Click node to inspect",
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

    fn draw_map_content(&mut self, ui: &mut egui::Ui) {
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

        let mut area = ui.max_rect();
        area = Rect::from_min_max(
            Pos2::new(area.left() + 14.0, area.top() + 10.0),
            Pos2::new(area.right() - 14.0, area.bottom() - 14.0),
        );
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
                legend_item(ui, "Contains", Color32::from_rgb(98, 106, 106), false);
                legend_item(ui, "Calls", CYAN, true);
                legend_item(ui, "Requires", AMBER, true);
                legend_item(ui, "Events", ROSE, true);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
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
                let (zr, _) = ui.allocate_exact_size(Vec2::new(42.0, 28.0), Sense::hover());
                ui.painter().text(
                    zr.center() + Vec2::new(0.0, 0.3),
                    Align2::CENTER_CENTER,
                    format!("{:.0}%", self.map_camera.zoom * 100.0),
                    font_regular(11.2),
                    Color32::from_rgb(166, 166, 162),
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
        ui.add_space(10.0);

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
        painter.rect_filled(rect, 8.0, Color32::from_rgb(17, 18, 17));
        draw_dot_grid(
            &painter,
            rect.shrink(1.0),
            self.map_camera.pan,
            self.map_camera.zoom,
        );
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.0_f32, Color32::from_rgb(44, 46, 44)),
            StrokeKind::Inside,
        );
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
                    MapEdgeKind::Calls => CYAN,
                    MapEdgeKind::Requires => AMBER,
                    MapEdgeKind::UsesGlobal => Color32::from_rgb(126, 158, 186),
                    MapEdgeKind::ConnectsEvent => ROSE,
                    MapEdgeKind::Contains => Color32::from_rgb(96, 104, 104),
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
            paint_canvas_hint(&canvas, rect, "Click a node to jump to its source");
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

    fn walkthrough_controls(&mut self, ui: &mut egui::Ui, result: &AnalysisResult) {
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
            self.sync_walkthrough_selection(result);
        }

        let choices = self.walkthrough.outgoing_choices(result);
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
                    self.walkthrough.step_edge(result, edge);
                    self.sync_walkthrough_selection(result);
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
            self.walkthrough.next_default(result);
            self.sync_walkthrough_selection(result);
        }

        if let Some((_, name)) = self.walkthrough.can_enter_call(result) {
            let label = format!("Enter {}", ellipsize(&name, 18));
            if pill_button(ui, &label, Some(Icon::Flow), BtnStyle::Violet, 28.0)
                .on_hover_text("Step into this call with its own call-stack frame")
                .clicked()
            {
                self.walkthrough.enter_call(result);
                self.sync_walkthrough_selection(result);
            }
        }

        if pill_button(ui, "Restart", None, BtnStyle::GhostStrong, 28.0).clicked() {
            self.walkthrough.restart(result, self.selected_function);
            self.sync_walkthrough_selection(result);
        }
        if pill_button(ui, "Exit", None, BtnStyle::Ghost, 28.0).clicked() {
            self.walkthrough.exit();
        }
    }

    fn walkthrough_controls_rtl(&mut self, ui: &mut egui::Ui, result: &AnalysisResult) {
        let mut do_exit = false;
        let mut do_restart = false;
        let mut do_enter = false;
        let mut clicked_choice: Option<usize> = None;
        let mut do_next = false;
        let mut do_back = false;

        if pill_button(ui, "Exit", None, BtnStyle::Ghost, 28.0).clicked() {
            do_exit = true;
        }
        if pill_button(ui, "Restart", None, BtnStyle::GhostStrong, 28.0).clicked() {
            do_restart = true;
        }
        if let Some((_, name)) = self.walkthrough.can_enter_call(result) {
            let label = format!("Enter {}", ellipsize(&name, 16));
            if pill_button(ui, &label, Some(Icon::Flow), BtnStyle::Violet, 28.0)
                .on_hover_text("Step into this call with its own call-stack frame")
                .clicked()
            {
                do_enter = true;
            }
        }
        let choices = self.walkthrough.outgoing_choices(result);
        if choices.len() > 1 {
            for (i, edge) in choices.iter().enumerate() {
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
                    clicked_choice = Some(i);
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
            do_next = true;
        }
        let back_resp = ui.add_enabled_ui(self.walkthrough.cursor > 0, |ui| {
            pill_button(
                ui,
                "Back",
                Some(Icon::ChevronLeft),
                BtnStyle::Secondary,
                28.0,
            )
        });
        if back_resp.inner.clicked() {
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

    fn draw_walkthrough_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
            paint_icon(ui.painter(), Icon::Sparkle, ir.center(), LIME, 13.0);
            ui.label(
                RichText::new("Walkthrough")
                    .font(font_semibold(11.6))
                    .color(LIME),
            );
            ui.label(
                RichText::new(ellipsize(&self.walkthrough.status_note, 90))
                    .font(font_regular(11.3))
                    .color(MUTED),
            )
            .on_hover_text(&self.walkthrough.status_note);
            if let Some(snap) = self.walkthrough.current() {
                badge_sized(
                    ui,
                    &format!("DEPTH {}", snap.call_stack.len() + 1),
                    LIME,
                    with_alpha(LIME, 26),
                    Some(with_alpha(LIME, 80)),
                    9.2,
                    18.0,
                );
                for (name, val) in snap.env.iter().take(8) {
                    let col = if val.is_unknown {
                        Color32::from_rgb(233, 184, 98)
                    } else {
                        Color32::from_rgb(150, 222, 184)
                    };
                    egui::Frame::new()
                        .fill(Color32::from_rgb(24, 24, 23))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(48, 48, 45)))
                        .corner_radius(5.0)
                        .inner_margin(Margin {
                            left: 7,
                            right: 7,
                            top: 2,
                            bottom: 2,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(RichText::new(name).font(font_mono(10.2)).color(MUTED));
                            ui.label(
                                RichText::new("=")
                                    .font(font_mono(10.2))
                                    .color(Color32::from_rgb(108, 108, 103)),
                            );
                            ui.label(
                                RichText::new(ellipsize(&val.summary, 24))
                                    .font(font_mono(10.2))
                                    .color(col),
                            );
                        });
                }
            }
        });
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
        let result_ready = self.result.is_some();
        let result_snapshot = self.result.clone();

        let heading = if errors > 0 {
            format!(
                "DIAGNOSTICS ({errors} ERROR{})",
                if errors == 1 { "" } else { "S" }
            )
        } else if warnings > 0 {
            format!(
                "DIAGNOSTICS ({warnings} WARNING{})",
                if warnings == 1 { "" } else { "S" }
            )
        } else if infos > 0 {
            format!("DIAGNOSTICS ({infos} INFO)")
        } else if result_ready {
            "DIAGNOSTICS (ALL CLEAR)".to_owned()
        } else {
            "DIAGNOSTICS".to_owned()
        };
        let (head_color, head_icon) = if errors > 0 {
            (RED_BRIGHT, Icon::Warning)
        } else if warnings > 0 {
            (Color32::from_rgb(233, 184, 98), Icon::Warning)
        } else if infos > 0 {
            (CYAN_BRIGHT, Icon::Info)
        } else if result_ready {
            (Color32::from_rgb(176, 226, 126), Icon::CircleCheck)
        } else {
            (MUTED, Icon::Sparkle)
        };

        let mut panel = egui::TopBottomPanel::bottom("diagnostics");
        if open {
            panel = panel
                .resizable(true)
                .default_height(118.0)
                .min_height(100.0)
                .max_height(440.0);
        } else {
            panel = panel.resizable(false);
        }
        let wide = ctx.screen_rect().width() >= 900.0;

        panel
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin {
                left: 18,
                right: 18,
                top: 6,
                bottom: 14,
            }))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(29, 29, 28))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 52, 49)))
                    .corner_radius(10.0)
                    .shadow(ui::panel_shadow())
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 0,
                        bottom: if open { 10 } else { 6 },
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if open {
                            let avail_h = ui.available_height();
                            ui.set_min_height(avail_h.max(80.0));
                        }

                        let header_h = 44.0_f32;
                        let header_rect = Rect::from_min_size(
                            ui.cursor().min,
                            Vec2::new(ui.available_width(), header_h),
                        );
                        ui.allocate_rect(header_rect, Sense::hover());

                        let painter = ui.painter().clone();
                        let icon_center =
                            Pos2::new(header_rect.left() + 10.0, header_rect.center().y);
                        paint_icon(&painter, head_icon, icon_center, head_color, 15.5);
                        let title_font = font_display(if header_rect.width() < 560.0 {
                            15.0
                        } else {
                            18.0
                        });
                        let title_rect = paint_text_tracked(
                            &painter,
                            Pos2::new(icon_center.x + 21.0, header_rect.center().y + 0.6),
                            Align2::LEFT_CENTER,
                            &heading,
                            title_font,
                            head_color,
                            0.7,
                        );
                        if !open {
                            paint_icon(
                                &painter,
                                Icon::ChevronRight,
                                Pos2::new(
                                    title_rect.right() + 14.0,
                                    header_rect.center().y + 0.4,
                                ),
                                with_alpha(head_color, 150),
                                10.0,
                            );
                        }

                        // Walkthrough entry point / controls live in the header.
                        if self.walkthrough.active {
                            if wide {
                                let child_rect = Rect::from_min_max(
                                    Pos2::new(
                                        header_rect.left() + 250.0,
                                        header_rect.top() + 7.0,
                                    ),
                                    Pos2::new(header_rect.right(), header_rect.bottom() - 7.0),
                                );
                                let mut cui = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(child_rect)
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                cui.set_clip_rect(child_rect);
                                if let Some(res) = result_snapshot.as_ref() {
                                    self.walkthrough_controls_rtl(&mut cui, res);
                                }
                            }
                        } else {
                            let child_rect = Rect::from_min_max(
                                Pos2::new(header_rect.left() + 190.0, header_rect.top() + 7.0),
                                Pos2::new(header_rect.right(), header_rect.bottom() - 7.0),
                            );
                            let mut cui = ui.new_child(
                                UiBuilder::new()
                                    .max_rect(child_rect)
                                    .layout(Layout::right_to_left(Align::Center)),
                            );
                            cui.set_clip_rect(child_rect);
                            if pill_button(
                                &mut cui,
                                "Start Walkthrough",
                                Some(Icon::Play),
                                BtnStyle::Secondary,
                                30.0,
                            )
                            .on_hover_text(
                                "Step through the selected function without executing code",
                            )
                            .clicked()
                            {
                                if let Some(res) = result_snapshot.as_ref() {
                                    self.walkthrough.start(res, self.selected_function);
                                    self.sync_walkthrough_selection(res);
                                }
                            }
                        }

                        // Clicking the title toggles the drawer.
                        let toggle_rect = Rect::from_min_max(
                            header_rect.left_top(),
                            Pos2::new(
                                (title_rect.right() + if open { 10.0 } else { 26.0 })
                                    .min(header_rect.right()),
                                header_rect.bottom(),
                            ),
                        );
                        let toggle_resp = ui.interact(
                            toggle_rect,
                            ui.id().with("diag_toggle"),
                            Sense::click(),
                        );
                        if toggle_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.diagnostics_open = !self.diagnostics_open;
                        }

                        if self.walkthrough.active {
                            if !wide {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                                    if let Some(res) = result_snapshot.as_ref() {
                                        self.walkthrough_controls(ui, res);
                                    }
                                });
                            }
                            ui.add_space(2.0);
                            self.draw_walkthrough_status(ui);
                            ui.add_space(3.0);
                        }

                        let body_top = ui.cursor().top();
                        ui.painter().hline(
                            ui.max_rect().x_range(),
                            body_top - 0.5,
                            Stroke::new(1.0_f32, Color32::from_rgb(44, 44, 42)),
                        );

                        if !open {
                            return;
                        }
                        ui.add_space(8.0);

                        if result_snapshot.is_none() {
                            ui.label(
                                RichText::new("Analyzing source…")
                                    .font(font_regular(11.8))
                                    .color(MUTED),
                            );
                            return;
                        }

                        if all_diags.len() > 1 {
                            ui.horizontal(|ui| {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let mk = |name: &str, count: usize| format!("{name} {count}");
                                    let mut filter_btn = |ui: &mut egui::Ui,
                                                          filter: DiagFilter,
                                                          label: String| {
                                        let selected = self.diag_filter == filter;
                                        let style = if selected {
                                            BtnStyle::AccentSoft
                                        } else {
                                            BtnStyle::Ghost
                                        };
                                        if pill_button(ui, &label, None, style, 23.0).clicked() {
                                            self.diag_filter = filter;
                                        }
                                    };
                                    filter_btn(ui, DiagFilter::Info, mk("Info", infos));
                                    filter_btn(
                                        ui,
                                        DiagFilter::Warnings,
                                        mk("Warnings", warnings),
                                    );
                                    filter_btn(ui, DiagFilter::Errors, mk("Errors", errors));
                                    filter_btn(
                                        ui,
                                        DiagFilter::All,
                                        mk("All", all_diags.len()),
                                    );
                                });
                            });
                            ui.add_space(2.0);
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
                            egui::Frame::new()
                                .fill(if clean {
                                    Color32::from_rgb(24, 45, 35)
                                } else {
                                    Color32::from_rgb(24, 24, 23)
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if clean {
                                        Color32::from_rgb(70, 150, 112)
                                    } else {
                                        Color32::from_rgb(52, 52, 49)
                                    },
                                ))
                                .corner_radius(8.0)
                                .inner_margin(Margin {
                                    left: 14,
                                    right: 14,
                                    top: 10,
                                    bottom: 10,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let (ir, _) = ui.allocate_exact_size(
                                            Vec2::splat(16.0),
                                            Sense::hover(),
                                        );
                                        paint_icon(
                                            ui.painter(),
                                            if clean {
                                                Icon::CircleCheck
                                            } else {
                                                Icon::Info
                                            },
                                            ir.center(),
                                            if clean {
                                                Color32::from_rgb(150, 222, 184)
                                            } else {
                                                MUTED
                                            },
                                            15.0,
                                        );
                                        ui.label(
                                            RichText::new(if clean {
                                                "All clear — no diagnostics found."
                                            } else {
                                                "No diagnostics match this filter."
                                            })
                                            .font(font_semibold(12.4))
                                            .color(if clean {
                                                Color32::from_rgb(196, 234, 206)
                                            } else {
                                                TEXT
                                            }),
                                        );
                                    });
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        ui.label(
                                            RichText::new(if clean {
                                                "A clean static report does not prove runtime correctness in Roblox."
                                            } else {
                                                "Switch the filter above to see the other diagnostics."
                                            })
                                            .font(font_regular(11.6))
                                            .color(MUTED),
                                        );
                                    });
                                });
                            return;
                        }

                        ScrollArea::vertical()
                            .id_salt("diagnostics_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                for (idx, diag) in filtered {
                                    let expanded = self.expanded_diag == Some(idx);
                                    let (sev_main, sev_bg, sev_border, sev_icon, title_color, msg_color) =
                                        match diag.severity {
                                            Severity::Error => (
                                                ERROR,
                                                RED_BG,
                                                RED_BORDER,
                                                Icon::Warning,
                                                RED_BRIGHT,
                                                Color32::from_rgb(232, 202, 198),
                                            ),
                                            Severity::Warning => (
                                                WARNING,
                                                AMBER_BG,
                                                AMBER_BORDER,
                                                Icon::Warning,
                                                AMBER_SOFT,
                                                Color32::from_rgb(211, 198, 172),
                                            ),
                                            Severity::Info => (
                                                CYAN,
                                                Color32::from_rgb(21, 42, 46),
                                                CYAN_DIM,
                                                Icon::Info,
                                                CYAN_BRIGHT,
                                                Color32::from_rgb(191, 214, 216),
                                            ),
                                        };
                                    let title = match diag.line {
                                        Some(l) => format!("{} (line {l})", diag.title),
                                        None => diag.title.clone(),
                                    };
                                    let frame_resp = egui::Frame::new()
                                        .fill(if expanded {
                                            mix(sev_bg, sev_main, 0.10)
                                        } else {
                                            sev_bg
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if expanded {
                                                mix(sev_border, sev_main, 0.35)
                                            } else {
                                                sev_border
                                            },
                                        ))
                                        .corner_radius(8.0)
                                        .inner_margin(Margin {
                                            left: 14,
                                            right: 14,
                                            top: 8,
                                            bottom: 8,
                                        })
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                let (ir, _) = ui.allocate_exact_size(
                                                    Vec2::splat(16.0),
                                                    Sense::hover(),
                                                );
                                                paint_icon(
                                                    ui.painter(),
                                                    sev_icon,
                                                    ir.center(),
                                                    sev_main,
                                                    15.5,
                                                );
                                                ui.label(
                                                    RichText::new(&title)
                                                        .font(font_semibold(12.8))
                                                        .color(title_color),
                                                );
                                            });
                                            ui.horizontal_wrapped(|ui| {
                                                ui.add_space(24.0);
                                                ui.label(
                                                    RichText::new(&diag.message)
                                                        .font(font_regular(11.8))
                                                        .color(msg_color),
                                                );
                                            });

                                            if expanded {
                                                ui.add_space(8.0);
                                                egui::Frame::new()
                                                    .fill(Color32::from_rgba_unmultiplied(
                                                        0, 0, 0, 70,
                                                    ))
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        with_alpha(sev_border, 110),
                                                    ))
                                                    .corner_radius(7.0)
                                                    .inner_margin(Margin {
                                                        left: 11,
                                                        right: 11,
                                                        top: 9,
                                                        bottom: 9,
                                                    })
                                                    .show(ui, |ui| {
                                                        ui.set_width(ui.available_width());
                                                        diag_section(
                                                            ui,
                                                            "WHY",
                                                            &diag.explanation,
                                                            Color32::from_rgb(238, 230, 214),
                                                        );
                                                        ui.add_space(5.0);
                                                        diag_section(
                                                            ui,
                                                            "SUGGESTED INVESTIGATION",
                                                            &diag.suggestion,
                                                            Color32::from_rgb(180, 234, 220),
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
                                                            &ellipsize(
                                                                &diag.technical_detail,
                                                                160,
                                                            ),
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
                                        self.expanded_diag =
                                            if expanded { None } else { Some(idx) };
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
                            });
                    });
            });
    }
}

fn diag_section(ui: &mut egui::Ui, label: &str, text: &str, color: Color32) {
    ui.label(RichText::new(label).font(font_semibold(9.2)).color(FAINT));
    ui.label(RichText::new(text).font(font_regular(11.8)).color(color));
}

fn diag_inline(ui: &mut egui::Ui, label: &str, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(label).font(font_semibold(9.2)).color(FAINT));
        ui.label(
            RichText::new(text)
                .font(font_mono(10.3))
                .color(Color32::from_rgb(150, 150, 145)),
        );
    });
}

fn cfg_kind_style(kind: CfgNodeKind) -> (Color32, &'static str, bool) {
    match kind {
        CfgNodeKind::Start => (LIME, "START", true),
        CfgNodeKind::Exit => (RED, "EXIT", true),
        CfgNodeKind::Statement => (CYAN, "STATEMENT", false),
        CfgNodeKind::Condition => (Color32::from_rgb(236, 190, 96), "DECISION", false),
        CfgNodeKind::LoopHeader => (AMBER, "LOOP", false),
        CfgNodeKind::Call => (Color32::from_rgb(122, 212, 224), "CALL", false),
        CfgNodeKind::Return => (ROSE, "RETURN", false),
        CfgNodeKind::Break => (AMBER_TEXT, "BREAK", false),
        CfgNodeKind::Continue => (AMBER_TEXT, "CONTINUE", false),
    }
}

fn map_kind_style(kind: MapNodeKind, resolved_require: bool) -> (Color32, &'static str, bool) {
    match kind {
        MapNodeKind::File => (LIME, "FILE", true),
        MapNodeKind::Section => (Color32::from_rgb(104, 182, 192), "SECTION", false),
        MapNodeKind::Function => (CYAN, "FUNCTION", false),
        MapNodeKind::TypeAlias => (Color32::from_rgb(164, 176, 236), "TYPE", false),
        MapNodeKind::Variable => (SKY, "VARIABLE", false),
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
    let icon_center = Pos2::new(c.x, c.y - 34.0);
    painter.circle_filled(icon_center, 30.0, Color32::from_rgb(24, 24, 23));
    painter.circle_stroke(
        icon_center,
        30.0,
        Stroke::new(1.0_f32, Color32::from_rgb(52, 52, 49)),
    );
    painter.circle_stroke(icon_center, 36.0, Stroke::new(1.0_f32, with_alpha(LIME, 38)));
    paint_icon(painter, icon, icon_center, CYAN, 22.0);
    paint_text_tracked(
        painter,
        Pos2::new(c.x, c.y + 14.0),
        Align2::CENTER_CENTER,
        &title.to_uppercase(),
        font_display(20.0),
        TEXT,
        0.6,
    );
    painter.text(
        Pos2::new(c.x, c.y + 38.0),
        Align2::CENTER_CENTER,
        body,
        font_regular(12.0),
        MUTED,
    );
}

fn paint_canvas_stat(painter: &egui::Painter, rect: Rect, text: &str) {
    let font = font_regular(10.8);
    let color = Color32::from_rgb(158, 158, 154);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let size = Vec2::new(galley.size().x + 20.0, 25.0);
    let chip = Rect::from_center_size(
        Pos2::new(
            rect.right() - 11.0 - size.x * 0.5,
            rect.bottom() - 11.0 - size.y * 0.5,
        ),
        size,
    );
    painter.rect_filled(chip, 5.0, Color32::from_rgba_unmultiplied(25, 25, 24, 246));
    painter.rect_stroke(
        chip,
        5.0,
        Stroke::new(1.0_f32, Color32::from_rgb(56, 56, 52)),
        StrokeKind::Inside,
    );
    painter.galley(chip.center() - galley.size() * 0.5, galley, color);
}

fn paint_canvas_hint(painter: &egui::Painter, rect: Rect, text: &str) {
    let font = font_regular(10.8);
    let color = Color32::from_rgb(160, 160, 156);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let size = Vec2::new(galley.size().x + 24.0, 25.0);
    let chip = Rect::from_min_size(
        Pos2::new(rect.left() + 13.0, rect.bottom() - 11.0 - size.y),
        size,
    );
    painter.rect_filled(chip, 5.0, Color32::from_rgba_unmultiplied(27, 27, 26, 246));
    painter.rect_stroke(
        chip,
        5.0,
        Stroke::new(1.0_f32, Color32::from_rgb(58, 58, 54)),
        StrokeKind::Inside,
    );
    painter.galley(chip.center() - galley.size() * 0.5, galley, color);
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
