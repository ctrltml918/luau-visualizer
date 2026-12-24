use std::collections::{BTreeMap, HashMap};

use crate::model::{AnalysisResult, CfgEdge, CfgEdgeKind, CfgNodeKind, FunctionId, NodeId};

#[derive(Clone, Debug)]
pub struct CallFrame {
    pub return_function: FunctionId,
    pub return_node: NodeId,
}

#[derive(Clone, Debug)]
pub struct StaticValue {
    pub summary: String,
    pub is_unknown: bool,
}

#[derive(Clone, Debug)]
pub struct WalkthroughSnapshot {
    pub function_id: FunctionId,
    pub node_id: NodeId,
    pub edge_taken: Option<(FunctionId, NodeId, NodeId)>,
    pub call_stack: Vec<CallFrame>,
    pub loop_counts: HashMap<(FunctionId, NodeId), usize>,
    pub env: BTreeMap<String, StaticValue>,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct WalkthroughState {
    pub active: bool,
    pub revision: u64,
    pub loop_limit: usize,
    pub history: Vec<WalkthroughSnapshot>,
    pub cursor: usize,
    pub status_note: String,
}

impl Default for WalkthroughState {
    fn default() -> Self {
        Self {
            active: false,
            revision: 0,
            loop_limit: 3,
            history: Vec::new(),
            cursor: 0,
            status_note: "Walkthrough idle".to_owned(),
        }
    }
}

impl WalkthroughState {
    pub fn start(&mut self, result: &AnalysisResult, function_id: FunctionId) {
        let Some(cfg) = result
            .functions
            .iter()
            .find(|f| f.function_id == function_id)
        else {
            return;
        };
        let mut env = BTreeMap::new();
        for param in &cfg.params {
            env.insert(
                param.clone(),
                StaticValue {
                    summary: "unknown (caller argument)".to_owned(),
                    is_unknown: true,
                },
            );
        }
        let snapshot = WalkthroughSnapshot {
            function_id,
            node_id: cfg.entry,
            edge_taken: None,
            call_stack: Vec::new(),
            loop_counts: HashMap::new(),
            env,
            note: format!("Started static walkthrough at `{}`.", cfg.name),
        };
        self.active = true;
        self.revision = result.revision;
        self.history = vec![snapshot];
        self.cursor = 0;
        self.status_note = format!("Step 1 · Entered `{}` (no code executed)", cfg.name);
    }

    pub fn exit(&mut self) {
        self.active = false;
        self.history.clear();
        self.cursor = 0;
        self.status_note = "Walkthrough closed".to_owned();
    }

    pub fn invalidate_if_stale(&mut self, current_revision: u64) {
        if self.active && self.revision != current_revision {
            self.active = false;
            self.history.clear();
            self.cursor = 0;
            self.status_note = "Walkthrough reset because source changed.".to_owned();
        }
    }

    pub fn current(&self) -> Option<&WalkthroughSnapshot> {
        if !self.active {
            return None;
        }
        self.history.get(self.cursor)
    }

    pub fn back(&mut self) -> bool {
        if self.active && self.cursor > 0 {
            self.cursor -= 1;
            self.status_note = format!("Stepped back to step {}", self.cursor + 1);
            true
        } else {
            false
        }
    }

    pub fn restart(&mut self, result: &AnalysisResult, function_id: FunctionId) {
        self.start(result, function_id);
    }

    pub fn outgoing_choices<'a>(&self, result: &'a AnalysisResult) -> Vec<CfgEdge> {
        let Some(snap) = self.current() else {
            return Vec::new();
        };
        let Some(cfg) = result
            .functions
            .iter()
            .find(|f| f.function_id == snap.function_id)
        else {
            return Vec::new();
        };
        cfg.outgoing(snap.node_id).into_iter().cloned().collect()
    }

    pub fn can_enter_call(&self, result: &AnalysisResult) -> Option<(FunctionId, String)> {
        let snap = self.current()?;
        let cfg = result
            .functions
            .iter()
            .find(|f| f.function_id == snap.function_id)?;
        let node = cfg.nodes.get(snap.node_id)?;
        if node.kind == CfgNodeKind::Call {
            let target = node.target_function?;
            let target_cfg = result.functions.iter().find(|f| f.function_id == target)?;
            Some((target, target_cfg.name.clone()))
        } else {
            None
        }
    }

    pub fn step_edge(&mut self, result: &AnalysisResult, edge: &CfgEdge) -> bool {
        let Some(current) = self.current().cloned() else {
            return false;
        };
        let Some(cfg) = result
            .functions
            .iter()
            .find(|f| f.function_id == current.function_id)
        else {
            return false;
        };

        let mut next_loops = current.loop_counts.clone();
        if edge.kind == CfgEdgeKind::LoopBack || edge.kind == CfgEdgeKind::LoopEnter {
            let count = next_loops
                .entry((current.function_id, edge.to))
                .or_insert(0);
            *count += 1;
            if *count > self.loop_limit && edge.kind == CfgEdgeKind::LoopEnter {
                self.status_note = format!(
                    "Loop limit ({}) reached. Choose Done to exit the loop.",
                    self.loop_limit
                );
                return false;
            }
        }

        let next_node = &cfg.nodes[edge.to];
        let mut next_env = current.env.clone();
        if let Some(ref eff) = next_node.effect {
            next_env.insert(
                eff.var_name.clone(),
                StaticValue {
                    summary: eff.value_summary.clone(),
                    is_unknown: eff.is_unknown,
                },
            );
        }

        // Handle returning from a nested entered call frame
        let (target_fn, target_node, next_stack, note) =
            if next_node.kind == CfgNodeKind::Exit && !current.call_stack.is_empty() {
                let mut stack = current.call_stack.clone();
                let frame = stack.pop().unwrap();
                let caller_name = result
                    .functions
                    .iter()
                    .find(|f| f.function_id == frame.return_function)
                    .map(|f| f.name.as_str())
                    .unwrap_or("caller");
                (
                    frame.return_function,
                    frame.return_node,
                    stack,
                    format!("Returned to `{caller_name}`."),
                )
            } else {
                let choice_text = match edge.kind {
                    CfgEdgeKind::Next => next_node.explanation.clone(),
                    other => format!("Chose {} → {}", other.label(), next_node.label),
                };
                (
                    current.function_id,
                    edge.to,
                    current.call_stack,
                    choice_text,
                )
            };

        self.push_snapshot(WalkthroughSnapshot {
            function_id: target_fn,
            node_id: target_node,
            edge_taken: Some((current.function_id, edge.from, edge.to)),
            call_stack: next_stack,
            loop_counts: next_loops,
            env: next_env,
            note,
        });
        true
    }

    pub fn enter_call(&mut self, result: &AnalysisResult) -> bool {
        let Some(current) = self.current().cloned() else {
            return false;
        };
        let Some((target_fn, target_name)) = self.can_enter_call(result) else {
            return false;
        };
        let Some(caller_cfg) = result
            .functions
            .iter()
            .find(|f| f.function_id == current.function_id)
        else {
            return false;
        };
        let return_node = caller_cfg
            .outgoing(current.node_id)
            .first()
            .map(|e| e.to)
            .unwrap_or(caller_cfg.exit);

        let Some(target_cfg) = result.functions.iter().find(|f| f.function_id == target_fn) else {
            return false;
        };

        let mut stack = current.call_stack;
        stack.push(CallFrame {
            return_function: current.function_id,
            return_node,
        });

        let mut env = BTreeMap::new();
        for param in &target_cfg.params {
            env.insert(
                param.clone(),
                StaticValue {
                    summary: "unknown (argument)".to_owned(),
                    is_unknown: true,
                },
            );
        }

        self.push_snapshot(WalkthroughSnapshot {
            function_id: target_fn,
            node_id: target_cfg.entry,
            edge_taken: None,
            call_stack: stack,
            loop_counts: current.loop_counts,
            env,
            note: format!("Entered known call `{target_name}`."),
        });
        true
    }

    pub fn next_default(&mut self, result: &AnalysisResult) -> bool {
        let choices = self.outgoing_choices(result);
        if choices.is_empty() {
            self.status_note = "Reached the end of this function.".to_owned();
            return false;
        }
        // If at a branch decision, prefer True/LoopEnter only when unambiguous; otherwise take first
        let edge = choices[0].clone();
        self.step_edge(result, &edge)
    }

    fn push_snapshot(&mut self, snapshot: WalkthroughSnapshot) {
        self.history.truncate(self.cursor + 1);
        self.status_note = format!("Step {} · {}", self.history.len() + 1, snapshot.note);
        self.history.push(snapshot);
        self.cursor = self.history.len() - 1;
    }

    pub fn is_edge_visited(&self, function_id: FunctionId, from: NodeId, to: NodeId) -> bool {
        if !self.active || self.history.is_empty() {
            return false;
        }
        let end = self.cursor.min(self.history.len() - 1);
        self.history[..=end]
            .iter()
            .any(|s| s.edge_taken == Some((function_id, from, to)))
    }

    pub fn is_node_visited(&self, function_id: FunctionId, node_id: NodeId) -> bool {
        if !self.active || self.history.is_empty() {
            return false;
        }
        let end = self.cursor.min(self.history.len() - 1);
        self.history[..=end]
            .iter()
            .any(|s| s.function_id == function_id && s.node_id == node_id)
    }
}

#[cfg(test)]
mod tests {
    use super::WalkthroughState;
    use crate::analysis::analyze_with_revision;
    use crate::model::CfgEdgeKind;

    #[test]
    fn idle_walkthrough_visited_checks_do_not_panic() {
        let wt = WalkthroughState::default();
        assert!(!wt.is_edge_visited(0, 0, 1));
        assert!(!wt.is_node_visited(0, 0));
    }

    #[test]
    fn walks_branch_backtracks_and_respects_source_changes() {
        let source = r#"
local function decide(flag: boolean)
    if flag then
        return "yes"
    else
        return "no"
    end
end
"#;
        let result = analyze_with_revision(source, 1);
        let func_id = result
            .functions
            .iter()
            .find(|f| f.name == "decide")
            .unwrap()
            .function_id;
        let mut wt = WalkthroughState::default();
        wt.start(&result, func_id);
        assert!(wt.next_default(&result)); // Start -> Condition

        let choices = wt.outgoing_choices(&result);
        assert_eq!(choices.len(), 2);
        let false_edge = choices
            .iter()
            .find(|e| e.kind == CfgEdgeKind::False)
            .cloned()
            .unwrap();
        assert!(wt.step_edge(&result, &false_edge));
        let node_after_false = wt.current().unwrap().node_id;

        assert!(wt.back());
        let true_edge = choices
            .iter()
            .find(|e| e.kind == CfgEdgeKind::True)
            .cloned()
            .unwrap();
        assert!(wt.step_edge(&result, &true_edge));
        assert_ne!(wt.current().unwrap().node_id, node_after_false);

        wt.invalidate_if_stale(2);
        assert!(!wt.active);
    }

    #[test]
    fn enforces_loop_limit_and_allows_exit() {
        let source = r#"
local function spin()
    local n = 0
    while n < 10 do
        n = n + 1
    end
    return n
end
"#;
        let result = analyze_with_revision(source, 1);
        let func_id = result
            .functions
            .iter()
            .find(|f| f.name == "spin")
            .unwrap()
            .function_id;
        let mut wt = WalkthroughState::default();
        wt.loop_limit = 2;
        wt.start(&result, func_id);

        assert!(wt.next_default(&result)); // Start -> local n = 0
        assert!(wt.next_default(&result)); // local n = 0 -> while

        // Enter loop twice, then hit limit on the 3rd attempt
        for attempt in 0..3 {
            let enter = wt
                .outgoing_choices(&result)
                .into_iter()
                .find(|e| e.kind == CfgEdgeKind::LoopEnter)
                .unwrap();
            let ok = wt.step_edge(&result, &enter);
            if attempt < 2 {
                assert!(ok, "attempt {attempt} should succeed");
                assert!(wt.next_default(&result)); // body -> back to while
            } else {
                assert!(!ok, "attempt {attempt} should hit loop limit");
            }
        }

        let exit_edge = wt
            .outgoing_choices(&result)
            .into_iter()
            .find(|e| e.kind == CfgEdgeKind::LoopExit)
            .unwrap();
        assert!(wt.step_edge(&result, &exit_edge));
    }

    #[test]
    fn enters_and_returns_from_known_call() {
        let source = r#"
local function helper()
    return 42
end
local function main()
    helper()
    return 0
end
"#;
        let result = analyze_with_revision(source, 1);
        let main_id = result
            .functions
            .iter()
            .find(|f| f.name == "main")
            .unwrap()
            .function_id;
        let mut wt = WalkthroughState::default();
        wt.start(&result, main_id);
        assert!(wt.next_default(&result)); // Start -> helper() call
        assert!(wt.can_enter_call(&result).is_some());
        assert!(wt.enter_call(&result));
        assert_ne!(wt.current().unwrap().function_id, main_id);
        assert!(wt.next_default(&result)); // helper Start -> return 42
        assert!(wt.next_default(&result)); // return 42 -> Exit -> back to main
        assert_eq!(wt.current().unwrap().function_id, main_id);
    }
}
