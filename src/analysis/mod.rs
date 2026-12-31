mod cfg;
mod checks;
mod functions;
#[cfg(test)]
mod tests;

use cfg::CfgBuilder;
use checks::{
    attach_cfg_locations, run_constant_condition_check, run_event_connection_check,
    run_optional_nil_access_check, run_shadowed_local_check, run_unbounded_loop_check,
    run_unreachable_check, run_unused_local_check,
};
use functions::{FunctionDecl, FunctionResolver, collect_functions};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use crate::luau_bridge::{AstEntry, ParseOutput, ParserDiagnostic, parse_luau};
use crate::model::{
    AnalysisResult, CfgEdge, CfgEdgeKind, CfgGraph, CfgNode, CfgNodeKind, Confidence, Diagnostic,
    DiagnosticSource, FunctionId, MapEdge, MapEdgeKind, MapGraph, MapNode, MapNodeKind, NodeId,
    Severity, Span, StaticEffect, SymbolId, SymbolInfo,
};

const NO_PARENT: u32 = u32::MAX;

const KNOWN_ROBLOX_GLOBALS: &[&str] = &[
    "game",
    "workspace",
    "script",
    "Instance",
    "Vector3",
    "Vector2",
    "CFrame",
    "Color3",
    "UDim",
    "UDim2",
    "Enum",
    "task",
    "wait",
    "spawn",
    "delay",
    "tick",
    "time",
    "typeof",
    "BrickColor",
    "TweenInfo",
    "RaycastParams",
    "OverlapParams",
    "ColorSequence",
    "NumberSequence",
    "NumberRange",
    "Rect",
    "Region3",
    "Ray",
    "Random",
    "Faces",
    "Axes",
    "PathWaypoint",
    "Font",
    "SharedTable",
    "buffer",
    "vector",
];

const OPTIONAL_LOOKUP_METHODS: &[&str] = &[
    "FindFirstChild",
    "FindFirstChildOfClass",
    "FindFirstChildWhichIsA",
    "FindFirstAncestor",
    "FindFirstAncestorOfClass",
    "FindFirstAncestorWhichIsA",
    "GetAttribute",
    "GetPlayerFromCharacter",
    "GetPlayerByUserId",
];

const YIELD_CALLS: &[&str] = &["task.wait", "wait", "coroutine.yield", "WaitForChild"];

struct AstView<'a> {
    source: &'a str,
    entries: &'a [AstEntry],
    children: HashMap<u32, Vec<usize>>,
}

impl<'a> AstView<'a> {
    fn new(source: &'a str, entries: &'a [AstEntry]) -> Self {
        let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
        for (idx, entry) in entries.iter().enumerate() {
            if entry.parent != NO_PARENT {
                children.entry(entry.parent).or_default().push(idx);
            }
        }
        Self {
            source,
            entries,
            children,
        }
    }

    fn root(&self) -> Option<&'a AstEntry> {
        self.entries.iter().find(|e| e.parent == NO_PARENT)
    }

    fn children_of(&self, id: u32) -> impl Iterator<Item = &'a AstEntry> {
        self.children
            .get(&id)
            .into_iter()
            .flat_map(|v| v.iter())
            .map(|&idx| &self.entries[idx])
    }

    fn children_in_slot<'b>(
        &'b self,
        id: u32,
        slot: &'b str,
    ) -> impl Iterator<Item = &'a AstEntry> + 'b {
        self.children_of(id).filter(move |e| e.slot == slot)
    }

    fn first_in_slot(&self, id: u32, slot: &str) -> Option<&'a AstEntry> {
        self.children_in_slot(id, slot).next()
    }

    fn span(&self, entry: &AstEntry) -> Span {
        let len = self.source.len();
        let start = entry.start.min(len);
        let end = entry.end.min(len).max(start);
        Span {
            start,
            end,
            line: entry.line,
            end_line: entry.end_line.max(entry.line),
        }
    }

    fn snippet(&self, entry: &AstEntry, max_chars: usize) -> String {
        let span = self.span(entry);
        let slice = self.source.get(span.start..span.end).unwrap_or("");
        let single_line = slice
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        truncate_chars(&single_line, max_chars)
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn is_statement_kind(kind: &str) -> bool {
    matches!(
        kind,
        "if" | "while"
            | "repeat"
            | "for"
            | "for_in"
            | "return"
            | "break"
            | "continue"
            | "local"
            | "assign"
            | "compound_assign"
            | "function"
            | "local_function"
            | "expr_stat"
            | "type_alias"
            | "other"
    )
}

#[cfg(test)]
pub fn analyze(source: &str) -> AnalysisResult {
    analyze_with_revision(source, 0)
}

pub fn analyze_with_revision(source: &str, revision: u64) -> AnalysisResult {
    let started = Instant::now();
    if source.trim().is_empty() {
        return AnalysisResult {
            revision,
            parse_time_ms: started.elapsed().as_secs_f64() * 1000.0,
            statement_count: 0,
            functions: Vec::new(),
            map: MapGraph::default(),
            diagnostics: vec![Diagnostic {
                code: "EMPTY_SOURCE",
                title: "No source code".to_owned(),
                severity: Severity::Info,
                confidence: Confidence::Confirmed,
                source: DiagnosticSource::Parser,
                message: "No source code to analyze.".to_owned(),
                explanation:
                    "Paste a Luau snippet or open a .luau / .lua file to see diagrams and checks."
                        .to_owned(),
                technical_detail: "Document buffer is empty or whitespace-only.".to_owned(),
                evidence: "0 non-whitespace characters".to_owned(),
                suggestion: "Click Paste or Open file, then analyze.".to_owned(),
                line: None,
                span: 0..0,
                cfg_function: None,
                cfg_node: None,
            }],
            roblox_globals_used: Vec::new(),
        };
    }

    let parsed: ParseOutput = parse_luau(source);
    let ast = AstView::new(source, &parsed.entries);

    let mut diagnostics: Vec<Diagnostic> = parsed
        .diagnostics
        .into_iter()
        .map(|d: ParserDiagnostic| Diagnostic {
            code: "SYNTAX_ERROR",
            title: "Syntax error".to_owned(),
            severity: Severity::Error,
            confidence: Confidence::Confirmed,
            source: DiagnosticSource::Parser,
            message: d.message.clone(),
            explanation: format!(
                "The Luau parser could not parse line {}. Fix this syntax error before trusting downstream flow or logic checks.",
                d.line
            ),
            technical_detail: format!("Official Luau 0.709 parser reported: {}", d.message),
            evidence: format!("Byte span {}..{} (line {})", d.start, d.end, d.line),
            suggestion: "Check for missing `end`, `then`, `)`, quotes, or unexpected tokens near this location.".to_owned(),
            line: Some(d.line),
            span: d.start..d.end,
            cfg_function: Some(0),
            cfg_node: None,
        })
        .collect();

    let statement_count = parsed
        .entries
        .iter()
        .filter(|e| is_statement_kind(&e.kind))
        .count();

    // Collect symbols and usage stats from exact AstLocal IDs
    let mut symbol_map: BTreeMap<SymbolId, SymbolInfo> = BTreeMap::new();
    let mut read_counts: HashMap<SymbolId, usize> = HashMap::new();
    let mut write_counts: HashMap<SymbolId, usize> = HashMap::new();
    let mut roblox_globals: BTreeSet<String> = BTreeSet::new();

    for entry in &parsed.entries {
        if entry.kind == "local_def" && entry.symbol_id != 0 {
            symbol_map
                .entry(entry.symbol_id)
                .or_insert_with(|| SymbolInfo {
                    id: entry.symbol_id,
                    name: entry.name.clone(),
                    kind: if entry.detail.is_empty() {
                        "local".to_owned()
                    } else {
                        entry.detail.clone()
                    },
                    span: ast.span(entry),
                    reads: 0,
                    writes: 0,
                });
        } else if entry.kind == "local_ref" && entry.symbol_id != 0 {
            if entry.slot == "var" {
                *write_counts.entry(entry.symbol_id).or_default() += 1;
            } else {
                *read_counts.entry(entry.symbol_id).or_default() += 1;
            }
        } else if entry.kind == "global_ref" && KNOWN_ROBLOX_GLOBALS.contains(&entry.name.as_str())
        {
            roblox_globals.insert(entry.name.clone());
        }
    }

    for sym in symbol_map.values_mut() {
        sym.reads = read_counts.get(&sym.id).copied().unwrap_or(0);
        sym.writes = write_counts.get(&sym.id).copied().unwrap_or(0);
    }

    let mut functions = Vec::new();
    let mut map = MapGraph::default();

    if let Some(root) = ast.root() {
        let decls = collect_functions(&ast, root);
        let resolver = FunctionResolver::new(&decls);

        // Function 0: top-level <script> chunk
        let script_span = ast.span(root);
        let mut script_builder = CfgBuilder::new(
            &ast,
            0,
            "<script>".to_owned(),
            "Top-level chunk".to_owned(),
            script_span.clone(),
            Vec::new(),
            &resolver,
        );
        let script_tail = script_builder.build_block(root, vec![(0, CfgEdgeKind::Next)]);
        functions.push(script_builder.finish(script_tail));

        for decl in &decls {
            let mut builder = CfgBuilder::new(
                &ast,
                decl.id,
                decl.name.clone(),
                format!("function {}({})", decl.name, decl.params.join(", ")),
                decl.span.clone(),
                decl.params.clone(),
                &resolver,
            );
            let tail = builder.build_block(decl.body_entry, vec![(0, CfgEdgeKind::Next)]);
            functions.push(builder.finish(tail));
        }

        // Build structural Mind Map
        map = build_mind_map(&ast, root, &decls, &functions, &roblox_globals);

        // Run conservative logic checks
        run_unreachable_check(&functions, &mut diagnostics);
        run_constant_condition_check(&ast, &parsed.entries, &functions, &mut diagnostics);
        run_shadowed_local_check(&ast, root, &mut diagnostics);
        run_unused_local_check(&symbol_map, &mut diagnostics);
        run_unbounded_loop_check(&ast, &parsed.entries, &functions, &mut diagnostics);
        run_optional_nil_access_check(&ast, &parsed.entries, &functions, &mut diagnostics);
        run_event_connection_check(&ast, &parsed.entries, &functions, &mut diagnostics);

        // Attach matching CFG node IDs to diagnostics where possible
        attach_cfg_locations(&functions, &mut diagnostics);
    }

    // Sort diagnostics: errors first, then by line
    diagnostics.sort_by_key(|d| {
        let sev_rank = match d.severity {
            Severity::Error => 0,
            Severity::Warning => 1,
            Severity::Info => 2,
        };
        (sev_rank, d.line.unwrap_or(0), d.span.start)
    });

    AnalysisResult {
        revision,
        parse_time_ms: started.elapsed().as_secs_f64() * 1000.0,
        statement_count,
        functions,
        map,
        diagnostics,
        roblox_globals_used: roblox_globals.into_iter().collect(),
    }
}

fn build_mind_map(
    ast: &AstView<'_>,
    root: &AstEntry,
    decls: &[FunctionDecl<'_>],
    functions: &[CfgGraph],
    roblox_globals: &BTreeSet<String>,
) -> MapGraph {
    let mut map = MapGraph::default();
    let add_node = |map: &mut MapGraph,
                    kind: MapNodeKind,
                    label: String,
                    _detail: String,
                    span: Option<Span>,
                    function_id: Option<FunctionId>|
     -> NodeId {
        let id = map.nodes.len();
        map.nodes.push(MapNode {
            id,
            kind,
            label,
            span,
            function_id,
        });
        id
    };

    let root_id = add_node(
        &mut map,
        MapNodeKind::File,
        "Script".to_owned(),
        format!("{} function(s)", decls.len()),
        Some(ast.span(root)),
        Some(0),
    );

    // Functions group
    let mut func_map_nodes: HashMap<FunctionId, NodeId> = HashMap::new();
    func_map_nodes.insert(0, root_id);
    if !decls.is_empty() {
        let fn_group = add_node(
            &mut map,
            MapNodeKind::Section,
            "Functions".to_owned(),
            format!("{} defined", decls.len()),
            None,
            None,
        );
        map.edges.push(MapEdge {
            from: root_id,
            to: fn_group,
            kind: MapEdgeKind::Contains,
        });
        for decl in decls {
            let node_id = add_node(
                &mut map,
                MapNodeKind::Function,
                decl.name.clone(),
                format!("function {}({})", decl.name, decl.params.join(", ")),
                Some(decl.span.clone()),
                Some(decl.id),
            );
            map.edges.push(MapEdge {
                from: fn_group,
                to: node_id,
                kind: MapEdgeKind::Contains,
            });
            func_map_nodes.insert(decl.id, node_id);
        }
    }

    // Type aliases
    let types: Vec<&AstEntry> = ast
        .entries
        .iter()
        .filter(|e| e.kind == "type_alias")
        .collect();
    if !types.is_empty() {
        let t_group = add_node(
            &mut map,
            MapNodeKind::Section,
            "Types".to_owned(),
            format!("{} alias(es)", types.len()),
            None,
            None,
        );
        map.edges.push(MapEdge {
            from: root_id,
            to: t_group,
            kind: MapEdgeKind::Contains,
        });
        for t in types.iter().take(12) {
            let node_id = add_node(
                &mut map,
                MapNodeKind::TypeAlias,
                t.name.clone(),
                if t.detail == "export" {
                    "exported type".to_owned()
                } else {
                    "local type".to_owned()
                },
                Some(ast.span(t)),
                None,
            );
            map.edges.push(MapEdge {
                from: t_group,
                to: node_id,
                kind: MapEdgeKind::Contains,
            });
        }
    }

    // Top-level local variables (excluding functions)
    let mut top_locals = Vec::new();
    for stat in ast.children_in_slot(root.id, "body") {
        if stat.kind == "local" {
            let init = ast.first_in_slot(stat.id, "init");
            if matches!(init.map(|i| i.kind.as_str()), Some("func_expr")) {
                continue;
            }
            for var in ast.children_in_slot(stat.id, "var") {
                if !var.name.is_empty() {
                    top_locals.push(var);
                }
            }
        }
    }
    if !top_locals.is_empty() {
        let v_group = add_node(
            &mut map,
            MapNodeKind::Section,
            "Locals".to_owned(),
            format!("{} top-level", top_locals.len()),
            None,
            None,
        );
        map.edges.push(MapEdge {
            from: root_id,
            to: v_group,
            kind: MapEdgeKind::Contains,
        });
        for var in top_locals.iter().take(14) {
            let node_id = add_node(
                &mut map,
                MapNodeKind::Variable,
                var.name.clone(),
                format!("Line {}", var.line),
                Some(ast.span(var)),
                None,
            );
            map.edges.push(MapEdge {
                from: v_group,
                to: node_id,
                kind: MapEdgeKind::Contains,
            });
        }
    }

    // Require calls
    let requires: Vec<&AstEntry> = ast
        .entries
        .iter()
        .filter(|e| e.kind == "call" && e.name == "require")
        .collect();
    if !requires.is_empty() {
        let r_group = add_node(
            &mut map,
            MapNodeKind::Section,
            "Requires".to_owned(),
            format!("{} module(s)", requires.len()),
            None,
            None,
        );
        map.edges.push(MapEdge {
            from: root_id,
            to: r_group,
            kind: MapEdgeKind::Contains,
        });
        for req in requires.iter().take(12) {
            let target = ast
                .first_in_slot(req.id, "arg")
                .map(|a| ast.snippet(a, 28))
                .unwrap_or_else(|| "module".to_owned());
            let node_id = add_node(
                &mut map,
                MapNodeKind::Require,
                target,
                "External require (unresolved)".to_owned(),
                Some(ast.span(req)),
                None,
            );
            map.edges.push(MapEdge {
                from: r_group,
                to: node_id,
                kind: MapEdgeKind::Contains,
            });
            map.edges.push(MapEdge {
                from: root_id,
                to: node_id,
                kind: MapEdgeKind::Requires,
            });
        }
    }

    // Roblox globals (labeled as unknown context)
    if !roblox_globals.is_empty() {
        let g_group = add_node(
            &mut map,
            MapNodeKind::Section,
            "Roblox Context".to_owned(),
            "External runtime globals".to_owned(),
            None,
            None,
        );
        map.edges.push(MapEdge {
            from: root_id,
            to: g_group,
            kind: MapEdgeKind::Contains,
        });
        for global in roblox_globals.iter().take(10) {
            let node_id = add_node(
                &mut map,
                MapNodeKind::ExternalGlobal,
                global.clone(),
                "Provided by Roblox runtime (unknown statically)".to_owned(),
                None,
                None,
            );
            map.edges.push(MapEdge {
                from: g_group,
                to: node_id,
                kind: MapEdgeKind::Contains,
            });
            map.edges.push(MapEdge {
                from: root_id,
                to: node_id,
                kind: MapEdgeKind::UsesGlobal,
            });
        }
    }

    // Event connections
    let connects: Vec<&AstEntry> = ast
        .entries
        .iter()
        .filter(|e| e.kind == "method_call" && e.name.ends_with(":Connect"))
        .collect();
    if !connects.is_empty() {
        let e_group = add_node(
            &mut map,
            MapNodeKind::Section,
            "Events".to_owned(),
            format!("{} connection(s)", connects.len()),
            None,
            None,
        );
        map.edges.push(MapEdge {
            from: root_id,
            to: e_group,
            kind: MapEdgeKind::Contains,
        });
        for conn in connects.iter().take(10) {
            let node_id = add_node(
                &mut map,
                MapNodeKind::EventConnection,
                truncate_chars(&conn.name, 28),
                format!("Line {}", conn.line),
                Some(ast.span(conn)),
                None,
            );
            map.edges.push(MapEdge {
                from: e_group,
                to: node_id,
                kind: MapEdgeKind::Contains,
            });
            map.edges.push(MapEdge {
                from: root_id,
                to: node_id,
                kind: MapEdgeKind::ConnectsEvent,
            });
        }
    }

    // Non-structural Call edges between known functions
    for cfg in functions {
        if let Some(&from_map) = func_map_nodes.get(&cfg.function_id) {
            for node in &cfg.nodes {
                if node.kind == CfgNodeKind::Call {
                    if let Some(target_fn) = node.target_function {
                        if let Some(&to_map) = func_map_nodes.get(&target_fn) {
                            if from_map != to_map
                                && !map.edges.iter().any(|e| {
                                    e.from == from_map
                                        && e.to == to_map
                                        && e.kind == MapEdgeKind::Calls
                                })
                            {
                                map.edges.push(MapEdge {
                                    from: from_map,
                                    to: to_map,
                                    kind: MapEdgeKind::Calls,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    map
}

pub struct BackgroundRequest {
    pub revision: u64,
    pub source: String,
}

pub struct BackgroundAnalyzer {
    tx: Sender<BackgroundRequest>,
    rx: Receiver<AnalysisResult>,
}

impl Default for BackgroundAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl BackgroundAnalyzer {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<BackgroundRequest>();
        let (res_tx, res_rx) = mpsc::channel::<AnalysisResult>();

        thread::spawn(move || {
            while let Ok(mut latest) = req_rx.recv() {
                // Coalesce queued edits so we only analyze the newest revision
                while let Ok(newer) = req_rx.try_recv() {
                    latest = newer;
                }
                let result = analyze_with_revision(&latest.source, latest.revision);
                if res_tx.send(result).is_err() {
                    break;
                }
            }
        });

        Self {
            tx: req_tx,
            rx: res_rx,
        }
    }

    pub fn submit(&self, revision: u64, source: String) {
        let _ = self.tx.send(BackgroundRequest { revision, source });
    }

    pub fn poll_latest(&self, current_revision: u64) -> Option<AnalysisResult> {
        let mut accepted = None;
        while let Ok(result) = self.rx.try_recv() {
            if result.revision == current_revision {
                accepted = Some(result);
            }
        }
        accepted
    }
}
