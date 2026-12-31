use super::*;

pub(super) fn run_unreachable_check(functions: &[CfgGraph], diagnostics: &mut Vec<Diagnostic>) {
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

pub(super) fn run_constant_condition_check(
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

pub(super) fn run_shadowed_local_check(
    ast: &AstView<'_>,
    root: &AstEntry,
    diagnostics: &mut Vec<Diagnostic>,
) {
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

pub(super) fn run_unused_local_check(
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

pub(super) fn run_unbounded_loop_check(
    ast: &AstView<'_>,
    entries: &[AstEntry],
    _functions: &[CfgGraph],
    diagnostics: &mut Vec<Diagnostic>,
) {
    fn subtree_has_exit_or_yield(
        ast: &AstView<'_>,
        id: u32,
        break_exits_outer_loop: bool,
    ) -> (bool, bool) {
        let mut has_exit = false;
        let mut has_yield = false;
        for child in ast.children_of(id) {
            // A nested function/callback is not executed by the loop itself.
            if child.kind == "func_expr" {
                continue;
            }
            if child.kind == "break" && break_exits_outer_loop {
                has_exit = true;
            }
            if child.kind == "return" {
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
            // `break` inside a nested loop only exits that inner loop; `return`
            // and yields inside it still belong to the outer function.
            let child_break_counts = break_exits_outer_loop
                && !matches!(child.kind.as_str(), "while" | "repeat" | "for" | "for_in");
            let (e, y) = subtree_has_exit_or_yield(ast, child.id, child_break_counts);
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
                        .map(|b| subtree_has_exit_or_yield(ast, b.id, true))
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
                            technical_detail: "No `break`, `return`, `task.wait`, `wait`, or `coroutine.yield` found inside loop body AST (breaks belonging only to inner loops are ignored)."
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
fn entry_is_within(ast: &AstView<'_>, mut entry_id: u32, ancestor_id: u32) -> bool {
    loop {
        if entry_id == ancestor_id {
            return true;
        }
        let Some(entry) = ast.entries.get(entry_id as usize) else {
            return false;
        };
        if entry.parent == NO_PARENT {
            return false;
        }
        entry_id = entry.parent;
    }
}

fn is_local_symbol(entry: Option<&AstEntry>, symbol: SymbolId) -> bool {
    entry.is_some_and(|e| e.kind == "local_ref" && e.symbol_id == symbol)
}

fn is_const_nil(entry: Option<&AstEntry>) -> bool {
    entry.is_some_and(|e| e.kind == "const_nil")
}

/// True when the condition being truthy proves `symbol` is not nil.
fn condition_positive_guard(ast: &AstView<'_>, cond: &AstEntry, symbol: SymbolId) -> bool {
    if cond.kind == "local_ref" {
        return cond.symbol_id == symbol;
    }
    if cond.kind == "binary" {
        let left = ast.first_in_slot(cond.id, "left");
        let right = ast.first_in_slot(cond.id, "right");
        match cond.detail.as_str() {
            "~=" | "!=" => {
                if is_local_symbol(left, symbol) && is_const_nil(right) {
                    return true;
                }
                if is_local_symbol(right, symbol) && is_const_nil(left) {
                    return true;
                }
            }
            "and" => {
                return left.is_some_and(|l| condition_positive_guard(ast, l, symbol))
                    || right.is_some_and(|r| condition_positive_guard(ast, r, symbol));
            }
            _ => {}
        }
    }
    false
}

/// True when the condition being truthy means `symbol` is nil (for early-exit guards).
fn condition_negative_guard(ast: &AstView<'_>, cond: &AstEntry, symbol: SymbolId) -> bool {
    if cond.kind == "unary" && cond.detail == "not" {
        let inner = ast.first_in_slot(cond.id, "expr");
        return is_local_symbol(inner, symbol);
    }
    if cond.kind == "binary" {
        let left = ast.first_in_slot(cond.id, "left");
        let right = ast.first_in_slot(cond.id, "right");
        match cond.detail.as_str() {
            "==" => {
                if is_local_symbol(left, symbol) && is_const_nil(right) {
                    return true;
                }
                if is_local_symbol(right, symbol) && is_const_nil(left) {
                    return true;
                }
            }
            "or" => {
                return left.is_some_and(|l| condition_negative_guard(ast, l, symbol))
                    || right.is_some_and(|r| condition_negative_guard(ast, r, symbol));
            }
            _ => {}
        }
    }
    false
}

fn statement_always_exits(ast: &AstView<'_>, stmt: &AstEntry) -> bool {
    match stmt.kind.as_str() {
        "return" | "break" | "continue" => true,
        "expr_stat" => ast
            .first_in_slot(stmt.id, "expr")
            .is_some_and(|expr| expr.kind == "call" && expr.name == "error"),
        _ => false,
    }
}

fn block_always_exits(ast: &AstView<'_>, block: &AstEntry) -> bool {
    let stmts: Vec<&AstEntry> = ast.children_in_slot(block.id, "body").collect();
    stmts
        .last()
        .is_some_and(|last| statement_always_exits(ast, last))
}

fn access_is_guarded(
    ast: &AstView<'_>,
    entries: &[AstEntry],
    access: &AstEntry,
    symbol: SymbolId,
) -> bool {
    for guard in entries {
        match guard.kind.as_str() {
            "if" => {
                let Some(cond) = ast.first_in_slot(guard.id, "cond") else {
                    continue;
                };
                let positive = condition_positive_guard(ast, cond, symbol);
                let negative = condition_negative_guard(ast, cond, symbol);
                if positive {
                    if let Some(then_block) = ast.first_in_slot(guard.id, "then") {
                        if entry_is_within(ast, access.id, then_block.id) {
                            return true;
                        }
                    }
                    // `if x then ... else return end; x.Field`
                    if guard.end <= access.start {
                        if let Some(else_entry) = ast.first_in_slot(guard.id, "else") {
                            if else_entry.kind == "block" && block_always_exits(ast, else_entry) {
                                return true;
                            }
                        }
                    }
                }
                if negative && guard.end <= access.start {
                    if let Some(then_block) = ast.first_in_slot(guard.id, "then") {
                        if then_block.kind == "block" && block_always_exits(ast, then_block) {
                            return true;
                        }
                    }
                }
            }
            "if_else_expr" => {
                let Some(cond) = ast.first_in_slot(guard.id, "cond") else {
                    continue;
                };
                if condition_positive_guard(ast, cond, symbol) {
                    if let Some(true_expr) = ast.first_in_slot(guard.id, "then") {
                        if entry_is_within(ast, access.id, true_expr.id) {
                            return true;
                        }
                    }
                }
            }
            // `assert(x ~= nil)` or `assert(x)` before the access throws when
            // the value is nil, so every later access is guarded.
            "expr_stat" if guard.end <= access.start => {
                let Some(expr) = ast.first_in_slot(guard.id, "expr") else {
                    continue;
                };
                if expr.kind == "call" && expr.name == "assert" {
                    if let Some(arg) = ast.first_in_slot(expr.id, "arg") {
                        if condition_positive_guard(ast, arg, symbol) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

pub(super) fn run_optional_nil_access_check(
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

    let mut reported: HashSet<SymbolId> = HashSet::new();
    for entry in entries {
        if matches!(entry.kind.as_str(), "index" | "index_expr") {
            if let Some(base) = ast.first_in_slot(entry.id, "base") {
                if base.kind == "local_ref"
                    && optional_vars.contains_key(&base.symbol_id)
                    && !access_is_guarded(ast, entries, entry, base.symbol_id)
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
                            "AstLocal #{} (`{var_name}`) initialized on line {decl_line} from an optional lookup, indexed on line {} before any guard that dominates this access.",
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
pub(super) fn run_event_connection_check(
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

    let is_stored = |entry: &AstEntry| -> bool {
        // `local connection = obj:Connect(...)` or `connection = obj:Connect(...)`
        // keeps the connection in a variable that cleanup code can disconnect.
        let mut parent = entry.parent;
        while parent != NO_PARENT {
            let Some(p) = entries.get(parent as usize) else {
                return false;
            };
            if matches!(p.kind.as_str(), "local" | "assign") && entry_is_within(ast, entry.id, p.id) {
                let in_init = ast
                    .first_in_slot(p.id, "init")
                    .is_some_and(|init| entry_is_within(ast, entry.id, init.id));
                if in_init {
                    return true;
                }
            }
            parent = p.parent;
        }
        false
    };

    for entry in entries {
        if entry.kind == "method_call" && entry.name.ends_with(":Connect") {
            if is_stored(entry) {
                continue;
            }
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

pub(super) fn attach_cfg_locations(functions: &[CfgGraph], diagnostics: &mut [Diagnostic]) {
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
