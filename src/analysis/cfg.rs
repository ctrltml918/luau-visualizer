use super::functions::FunctionResolver;
use super::*;

#[derive(Clone)]
struct LoopContext {
    break_target: NodeId,
    continue_target: NodeId,
}

pub(super) struct CfgBuilder<'a> {
    ast: &'a AstView<'a>,
    graph: CfgGraph,
    resolver: &'a FunctionResolver<'a>,
    loop_stack: Vec<LoopContext>,
}

impl<'a> CfgBuilder<'a> {
    pub(super) fn new(
        ast: &'a AstView<'a>,
        function_id: FunctionId,
        name: String,
        signature: String,
        span: Span,
        params: Vec<String>,
        resolver: &'a FunctionResolver<'a>,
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
            resolver,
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

    pub(super) fn build_block(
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
                self.graph.nodes[id].target_function =
                    self.resolver.def_to_fn.get(&stat.id).copied();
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
                let resolved_target = call_target
                    .as_ref()
                    .and_then(|call| self.resolver.resolve_call(call, call.start));
                let (kind, explanation) = if let Some(ref call) = call_target {
                    let callee = &call.name;
                    if resolved_target.is_some() {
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
                if let Some(call) = call_target {
                    self.graph.nodes[id].target_function = resolved_target;
                    self.graph.nodes[id].callee_name = Some(call.name);
                }
                self.graph.nodes[id].effect = infer_static_effect(self.ast, stat);
                self.connect_all(&incoming, id);
                vec![(id, CfgEdgeKind::Next)]
            }
        }
    }

    pub(super) fn finish(mut self, tail: Vec<(NodeId, CfgEdgeKind)>) -> CfgGraph {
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

#[derive(Clone)]
pub(super) struct PrimaryCall {
    pub(super) name: String,
    pub(super) callee_symbol: u32,
    pub(super) start: usize,
}

fn find_primary_call(ast: &AstView<'_>, stat: &AstEntry) -> Option<PrimaryCall> {
    let mut call_expr: Option<&AstEntry> = None;
    if stat.kind == "expr_stat" {
        if let Some(expr) = ast.first_in_slot(stat.id, "expr") {
            if matches!(expr.kind.as_str(), "call" | "method_call") && !expr.name.is_empty() {
                call_expr = Some(expr);
            }
        }
    }
    if call_expr.is_none() {
        for child in ast.children_of(stat.id) {
            if child.slot == "init" || child.slot == "expr" {
                if matches!(child.kind.as_str(), "call" | "method_call") && !child.name.is_empty() {
                    call_expr = Some(child);
                    break;
                }
            }
        }
    }
    let expr = call_expr?;
    let callee_symbol = ast
        .first_in_slot(expr.id, "callee")
        .filter(|c| c.kind == "local_ref")
        .map(|c| c.symbol_id)
        .unwrap_or(0);
    Some(PrimaryCall {
        name: expr.name.clone(),
        callee_symbol,
        start: expr.start,
    })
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
