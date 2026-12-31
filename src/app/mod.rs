mod canvas;
mod common;
mod diagnostics;
mod views;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::analysis::BackgroundAnalyzer;
use crate::format::{FormatConfig, beautify};
use crate::graph::{
    GraphLayout, collapsible_regions, find_cfg_node_at_byte, layout_cfg_with_collapsed, layout_map,
    map_hub_id, map_section_order, rect_edge_point,
};
use crate::luau_analyze::{AnalyzeSubprocessResult, detect_luau_analyze, run_luau_analyze};
use crate::model::{
    AnalysisResult, CfgEdgeKind, CfgGraph, CfgNodeKind, Diagnostic, DiagnosticSource, FunctionId,
    MapEdgeKind, MapGraph, MapNodeKind, NodeId, Severity,
};
use crate::persistence::{SavedSession, clear_session, load_session, save_session};
use crate::project::ProjectIndex;
use crate::quickfix::{FixSuggestion, TextEdit, apply_edits, compute_fixes};
use crate::ui::{
    self, ACCENT, BG, BORDER, DIM, EDGE_BREAK, EDGE_CALL, EDGE_CONTINUE, EDGE_EVENT, EDGE_EXIT,
    EDGE_FALSE, EDGE_GLOBAL, EDGE_LOOP, EDGE_NEXT, EDGE_REQUIRE, EDGE_STRUCTURE, EDGE_TRUE,
    EDGE_VISITED, ERROR, FONT_SIZE, NODE_CALL, NODE_CONTROL, NODE_ENTRY, NODE_LOOP, NODE_NEUTRAL,
    NODE_RETURN, NODE_TYPE, NODE_VARIABLE, NodeVisual, RAISED, SYN_TYPE, TEXT, WARNING, cfg_prefix,
    ellipsize, ellipsize_to_width, font_bold, font_mono, font_regular, highlight_luau, legend_item,
    list_row, map_prefix, paint_arrow_head, paint_canvas_hint, paint_edge_label, paint_edge_line,
    paint_node, rule_h, tab_button, text_button, text_button_hint, toggle_button,
};
use crate::updater::{self, UpdateInfo, UpdateMessage, UpdateStatus};
use crate::walkthrough::WalkthroughState;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Key, Layout, Margin, Pos2, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, ViewportCommand,
    WindowLevel,
    text::{CCursor, CCursorRange},
};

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
enum ViewTab {
    Code,
    Flow,
    Map,
}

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
        self.pan = -bounds.center().to_vec2();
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

pub(crate) struct AnalyzerApp {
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
    external_rx: Option<(u64, Receiver<Result<AnalyzeSubprocessResult, String>>)>,

    always_on_top: bool,
    auto_analyze: bool,
    auto_format: bool,
    auto_update: bool,
    update_state: UpdateStatus,
    update_rx: Option<Receiver<UpdateMessage>>,
    update_checked: bool,
    quick_fixes: Vec<Vec<FixSuggestion>>,
    code_font_size: f32,
    status: String,
    settings_open: bool,
    settings_just_toggled: bool,
    settings_rect: Rect,
}

impl Default for AnalyzerApp {
    fn default() -> Self {
        let saved = load_session();
        let (source, always_on_top, auto_analyze, auto_format, auto_update, code_font_size, status) =
            match saved {
                Some(s) if !s.source.is_empty() => (
                    s.source,
                    s.always_on_top,
                    s.auto_analyze,
                    s.auto_format,
                    s.auto_update,
                    s.code_font_size.clamp(11.0, 20.0),
                    "Restored saved local session".to_owned(),
                ),
                Some(s) => (
                    STARTER_SOURCE.to_owned(),
                    s.always_on_top,
                    s.auto_analyze,
                    s.auto_format,
                    s.auto_update,
                    s.code_font_size.clamp(11.0, 20.0),
                    "Ready".to_owned(),
                ),
                None => (
                    STARTER_SOURCE.to_owned(),
                    false,
                    true,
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
            external_rx: None,

            always_on_top,
            auto_analyze,
            auto_format,
            auto_update,
            update_state: UpdateStatus::Idle,
            update_rx: None,
            update_checked: false,
            quick_fixes: Vec::new(),
            code_font_size,
            status,
            settings_open: false,
            settings_just_toggled: false,
            settings_rect: Rect::NOTHING,
        }
    }
}

impl AnalyzerApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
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
            self.quick_fixes = compute_fixes(&self.source, &res.diagnostics);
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
            Ok(mut source) => {
                if self.auto_format {
                    source = beautify(&source, FormatConfig::default());
                }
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
        if self.external_rx.is_some() {
            self.status = "luau-analyze is already running…".to_owned();
            return;
        }
        let source = self.source.clone();
        let revision = self.revision;
        let (tx, rx) = std::sync::mpsc::channel();
        self.external_rx = Some((revision, rx));
        self.status = "Running luau-analyze…".to_owned();
        std::thread::spawn(move || {
            let result = run_luau_analyze(&source, &bin);
            let _ = tx.send(result);
        });
    }

    fn poll_external_typecheck(&mut self, ctx: &egui::Context) {
        let Some((request_revision, _)) = self.external_rx.as_ref() else {
            return;
        };
        let request_revision = *request_revision;
        let outcome = match self.external_rx.as_ref().map(|(_, rx)| rx.try_recv()) {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Empty)) | None => {
                ctx.request_repaint_after(Duration::from_millis(80));
                return;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                Some(Err("luau-analyze stopped unexpectedly.".to_owned()))
            }
        };
        self.external_rx = None;
        if request_revision != self.revision {
            return;
        }
        match outcome {
            Some(Ok(res)) => {
                self.external_diagnostics = res.diagnostics;
                self.diagnostics_open = true;
                self.status = res.summary;
            }
            Some(Err(err)) => {
                self.status = err;
            }
            None => {}
        }
    }

    fn save_file(&mut self) {
        let path = if let Some(path) = self.path.clone() {
            path
        } else {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("Luau source", &["luau", "lua"])
                .set_file_name("script.luau")
                .save_file()
            else {
                return;
            };
            path
        };
        match fs::write(&path, &self.source) {
            Ok(()) => {
                self.path = Some(path.clone());
                self.status = format!("Saved {}", path.display());
            }
            Err(error) => {
                self.status = format!("Could not save file: {error}");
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
            Ok(mut text) => {
                if self.auto_format {
                    text = beautify(&text, FormatConfig::default());
                }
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

    fn beautify_now(&mut self) {
        let formatted = beautify(&self.source, FormatConfig::default());
        if formatted == self.source {
            self.status = "Source already beautified".to_owned();
            return;
        }
        self.source = formatted;
        self.pending_selection = None;
        self.status = "Beautified source with --// sections".to_owned();
        self.schedule_analyze(true);
    }

    fn apply_quickfix_edits(&mut self, edits: Vec<TextEdit>) {
        if edits.is_empty() {
            return;
        }
        let updated = apply_edits(&self.source, &edits);
        if updated == self.source {
            self.status = "Quick fix produced no change".to_owned();
            return;
        }
        self.source = updated;
        self.pending_selection = None;
        self.status = "Applied quick fix".to_owned();
        self.schedule_analyze(true);
    }

    fn fix_all_now(&mut self) {
        let edits: Vec<TextEdit> = self
            .quick_fixes
            .iter()
            .filter_map(|group| group.first())
            .flat_map(|fix| fix.edits.iter().cloned())
            .collect();
        if edits.is_empty() {
            self.status = "No automatic fixes available".to_owned();
            return;
        }
        let updated = apply_edits(&self.source, &edits);
        if updated == self.source {
            self.status = "Quick fixes produced no change".to_owned();
            return;
        }
        self.source = updated;
        self.pending_selection = None;
        self.status = "Applied all available quick fixes".to_owned();
        self.schedule_analyze(true);
    }

    fn begin_update_check(&mut self) {
        if matches!(
            self.update_state,
            UpdateStatus::Checking | UpdateStatus::Downloading(_)
        ) {
            return;
        }
        self.update_state = UpdateStatus::Checking;
        self.update_rx = Some(updater::start_check());
        self.status = "Checking GitHub for updates…".to_owned();
    }

    fn begin_update_download(&mut self, info: UpdateInfo) {
        if self.update_rx.is_some() {
            return;
        }
        self.update_state = UpdateStatus::Downloading(info.clone());
        self.update_rx = Some(updater::start_download(&info));
        self.status = format!("Downloading update v{}…", info.version);
    }

    fn install_ready_update(&mut self, ctx: &egui::Context, installer: PathBuf) {
        match updater::launch_installer(&installer) {
            Ok(()) => {
                self.status = "Installer launched — closing app…".to_owned();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Err(err) => {
                self.status = err;
            }
        }
    }

    fn poll_updater(&mut self, ctx: &egui::Context) {
        if !self.update_checked {
            self.update_checked = true;
            if self.auto_update {
                self.begin_update_check();
            }
        }
        if !matches!(
            self.update_state,
            UpdateStatus::Checking | UpdateStatus::Downloading(_)
        ) {
            self.update_rx = None;
            return;
        }
        let attempt = self.update_rx.as_ref().map(|rx| rx.try_recv());
        let msg = match attempt {
            Some(Ok(msg)) => msg,
            Some(Err(TryRecvError::Empty)) | None => {
                ctx.request_repaint_after(Duration::from_millis(140));
                return;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                if matches!(self.update_state, UpdateStatus::Downloading(_)) {
                    UpdateMessage::Downloaded(Err(
                        "Update download stopped unexpectedly.".to_owned()
                    ))
                } else {
                    UpdateMessage::Checked(Err("Update check stopped unexpectedly.".to_owned()))
                }
            }
        };
        self.update_rx = None;
        match msg {
            UpdateMessage::Checked(Ok(info)) => {
                if updater::is_newer(&info.version, updater::CURRENT_VERSION) {
                    self.status = format!("Update v{} available", info.version);
                    self.update_state = UpdateStatus::Available(info);
                } else {
                    self.status = "You're on the latest version".to_owned();
                    self.update_state = UpdateStatus::UpToDate;
                }
            }
            UpdateMessage::Checked(Err(err)) => {
                self.status = format!("Update check failed: {err}");
                self.update_state = UpdateStatus::Failed(err);
            }
            UpdateMessage::Downloaded(Ok((info, path))) => {
                self.status = format!("Update v{} downloaded — restart to install", info.version);
                self.update_state = UpdateStatus::Ready(info, path);
            }
            UpdateMessage::Downloaded(Err(err)) => {
                let previous = match &self.update_state {
                    UpdateStatus::Downloading(info) => Some(info.clone()),
                    _ => None,
                };
                self.status = format!("Update download failed: {err}");
                self.update_state = match previous {
                    Some(info) => UpdateStatus::Available(info),
                    None => UpdateStatus::Failed(err),
                };
            }
        }
    }

    fn save_local_session(&mut self) {
        let session = SavedSession {
            source: self.source.clone(),
            always_on_top: self.always_on_top,
            auto_analyze: self.auto_analyze,
            auto_format: self.auto_format,
            auto_update: self.auto_update,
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

        // Ctrl+S saves the current source back to its file (or asks where to save).
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::S)) {
            self.save_file();
            return;
        }

        // Ctrl+Enter always triggers immediate analysis
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)) {
            self.schedule_analyze(true);
            return;
        }

        // Ctrl+Shift+F beautifies the whole source (also works while the editor is focused).
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::F)) {
            self.beautify_now();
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

    fn combined_diagnostics(&self) -> Vec<Diagnostic> {
        match &self.result {
            Some(r) => r
                .diagnostics
                .iter()
                .chain(self.external_diagnostics.iter())
                .cloned()
                .collect(),
            None => self.external_diagnostics.clone(),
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
        self.poll_updater(ctx);
        self.poll_analysis();
        self.poll_external_typecheck(ctx);
        if self.analyzing || self.pending_analyze_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        ctx.set_visuals(ui::build_visuals());

        let screen_w = ctx.screen_rect().width();
        let is_wide = screen_w >= 860.0;

        self.handle_keyboard(ctx);
        self.draw_toolbar(ctx);
        self.draw_status_bar(ctx, is_wide);
        self.draw_diagnostics_drawer(ctx, is_wide);

        if self.show_project_tree {
            self.draw_project_tree(ctx, is_wide);
        }

        if is_wide {
            egui::SidePanel::left("source_side_panel")
                .resizable(true)
                .default_width((screen_w * 0.425).clamp(380.0, 660.0))
                .max_width((screen_w - 360.0).max(320.0))
                .min_width(300.0)
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
                .show(ctx, |ui| {
                    let full = ui.available_rect_before_wrap();
                    ui.expand_to_include_rect(full);
                    self.draw_source_pane(ui);
                });

            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
                .show(ctx, |ui| {
                    self.draw_workspace_panel(ui, true);
                });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG).inner_margin(Margin::ZERO))
                .show(ctx, |ui| {
                    self.draw_narrow_shell(ui);
                });
        }

        self.draw_settings_menu(ctx);
    }
}
