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

#[derive(Clone)]
struct LoopContext {
    break_target: NodeId,
    continue_target: NodeId,
}

struct CfgBuilder<'a> {
    ast: &'a AstView<'a>,
    graph: CfgGraph,
    func_name_to_id: &'a HashMap<String, FunctionId>,
    loop_stack: Vec<LoopContext>,
}

impl<'a> CfgBuilder<'a> {
    fn new(
        ast: &'a AstView<'a>,
        function_id: FunctionId,
        name: String,
        signature: String,
        span: Span,
        params: Vec<String>,
        func_name_to_id: &'a HashMap<String, FunctionId>,
    ) -> Self {
        let mut nodes = Vec::new();
        let entry_span = Span {
            start: span.start,
            end: span.start,
            line: span.line,
            end_line: span.line,
        };
        let exit_span = Span {
            start: span.end,
            end: span.end,
            line: span.end_line,
            end_line: span.end_line,
        };
        nodes.push(CfgNode {
            id: 0,
            kind: CfgNodeKind::Start,
            label: format!("Start {name}"),
            detail: signature.clone(),
            explanation: format!("Execution enters `{name}` here."),
            span: entry_span,
            target_function: None,
            callee_name: None,
            effect: None,
            unreachable: false,
        });
        nodes.push(CfgNode {
            id: 1,
            kind: CfgNodeKind::Exit,
            label: "Exit".to_owned(),
            detail: format!("End of {name}"),
            explanation: format!("Execution leaves `{name}` here."),
            span: exit_span,
            target_function: None,
            callee_name: None,
            effect: None,
            unreachable: false,
        });

        Self {
            ast,
            graph: CfgGraph {
                function_id,
                name,
                params,
                nodes,
                edges: Vec::new(),
                entry: 0,
                exit: 1,
            },
            func_name_to_id,
            loop_stack: Vec::new(),
        }
    }

    fn add_node(
        &mut self,
        kind: CfgNodeKind,
        label: String,
        detail: String,
        explanation: String,
        span: Span,
    ) -> NodeId {
        let id = self.graph.nodes.len();
        self.graph.nodes.push(CfgNode {
            id,
            kind,
            label,
            detail,
            explanation,
            span,
            target_function: None,
            callee_name: None,
            effect: None,
            unreachable: false,
        });
        id
    }

    fn add_edge(&mut self, from: NodeId, to: NodeId, kind: CfgEdgeKind) {
        if self
            .graph
            .edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.kind == kind)
        {
            return;
        }
        self.graph.edges.push(CfgEdge { from, to, kind });
    }

    fn build_block(
        &mut self,
        block: &AstEntry,
        incoming: Vec<(NodeId, CfgEdgeKind)>,
    ) -> Vec<(NodeId, CfgEdgeKind)> {
        let mut current = incoming;
        for stat in self.ast.children_in_slot(block.id, "body") {
            current = self.build_stat(stat, current);
        }
        current
    }

    fn connect_all(&mut self, incoming: &[(NodeId, CfgEdgeKind)], target: NodeId) {
        for &(from, kind) in incoming {
            self.add_edge(from, target, kind);
        }
    }

    fn build_stat(
        &mut self,
        stat: &AstEntry,
        incoming: Vec<(NodeId, CfgEdgeKind)>,
    ) -> Vec<(NodeId, CfgEdgeKind)> {
        let span = self.ast.span(stat);
        let is_unreachable_here = incoming.is_empty();

        match stat.kind.as_str() {
            "block" => self.build_block(stat, incoming),

            "if" => {
                let cond_entry = self.ast.first_in_slot(stat.id, "cond");
                let cond_text = cond_entry
                    .map(|c| self.ast.snippet(c, 36))
                    .unwrap_or_else(|| "condition".to_owned());
                let cond_span = cond_entry
                    .map(|c| self.ast.span(c))
                    .unwrap_or_else(|| span.clone());
                let cond_id = self.add_node(
                    CfgNodeKind::Condition,
                    format!("{cond_text}?"),
                    format!("if {cond_text} then"),
                    format!(
                        "This branch checks `{cond_text}`. Follow Yes when it is truthy, or No otherwise."
                    ),
                    cond_span,
                );
                self.graph.nodes[cond_id].unreachable = is_unreachable_here;
                self.connect_all(&incoming, cond_id);

                let mut exits = Vec::new();
                if let Some(then_block) = self.ast.first_in_slot(stat.id, "then") {
                    let then_out = self.build_block(then_block, vec![(cond_id, CfgEdgeKind::True)]);
                    exits.extend(then_out);
                } else {
                    exits.push((cond_id, CfgEdgeKind::True));
                }

                if let Some(else_stat) = self.ast.first_in_slot(stat.id, "else") {
                    let else_out = self.build_stat(else_stat, vec![(cond_id, CfgEdgeKind::False)]);
                    exits.extend(else_out);
                } else {
                    exits.push((cond_id, CfgEdgeKind::False));
                }

                exits
            }

            "while" => {
                let cond_entry = self.ast.first_in_slot(stat.id, "cond");
                let cond_text = cond_entry
                    .map(|c| self.ast.snippet(c, 34))
                    .unwrap_or_else(|| "condition".to_owned());
                let cond_span = cond_entry
                    .map(|c| self.ast.span(c))
                    .unwrap_or_else(|| span.clone());
                let header = self.add_node(
                    CfgNodeKind::LoopHeader,
                    format!("while {cond_text}"),
                    format!("Loop condition: {cond_text}"),
                    format!(
                        "Repeats the loop body while `{cond_text}` stays truthy. Use Done to exit the loop."
                    ),
                    cond_span,
                );
                self.graph.nodes[header].unreachable = is_unreachable_here;
                self.connect_all(&incoming, header);

                let exit_node = self.add_node(
                    CfgNodeKind::Statement,
                    "After loop".to_owned(),
                    "Loop exit point".to_owned(),
                    "Execution continues here after the while loop finishes or breaks.".to_owned(),
                    Span {
                        start: span.end,
                        end: span.end,
                        line: span.end_line,
                        end_line: span.end_line,
                    },
                );
                self.add_edge(header, exit_node, CfgEdgeKind::LoopExit);

                self.loop_stack.push(LoopContext {
                    break_target: exit_node,
                    continue_target: header,
                });
                if let Some(body) = self.ast.first_in_slot(stat.id, "body") {
                    let body_out = self.build_block(body, vec![(header, CfgEdgeKind::LoopEnter)]);
                    for (from, kind) in body_out {
                        let edge_kind = if kind == CfgEdgeKind::Next {
                            CfgEdgeKind::LoopBack
                        } else {
                            kind
                        };
                        self.add_edge(from, header, edge_kind);
                    }
                }
                self.loop_stack.pop();

                vec![(exit_node, CfgEdgeKind::Next)]
            }

            "repeat" => {
                let cond_entry = self.ast.first_in_slot(stat.id, "cond");
                let cond_text = cond_entry
                    .map(|c| self.ast.snippet(c, 32))
                    .unwrap_or_else(|| "condition".to_owned());
                let header = self.add_node(
                    CfgNodeKind::LoopHeader,
                    "repeat".to_owned(),
                    format!("repeat ... until {cond_text}"),
                    "Runs the loop body at least once before checking the until condition."
                        .to_owned(),
                    Span {
                        start: span.start,
                        end: span.start,
                        line: span.line,
                        end_line: span.line,
                    },
                );
                self.graph.nodes[header].unreachable = is_unreachable_here;
                self.connect_all(&incoming, header);

                let until_node = self.add_node(
                    CfgNodeKind::Condition,
                    format!("until {cond_text}?"),
                    format!("Stop when {cond_text}"),
                    format!("If `{cond_text}` is truthy, exit the loop; otherwise repeat."),
                    cond_entry
                        .map(|c| self.ast.span(c))
                        .unwrap_or_else(|| span.clone()),
                );
                let exit_node = self.add_node(
                    CfgNodeKind::Statement,
                    "After repeat".to_owned(),
                    "Loop exit point".to_owned(),
                    "Execution continues here after the repeat loop exits.".to_owned(),
                    Span {
                        start: span.end,
                        end: span.end,
                        line: span.end_line,
                        end_line: span.end_line,
                    },
                );
                self.add_edge(until_node, exit_node, CfgEdgeKind::True);
                self.add_edge(until_node, header, CfgEdgeKind::LoopBack);

                self.loop_stack.push(LoopContext {
                    break_target: exit_node,
                    continue_target: until_node,
                });
                if let Some(body) = self.ast.first_in_slot(stat.id, "body") {
                    let body_out = self.build_block(body, vec![(header, CfgEdgeKind::Next)]);
                    self.connect_all(&body_out, until_node);
                } else {
                    self.add_edge(header, until_node, CfgEdgeKind::Next);
                }
                self.loop_stack.pop();

                vec![(exit_node, CfgEdgeKind::Next)]
            }

            "for" | "for_in" => {
                let header_text = if stat.kind == "for" {
                    let var = if stat.name.is_empty() {
                        "i"
                    } else {
                        &stat.name
                    };
                    let from = self
                        .ast
                        .first_in_slot(stat.id, "from")
                        .map(|e| self.ast.snippet(e, 14))
                        .unwrap_or_default();
                    let to = self
                        .ast
                        .first_in_slot(stat.id, "to")
                        .map(|e| self.ast.snippet(e, 14))
                        .unwrap_or_default();
                    format!("for {var} = {from}, {to}")
                } else {
                    let vars = self
                        .ast
                        .children_in_slot(stat.id, "var")
                        .map(|v| v.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let iter = self
                        .ast
                        .first_in_slot(stat.id, "iter")
                        .map(|e| self.ast.snippet(e, 24))
                        .unwrap_or_else(|| "iterator".to_owned());
                    format!("for {vars} in {iter}")
                };
                let header = self.add_node(
                    CfgNodeKind::LoopHeader,
                    truncate_chars(&header_text, 38),
                    header_text.clone(),
                    format!("Iterates `{header_text}`. Choose Repeat for next iteration or Done to exit."),
                    span.clone(),
                );
                self.graph.nodes[header].unreachable = is_unreachable_here;
                self.connect_all(&incoming, header);

                let exit_node = self.add_node(
                    CfgNodeKind::Statement,
                    "After for".to_owned(),
                    "Loop exit point".to_owned(),
                    "Execution continues here after iteration completes or breaks.".to_owned(),
                    Span {
                        start: span.end,
                        end: span.end,
                        line: span.end_line,
                        end_line: span.end_line,
                    },
                );
                self.add_edge(header, exit_node, CfgEdgeKind::LoopExit);

                self.loop_stack.push(LoopContext {
                    break_target: exit_node,
                    continue_target: header,
                });
                if let Some(body) = self.ast.first_in_slot(stat.id, "body") {
                    let body_out = self.build_block(body, vec![(header, CfgEdgeKind::LoopEnter)]);
                    for (from, kind) in body_out {
                        let edge_kind = if kind == CfgEdgeKind::Next {
                            CfgEdgeKind::LoopBack
                        } else {
                            kind
                        };
                        self.add_edge(from, header, edge_kind);
                    }
                }
                self.loop_stack.pop();

                vec![(exit_node, CfgEdgeKind::Next)]
            }

            "return" => {
                let text = self.ast.snippet(stat, 42);
                let id = self.add_node(
                    CfgNodeKind::Return,
                    text.clone(),
                    format!("Line {}", span.line),
                    format!("Returns control from `{}` with `{text}`.", self.graph.name),
                    span,
                );
                self.graph.nodes[id].unreachable = is_unreachable_here;
                self.connect_all(&incoming, id);
                self.add_edge(id, self.graph.exit, CfgEdgeKind::Next);
                Vec::new()
            }

            "break" => {
                let id = self.add_node(
                    CfgNodeKind::Break,
                    "break".to_owned(),
                    format!("Line {}", span.line),
                    "Exits the enclosing loop immediately.".to_owned(),
                    span,
                );
                self.graph.nodes[id].unreachable = is_unreachable_here;
                self.connect_all(&incoming, id);
                if let Some(ctx) = self.loop_stack.last().cloned() {
                    self.add_edge(id, ctx.break_target, CfgEdgeKind::Break);
                }
                Vec::new()
            }

            "continue" => {
                let id = self.add_node(
                    CfgNodeKind::Continue,
                    "continue".to_owned(),
                    format!("Line {}", span.line),
                    "Skips the rest of this loop body and jumps to the next iteration.".to_owned(),
                    span,
                );
                self.graph.nodes[id].unreachable = is_unreachable_here;
                self.connect_all(&incoming, id);
                if let Some(ctx) = self.loop_stack.last().cloned() {
                    self.add_edge(id, ctx.continue_target, CfgEdgeKind::Continue);
                }
                Vec::new()
            }

            "local_function" | "function" => {
                let name = if stat.name.is_empty() {
                    "anonymous"
                } else {
                    &stat.name
                };
                let id = self.add_node(
                    CfgNodeKind::Statement,
                    format!("define {name}"),
                    format!("Function declaration at line {}", span.line),
                    format!(
                        "Defines function `{name}`. Select it from the Function dropdown to inspect its own control flow."
                    ),
                    span,
                );
                self.graph.nodes[id].unreachable = is_unreachable_here;
                self.graph.nodes[id].target_function = self.func_name_to_id.get(name).copied();
                self.graph.nodes[id].callee_name = Some(name.to_owned());
                self.connect_all(&incoming, id);
                vec![(id, CfgEdgeKind::Next)]
            }

            "type_alias" => {
                let id = self.add_node(
                    CfgNodeKind::Statement,
                    format!("type {}", stat.name),
                    "Type declaration (no runtime step)".to_owned(),
                    format!(
                        "Declares the Luau type alias `{}` for static checking.",
                        stat.name
                    ),
                    span,
                );
                self.graph.nodes[id].unreachable = is_unreachable_here;
                self.connect_all(&incoming, id);
                vec![(id, CfgEdgeKind::Next)]
            }

            _ => {
                let text = self.ast.snippet(stat, 42);
                let call_target = find_primary_call(self.ast, stat);
                let (kind, explanation) = if let Some(ref callee) = call_target {
                    if self.func_name_to_id.contains_key(callee) {
                        (
                            CfgNodeKind::Call,
                            format!(
                                "Calls `{callee}` (defined in this file). You can enter or skip it during walkthrough."
                            ),
                        )
                    } else {
                        (
                            CfgNodeKind::Call,
                            format!(
                                "Calls `{callee}`. Its implementation is outside this pasted snippet, so its behavior is unknown."
                            ),
                        )
                    }
                } else {
                    (CfgNodeKind::Statement, format!("Runs `{text}`."))
                };

                let id = self.add_node(
                    kind,
                    if text.is_empty() {
                        stat.kind.clone()
                    } else {
                        text
                    },
                    format!("Line {}", span.line),
                    explanation,
                    span,
                );
                self.graph.nodes[id].unreachable = is_unreachable_here;
                if let Some(callee) = call_target {
                    self.graph.nodes[id].target_function =
                        self.func_name_to_id.get(&callee).copied();
                    self.graph.nodes[id].callee_name = Some(callee);
                }
                self.graph.nodes[id].effect = infer_static_effect(self.ast, stat);
                self.connect_all(&incoming, id);
                vec![(id, CfgEdgeKind::Next)]
            }
        }
    }

    fn finish(mut self, tail: Vec<(NodeId, CfgEdgeKind)>) -> CfgGraph {
        self.connect_all(&tail, self.graph.exit);
        self.mark_reachable();
        self.graph
    }

    fn mark_reachable(&mut self) {
        let mut visited = HashSet::new();
        let mut stack = vec![self.graph.entry];
        while let Some(node) = stack.pop() {
            if !visited.insert(node) {
                continue;
            }
            for edge in &self.graph.edges {
                if edge.from == node {
                    stack.push(edge.to);
                }
            }
        }
        for node in &mut self.graph.nodes {
            if !visited.contains(&node.id) && node.id != self.graph.exit {
                node.unreachable = true;
            }
        }
    }
}

fn find_primary_call(ast: &AstView<'_>, stat: &AstEntry) -> Option<String> {
    if stat.kind == "expr_stat" {
        if let Some(expr) = ast.first_in_slot(stat.id, "expr") {
            if matches!(expr.kind.as_str(), "call" | "method_call") && !expr.name.is_empty() {
                return Some(expr.name.clone());
            }
        }
    }
    for child in ast.children_of(stat.id) {
        if child.slot == "init" || child.slot == "expr" {
            if matches!(child.kind.as_str(), "call" | "method_call") && !child.name.is_empty() {
                return Some(child.name.clone());
            }
        }
    }
    None
}

fn infer_static_effect(ast: &AstView<'_>, stat: &AstEntry) -> Option<StaticEffect> {
    match stat.kind.as_str() {
        "local" | "assign" => {
            let var = ast.first_in_slot(stat.id, "var")?;
            let var_name = if !var.name.is_empty() {
                var.name.clone()
            } else {
                ast.snippet(var, 20)
            };
            if var_name.is_empty() {
                return None;
            }
            let init = ast.first_in_slot(stat.id, "init");
            match init {
                None => Some(StaticEffect {
                    var_name,
                    value_summary: "nil (no initializer)".to_owned(),
                    is_unknown: false,
                }),
                Some(expr) => Some(summarize_expr_effect(ast, var_name, expr)),
            }
        }
        "compound_assign" => {
            let var_name = if !stat.name.is_empty() {
                stat.name.clone()
            } else {
                return None;
            };
            Some(StaticEffect {
                var_name,
                value_summary: "updated (value depends on prior state)".to_owned(),
                is_unknown: true,
            })
        }
        _ => None,
    }
}

fn summarize_expr_effect(ast: &AstView<'_>, var_name: String, expr: &AstEntry) -> StaticEffect {
    match expr.kind.as_str() {
        "const_nil" => StaticEffect {
            var_name,
            value_summary: "nil".to_owned(),
            is_unknown: false,
        },
        "const_bool" => StaticEffect {
            var_name,
            value_summary: expr.name.clone(),
            is_unknown: false,
        },
        "const_number" => {
            let trimmed = expr.name.trim_end_matches('0').trim_end_matches('.');
            let s = if trimmed.is_empty() { "0" } else { trimmed };
            StaticEffect {
                var_name,
                value_summary: s.to_owned(),
                is_unknown: false,
            }
        }
        "const_string" => StaticEffect {
            var_name,
            value_summary: format!("\"{}\"", truncate_chars(&expr.name, 24)),
            is_unknown: false,
        },
        "table" => StaticEffect {
            var_name,
            value_summary: "{...} (table)".to_owned(),
            is_unknown: false,
        },
        "func_expr" => StaticEffect {
            var_name,
            value_summary: "function".to_owned(),
            is_unknown: false,
        },
        "local_ref" => StaticEffect {
            var_name,
            value_summary: format!("copy of `{}`", expr.name),
            is_unknown: true,
        },
        "call" | "method_call" => StaticEffect {
            var_name,
            value_summary: format!("result of `{}(...)` (unknown)", expr.name),
            is_unknown: true,
        },
        _ => StaticEffect {
            var_name,
            value_summary: format!("{} (unknown)", ast.snippet(expr, 24)),
            is_unknown: true,
        },
    }
}

struct FunctionDecl<'a> {
    id: FunctionId,
    name: String,
    params: Vec<String>,
    body_entry: &'a AstEntry,
    span: Span,
}

fn collect_functions<'a>(ast: &'a AstView<'a>, root: &'a AstEntry) -> Vec<FunctionDecl<'a>> {
    let mut decls = Vec::new();
    let mut next_id = 1usize; // 0 is reserved for <script>

    fn walk<'a>(
        ast: &'a AstView<'a>,
        entry: &'a AstEntry,
        depth: usize,
        next_id: &mut usize,
        decls: &mut Vec<FunctionDecl<'a>>,
    ) {
        if matches!(entry.kind.as_str(), "local_function" | "function") {
            if let Some(func_expr) = ast.first_in_slot(entry.id, "func") {
                if let Some(body) = ast.first_in_slot(func_expr.id, "body") {
                    let params: Vec<String> = ast
                        .children_in_slot(func_expr.id, "param")
                        .map(|p| p.name.clone())
                        .collect();
                    let name = if entry.name.is_empty() {
                        format!("fn_{}", *next_id)
                    } else {
                        entry.name.clone()
                    };
                    let id = *next_id;
                    *next_id += 1;
                    decls.push(FunctionDecl {
                        id,
                        name,
                        params,
                        body_entry: body,
                        span: ast.span(entry),
                    });
                    walk(ast, body, depth + 1, next_id, decls);
                    return;
                }
            }
        }

        // local foo = function(...) ... end
        if entry.kind == "local" {
            let vars: Vec<&AstEntry> = ast.children_in_slot(entry.id, "var").collect();
            let inits: Vec<&AstEntry> = ast.children_in_slot(entry.id, "init").collect();
            for (i, init) in inits.iter().enumerate() {
                if init.kind == "func_expr" {
                    if let Some(body) = ast.first_in_slot(init.id, "body") {
                        let params: Vec<String> = ast
                            .children_in_slot(init.id, "param")
                            .map(|p| p.name.clone())
                            .collect();
                        let name = vars
                            .get(i)
                            .map(|v| v.name.clone())
                            .filter(|n| !n.is_empty())
                            .unwrap_or_else(|| format!("fn_{}", *next_id));
                        let id = *next_id;
                        *next_id += 1;
                        decls.push(FunctionDecl {
                            id,
                            name,
                            params,
                            body_entry: body,
                            span: ast.span(entry),
                        });
                        walk(ast, body, depth + 1, next_id, decls);
                    }
                }
            }
            return;
        }

        for child in ast.children_of(entry.id) {
            walk(ast, child, depth, next_id, decls);
        }
    }

    walk(ast, root, 1, &mut next_id, &mut decls);
    decls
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
        let mut func_name_to_id: HashMap<String, FunctionId> = HashMap::new();
        for decl in &decls {
            func_name_to_id.entry(decl.name.clone()).or_insert(decl.id);
        }

        // Function 0: top-level <script> chunk
        let script_span = ast.span(root);
        let mut script_builder = CfgBuilder::new(
            &ast,
            0,
            "<script>".to_owned(),
            "Top-level chunk".to_owned(),
            script_span.clone(),
            Vec::new(),
            &func_name_to_id,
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
                &func_name_to_id,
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

fn run_unreachable_check(functions: &[CfgGraph], diagnostics: &mut Vec<Diagnostic>) {
    for cfg in functions {
        let mut reported_lines = HashSet::new();
        for node in &cfg.nodes {
            if node.unreachable
                && !matches!(node.kind, CfgNodeKind::Start | CfgNodeKind::Exit)
                && reported_lines.insert(node.span.line)
            {
                diagnostics.push(Diagnostic {
                    code: "UNREACHABLE_CODE",
                    title: "Unreachable statement".to_owned(),
                    severity: Severity::Warning,
                    confidence: Confidence::High,
                    source: DiagnosticSource::Heuristic,
                    message: format!(
                        "`{}` cannot be reached from the start of `{}`.",
                        node.label, cfg.name
                    ),
                    explanation: "Statements after a `return`, `break`, or `continue` in the same block never run."
                        .to_owned(),
                    technical_detail: format!(
                        "CFG reachability analysis found no path from entry node 0 to node {} in `{}`.",
                        node.id, cfg.name
                    ),
                    evidence: format!("Line {} in `{}`", node.span.line, cfg.name),
                    suggestion: "Check whether the preceding return/break was intentional or remove the dead code.".to_owned(),
                    line: Some(node.span.line),
                    span: node.span.byte_range(),
                    cfg_function: Some(cfg.function_id),
                    cfg_node: Some(node.id),
                });
            }
        }
    }
}

fn run_constant_condition_check(
    ast: &AstView<'_>,
    entries: &[AstEntry],
    _functions: &[CfgGraph],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for entry in entries {
        if entry.kind == "if" {
            if let Some(cond) = ast.first_in_slot(entry.id, "cond") {
                if matches!(cond.kind.as_str(), "const_bool" | "const_nil") {
                    let always = cond.kind == "const_bool" && cond.name == "true";
                    diagnostics.push(Diagnostic {
                        code: "CONSTANT_CONDITION",
                        title: if always {
                            "Condition is always true".to_owned()
                        } else {
                            "Condition is always false".to_owned()
                        },
                        severity: Severity::Warning,
                        confidence: Confidence::High,
                        source: DiagnosticSource::Heuristic,
                        message: format!("`if {}` always takes the same branch.", cond.name),
                        explanation: if always {
                            "Because the condition is literally `true`, the `else` branch will never run."
                        } else {
                            "Because the condition is literally false/nil, this `if` body will never run."
                        }
                        .to_owned(),
                        technical_detail: format!(
                            "Condition expression AST node kind `{}` with constant value `{}`.",
                            cond.kind, cond.name
                        ),
                        evidence: format!("Line {}: `if {}`", cond.line, cond.name),
                        suggestion: "Replace with a real condition or remove the redundant branch if it was only for temporary debugging.".to_owned(),
                        line: Some(cond.line),
                        span: cond.start..cond.end,
                        cfg_function: None,
                        cfg_node: None,
                    });
                }
            }
        }
    }
}

fn run_shadowed_local_check(ast: &AstView<'_>, root: &AstEntry, diagnostics: &mut Vec<Diagnostic>) {
    fn walk<'a>(
        ast: &'a AstView<'a>,
        entry: &'a AstEntry,
        scopes: &mut Vec<HashSet<String>>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let pushed_scope = matches!(
            entry.kind.as_str(),
            "block" | "func_expr" | "for" | "for_in"
        );
        if pushed_scope {
            scopes.push(HashSet::new());
        }

        if entry.kind == "local_def" && !entry.name.is_empty() && !entry.name.starts_with('_') {
            // Check outer scopes (exclude current innermost scope so sibling redefs stay distinct)
            let is_shadow = scopes.len() >= 2
                && scopes[..scopes.len() - 1]
                    .iter()
                    .any(|scope| scope.contains(&entry.name));
            if is_shadow {
                let span = ast.span(entry);
                diagnostics.push(Diagnostic {
                    code: "SHADOWED_LOCAL",
                    title: format!("Shadowed variable `{}`", entry.name),
                    severity: Severity::Info,
                    confidence: Confidence::Medium,
                    source: DiagnosticSource::Heuristic,
                    message: format!(
                        "`{}` hides another local variable with the same name in an outer scope.",
                        entry.name
                    ),
                    explanation: "Reusing a local name inside a nested block or function can be confusing when reading which value is being updated."
                        .to_owned(),
                    technical_detail: format!(
                        "Symbol `{}` (id #{}) declared in nested scope while an outer scope already binds `{}`.",
                        entry.name, entry.symbol_id, entry.name
                    ),
                    evidence: format!("Line {}", span.line),
                    suggestion: "Rename the inner variable if it represents a different concept."
                        .to_owned(),
                    line: Some(span.line),
                    span: span.byte_range(),
                    cfg_function: None,
                    cfg_node: None,
                });
            }
            if let Some(current) = scopes.last_mut() {
                current.insert(entry.name.clone());
            }
        }

        for child in ast.children_of(entry.id) {
            walk(ast, child, scopes, diagnostics);
        }

        if pushed_scope {
            scopes.pop();
        }
    }

    let mut scopes = Vec::new();
    walk(ast, root, &mut scopes, diagnostics);
}

fn run_unused_local_check(
    symbols: &BTreeMap<SymbolId, SymbolInfo>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for sym in symbols.values() {
        if sym.name.is_empty()
            || sym.name.starts_with('_')
            || sym.name == "self"
            || sym.kind == "param"
            || sym.kind == "loop"
        {
            continue;
        }
        if sym.reads == 0 {
            diagnostics.push(Diagnostic {
                code: "UNUSED_LOCAL",
                title: format!("Unused local `{}`", sym.name),
                severity: Severity::Warning,
                confidence: Confidence::Medium,
                source: DiagnosticSource::Heuristic,
                message: format!("Local `{}` is declared but never read in this snippet.", sym.name),
                explanation: "This variable might be leftover code, a typo, or only written to without being used."
                    .to_owned(),
                technical_detail: format!(
                    "Luau AstLocal #{} (`{}`) has 0 AstExprLocal read references.",
                    sym.id, sym.name
                ),
                evidence: format!("Declared on line {} ({} write(s), 0 reads)", sym.span.line, sym.writes),
                suggestion: "Remove it, use it, or prefix its name with `_` if it is intentionally ignored."
                    .to_owned(),
                line: Some(sym.span.line),
                span: sym.span.byte_range(),
                cfg_function: None,
                cfg_node: None,
            });
        }
    }
}

fn run_unbounded_loop_check(
    ast: &AstView<'_>,
    entries: &[AstEntry],
    _functions: &[CfgGraph],
    diagnostics: &mut Vec<Diagnostic>,
) {
    fn subtree_has_exit_or_yield(ast: &AstView<'_>, id: u32) -> (bool, bool) {
        let mut has_exit = false;
        let mut has_yield = false;
        for child in ast.children_of(id) {
            if matches!(child.kind.as_str(), "break" | "return") {
                has_exit = true;
            }
            if matches!(child.kind.as_str(), "call" | "method_call") {
                if YIELD_CALLS
                    .iter()
                    .any(|y| child.name == *y || child.name.ends_with(&format!(":{y}")))
                {
                    has_yield = true;
                }
            }
            let (e, y) = subtree_has_exit_or_yield(ast, child.id);
            has_exit |= e;
            has_yield |= y;
        }
        (has_exit, has_yield)
    }

    for entry in entries {
        if entry.kind == "while" {
            if let Some(cond) = ast.first_in_slot(entry.id, "cond") {
                if cond.kind == "const_bool" && cond.name == "true" {
                    let (has_exit, has_yield) = ast
                        .first_in_slot(entry.id, "body")
                        .map(|b| subtree_has_exit_or_yield(ast, b.id))
                        .unwrap_or((false, false));
                    if !has_exit && !has_yield {
                        let span = ast.span(entry);
                        diagnostics.push(Diagnostic {
                            code: "UNBOUNDED_LOOP",
                            title: "Possibly unbounded loop".to_owned(),
                            severity: Severity::Warning,
                            confidence: Confidence::Medium,
                            source: DiagnosticSource::Heuristic,
                            message: "`while true do` has no visible `break`, `return`, or yield (`task.wait`)."
                                .to_owned(),
                            explanation: "In Roblox, an infinite loop without yielding can freeze the game thread and trigger script timeout exhaustion."
                                .to_owned(),
                            technical_detail: "No `break`, `return`, `task.wait`, `wait`, or `coroutine.yield` found inside loop body AST."
                                .to_owned(),
                            evidence: format!("Line {}", span.line),
                            suggestion: "Add a `task.wait(...)` yield or a clear exit condition (`break`/`return`). If a helper function yields, this warning may be a false positive."
                                .to_owned(),
                            line: Some(span.line),
                            span: span.byte_range(),
                            cfg_function: None,
                            cfg_node: None,
                        });
                    }
                }
            }
        }
    }
}

fn run_optional_nil_access_check(
    ast: &AstView<'_>,
    entries: &[AstEntry],
    _functions: &[CfgGraph],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut optional_vars: HashMap<SymbolId, (String, usize)> = HashMap::new();
    for entry in entries {
        if entry.kind == "local" {
            if let (Some(var), Some(init)) = (
                ast.first_in_slot(entry.id, "var"),
                ast.first_in_slot(entry.id, "init"),
            ) {
                if var.symbol_id != 0
                    && matches!(init.kind.as_str(), "call" | "method_call")
                    && OPTIONAL_LOOKUP_METHODS
                        .iter()
                        .any(|m| init.name.ends_with(m))
                {
                    optional_vars.insert(var.symbol_id, (var.name.clone(), init.line));
                }
            }
        }
    }

    if optional_vars.is_empty() {
        return;
    }

    // Simple conservative guard detection: any `if` mentioning the symbol counts as guarded.
    let mut guarded_symbols: HashSet<SymbolId> = HashSet::new();
    fn collect_guards(ast: &AstView<'_>, id: u32, out: &mut HashSet<SymbolId>) {
        for child in ast.children_of(id) {
            if child.kind == "local_ref" && child.symbol_id != 0 {
                out.insert(child.symbol_id);
            }
            collect_guards(ast, child.id, out);
        }
    }
    for entry in entries {
        if entry.kind == "if" || entry.kind == "if_else_expr" {
            if let Some(cond) = ast.first_in_slot(entry.id, "cond") {
                if cond.kind == "local_ref" && cond.symbol_id != 0 {
                    guarded_symbols.insert(cond.symbol_id);
                }
                collect_guards(ast, cond.id, &mut guarded_symbols);
            }
        }
    }

    let mut reported: HashSet<SymbolId> = HashSet::new();
    for entry in entries {
        if matches!(entry.kind.as_str(), "index" | "index_expr") {
            if let Some(base) = ast.first_in_slot(entry.id, "base") {
                if base.kind == "local_ref"
                    && optional_vars.contains_key(&base.symbol_id)
                    && !guarded_symbols.contains(&base.symbol_id)
                    && reported.insert(base.symbol_id)
                {
                    let (ref var_name, decl_line) = optional_vars[&base.symbol_id];
                    let span = ast.span(entry);
                    diagnostics.push(Diagnostic {
                        code: "POSSIBLE_NIL_ACCESS",
                        title: format!("Possible nil access on `{var_name}`"),
                        severity: Severity::Warning,
                        confidence: Confidence::Low,
                        source: DiagnosticSource::Heuristic,
                        message: format!(
                            "`{var_name}` comes from a lookup that can return nil, and is indexed without a visible guard."
                        ),
                        explanation: "Methods like `FindFirstChild` and `GetAttribute` return `nil` when nothing matches. Indexing `nil` raises a runtime error."
                            .to_owned(),
                        technical_detail: format!(
                            "AstLocal #{} (`{var_name}`) initialized on line {decl_line} from an optional lookup, indexed on line {} with no `if` guard mentioning it.",
                            base.symbol_id, span.line
                        ),
                        evidence: format!("Line {} (`{}`)", span.line, ast.snippet(entry, 32)),
                        suggestion: format!("Check `if {var_name} then` before indexing it, or use `assert` if it must exist."),
                        line: Some(span.line),
                        span: span.byte_range(),
                        cfg_function: None,
                        cfg_node: None,
                    });
                }
            }
        }
    }
}

fn run_event_connection_check(
    ast: &AstView<'_>,
    entries: &[AstEntry],
    _functions: &[CfgGraph],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let has_disconnect = entries
        .iter()
        .any(|e| e.kind == "method_call" && e.name.ends_with(":Disconnect"));
    if has_disconnect {
        return;
    }

    for entry in entries {
        if entry.kind == "method_call" && entry.name.ends_with(":Connect") {
            let span = ast.span(entry);
            diagnostics.push(Diagnostic {
                code: "RETAINED_CONNECTION",
                title: "Event connection without :Disconnect()".to_owned(),
                severity: Severity::Info,
                confidence: Confidence::Low,
                source: DiagnosticSource::Heuristic,
                message: format!("`{}` has no visible `:Disconnect()` in this snippet.", entry.name),
                explanation: "Long-lived event connections can leak memory if their target objects outlive the script or are recreated repeatedly. Destruction of the connected instance automatically disconnects it in Roblox."
                    .to_owned(),
                technical_detail: "No `*:Disconnect()` method call found anywhere in this document AST."
                    .to_owned(),
                evidence: format!("Line {}: `{}`", span.line, ast.snippet(entry, 36)),
                suggestion: "Store the returned RBXScriptConnection and call `:Disconnect()` during cleanup if this listener can be created multiple times.".to_owned(),
                line: Some(span.line),
                span: span.byte_range(),
                cfg_function: None,
                cfg_node: None,
            });
        }
    }
}

fn attach_cfg_locations(functions: &[CfgGraph], diagnostics: &mut [Diagnostic]) {
    for diag in diagnostics.iter_mut() {
        if diag.cfg_function.is_some() && diag.cfg_node.is_some() {
            continue;
        }
        let target_byte = diag.span.start;
        // Prefer the most specific (non-<script>) function whose span contains target_byte
        let mut best: Option<(FunctionId, NodeId, usize)> = None;
        for cfg in functions {
            for node in &cfg.nodes {
                if matches!(node.kind, CfgNodeKind::Start | CfgNodeKind::Exit) {
                    continue;
                }
                if node.span.contains(target_byte) {
                    let size = node.span.len().max(1);
                    let replace = match best {
                        None => true,
                        Some((bf, _, bs)) => (cfg.function_id != 0 && bf == 0) || size < bs,
                    };
                    if replace {
                        best = Some((cfg.function_id, node.id, size));
                    }
                }
            }
        }
        if let Some((func_id, node_id, _)) = best {
            diag.cfg_function = Some(func_id);
            diag.cfg_node = Some(node_id);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::analyze;
    use crate::model::{CfgEdgeKind, CfgNodeKind, Severity};

    #[test]
    fn accepts_luau_type_annotations_without_running_source() {
        let source = r#"
type Greeter = (name: string) -> string
local greet: Greeter = function(name: string): string
    if name ~= "" then
        return "Hello, " .. name
    end
    return name
end
return greet("Luau")
"#;

        let result = analyze(source);

        assert_eq!(result.error_count(), 0);
        let greet_fn = result
            .functions
            .iter()
            .find(|f| f.name == "greet")
            .expect("greet function should be extracted");
        assert!(
            greet_fn
                .nodes
                .iter()
                .any(|n| n.kind == CfgNodeKind::Condition)
        );
        assert!(greet_fn.edges.iter().any(|e| e.kind == CfgEdgeKind::True));
        assert!(greet_fn.edges.iter().any(|e| e.kind == CfgEdgeKind::False));
    }

    #[test]
    fn builds_loop_cfg_with_back_edge_and_exit() {
        let source = r#"
local function countUp(limit: number)
    local i = 0
    while i < limit do
        i += 1
    end
    return i
end
"#;
        let result = analyze(source);
        assert_eq!(result.error_count(), 0);
        let cfg = result
            .functions
            .iter()
            .find(|f| f.name == "countUp")
            .expect("countUp function missing");
        assert!(cfg.nodes.iter().any(|n| n.kind == CfgNodeKind::LoopHeader));
        assert!(cfg.edges.iter().any(|e| e.kind == CfgEdgeKind::LoopBack));
        assert!(cfg.edges.iter().any(|e| e.kind == CfgEdgeKind::LoopExit));
    }

    #[test]
    fn reports_unreachable_code_after_return() {
        let source = r#"
local function foo(flag: boolean)
    if flag then
        return 1
    else
        return 2
    end
    local x = 3
    return x
end
return foo(true)
"#;
        let result = analyze(source);
        assert_eq!(result.error_count(), 0);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "UNREACHABLE_CODE"),
            "expected UNREACHABLE_CODE in {:?}",
            result.diagnostics
        );
    }

    #[test]
    fn reports_constant_condition_and_unbounded_loop() {
        let source = r#"
if true then
    print("always")
end

while true do
    local a = 1
    print(a)
end
"#;
        let result = analyze(source);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "CONSTANT_CONDITION")
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "UNBOUNDED_LOOP")
        );
    }

    #[test]
    fn reports_unused_and_shadowed_locals() {
        let source = r#"
local total = 10
local function update()
    local total = 20
    local unusedValue = 30
    return total
end
return update() + total
"#;
        let result = analyze(source);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "SHADOWED_LOCAL")
        );
        assert!(result.diagnostics.iter().any(|d| d.code == "UNUSED_LOCAL"));
    }

    #[test]
    fn reports_incomplete_input_with_a_source_span() {
        let source = "local title = \"雪\"\nlocal function greet(name: string)\n    if name then\n        return title\n";
        let result = analyze(source);
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
            .expect("incomplete function should report a parser error");

        assert_eq!(diagnostic.line, Some(5), "{}", diagnostic.message);
        assert_eq!(diagnostic.span, source.len()..source.len());
    }

    #[test]
    fn reports_parser_line_as_utf8_byte_span() {
        let source = "local title = \"雪\"; local answer: number = )\n";
        let result = analyze(source);
        let diagnostic = result
            .diagnostics
            .first()
            .expect("invalid expression should report a parser diagnostic");

        assert_eq!(diagnostic.line, Some(1), "{}", diagnostic.message);
        assert_eq!(&source[diagnostic.span.clone()], ")");
        assert!(diagnostic.span.start > source.find('雪').unwrap());
    }

    #[test]
    fn empty_input_has_a_clear_diagnostic() {
        let result = analyze(" \n");
        let diagnostic = result
            .diagnostics
            .first()
            .expect("empty source should be reported");

        assert_eq!(diagnostic.message, "No source code to analyze.");
        assert_eq!(diagnostic.line, None);
        assert_eq!(diagnostic.span, 0..0);
    }

    #[test]
    fn tracks_roblox_globals_and_optional_nil_access() {
        let source = r#"
local part = workspace:FindFirstChild("Door")
local color = part.BrickColor
print(color)
"#;
        let result = analyze(source);
        assert!(result.roblox_globals_used.contains(&"workspace".to_owned()));
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "POSSIBLE_NIL_ACCESS")
        );
    }
}
