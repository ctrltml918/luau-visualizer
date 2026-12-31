use std::collections::HashSet;
use std::ops::Range;

use crate::luau_bridge::{AstEntry, parse_luau};
use crate::model::Diagnostic;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub span: Range<usize>,
    pub replacement: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixSuggestion {
    pub title: String,
    pub detail: String,
    pub edits: Vec<TextEdit>,
}

/// Applies non-overlapping text edits to the source. Edits outside valid ranges are ignored.
pub fn apply_edits(source: &str, edits: &[TextEdit]) -> String {
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| e.span.start);
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for edit in sorted {
        let start = edit.span.start.min(source.len());
        let end = edit.span.end.min(source.len());
        if start < cursor
            || end < start
            || !source.is_char_boundary(start)
            || !source.is_char_boundary(end)
        {
            continue;
        }
        out.push_str(&source[cursor..start]);
        out.push_str(&edit.replacement);
        cursor = end;
    }
    out.push_str(&source[cursor..]);
    out
}

const STATEMENT_KINDS: &[&str] = &[
    "local",
    "local_function",
    "function",
    "if",
    "while",
    "repeat",
    "for",
    "for_in",
    "return",
    "break",
    "continue",
    "assign",
    "compound_assign",
    "type_alias",
    "expr_stat",
];

fn children_of(entries: &[AstEntry], parent: u32) -> Vec<&AstEntry> {
    entries.iter().filter(|e| e.parent == parent).collect()
}

fn innermost_entry_at(entries: &[AstEntry], target: usize) -> Option<&AstEntry> {
    entries
        .iter()
        .filter(|e| e.start <= target && target < e.end && e.kind != "block")
        .min_by_key(|e| e.end.saturating_sub(e.start))
}

fn child_in_slot<'a>(
    entries: &'a [AstEntry],
    parent: &AstEntry,
    slot: &str,
) -> Option<&'a AstEntry> {
    entries
        .iter()
        .find(|e| e.parent == parent.id && e.slot == slot)
}

fn ancestor_statement<'a>(
    entries: &'a [AstEntry],
    mut entry: &'a AstEntry,
) -> Option<&'a AstEntry> {
    loop {
        if STATEMENT_KINDS.contains(&entry.kind.as_str()) {
            return Some(entry);
        }
        if entry.parent == u32::MAX {
            return None;
        }
        entry = entries.get(entry.parent as usize)?;
    }
}

fn line_start_of(source: &str, byte: usize) -> usize {
    let byte = byte.min(source.len());
    source[..byte].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

fn line_end_incl_newline(source: &str, byte: usize) -> usize {
    let byte = byte.min(source.len());
    match source[byte..].find('\n') {
        Some(off) => byte + off + 1,
        None => source.len(),
    }
}

fn line_indent(source: &str, line_start: usize) -> String {
    source[line_start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn full_line_span(source: &str, span: &Range<usize>) -> Option<Range<usize>> {
    let start = line_start_of(source, span.start);
    let end = line_end_incl_newline(source, span.end);
    let prefix = &source[start..span.start.min(source.len())];
    if !prefix.trim().is_empty() {
        return None;
    }
    let mut suffix_end = end;
    if source[..end].ends_with('\n') {
        suffix_end -= 1;
    }
    if suffix_end > 0 && source[..suffix_end].ends_with('\r') {
        suffix_end -= 1;
    }
    let suffix = if suffix_end >= span.end {
        &source[span.end.min(suffix_end)..suffix_end]
    } else {
        ""
    };
    let suffix_trim = suffix.trim();
    if suffix_trim.is_empty() || suffix_trim.starts_with("--") {
        Some(start..end)
    } else {
        None
    }
}

fn dedent_block_text(text: &str) -> String {
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let min_indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                let stripped = if l.len() >= min_indent && l.is_char_boundary(min_indent) {
                    &l[min_indent..]
                } else {
                    l.trim_start_matches([' ', '\t'])
                };
                stripped.trim_end().to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn unique_name(all_names: &HashSet<String>, base: &str) -> String {
    if !all_names.contains(base) {
        return base.to_owned();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}{n}");
        if !all_names.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

pub fn compute_fixes(source: &str, diagnostics: &[Diagnostic]) -> Vec<Vec<FixSuggestion>> {
    let parsed = parse_luau(source);
    let entries = &parsed.entries;
    diagnostics
        .iter()
        .map(|diag| suggest_for(source, diag, entries))
        .collect()
}

fn suggest_for(source: &str, diag: &Diagnostic, entries: &[AstEntry]) -> Vec<FixSuggestion> {
    match diag.code {
        "UNUSED_LOCAL" => fix_unused_local(source, diag, entries),
        "SHADOWED_LOCAL" => fix_shadowed_local(source, diag, entries),
        "CONSTANT_CONDITION" => fix_constant_condition(source, diag, entries),
        "UNREACHABLE_CODE" => fix_unreachable(source, diag),
        "POSSIBLE_NIL_ACCESS" => fix_nil_access(source, diag, entries),
        "UNBOUNDED_LOOP" => fix_unbounded_loop(source, diag, entries),
        "RETAINED_CONNECTION" => fix_retained_connection(source, diag, entries),
        "SYNTAX_ERROR" => fix_syntax_error(source, diag),
        _ => Vec::new(),
    }
}

fn fix_unused_local(source: &str, diag: &Diagnostic, entries: &[AstEntry]) -> Vec<FixSuggestion> {
    let Some(def) = entries
        .iter()
        .find(|e| e.kind == "local_def" && e.start == diag.span.start && e.end == diag.span.end)
    else {
        return Vec::new();
    };
    let name = def.name.clone();
    if name.is_empty() || name.starts_with('_') {
        return Vec::new();
    }
    let mut fixes = Vec::new();
    let renamed = format!("_{name}");
    // Rename every reference bound to this exact AstLocal, including assignments.
    // Renaming only the declaration would turn later writes into globals.
    let mut rename_edits = Vec::new();
    // Only follow references when the parser gave us a real symbol id;
    // symbol id 0 is a sentinel and must not match unrelated entries.
    for entry in entries {
        if def.symbol_id != 0
            && entry.symbol_id == def.symbol_id
            && (entry.kind == "local_ref"
                || (entry.kind == "local_def" && entry.start == def.start && entry.end == def.end))
        {
            rename_edits.push(TextEdit {
                span: entry.start..entry.end,
                replacement: renamed.clone(),
            });
        }
    }
    if rename_edits.is_empty() {
        rename_edits.push(TextEdit {
            span: def.start..def.end,
            replacement: renamed.clone(),
        });
    }
    fixes.push(FixSuggestion {
        title: format!("Rename to `{renamed}`"),
        detail: "Marks the variable as intentionally unused and renames all references so writes stay local."
            .to_owned(),
        edits: rename_edits,
    });

    // Only offer deletion when the binding has no later references at all
    // (including write-only assignments, which would become globals if the
    // declaration were removed). Unknown symbol ids are treated conservatively.
    let has_other_references = def.symbol_id == 0
        || entries
            .iter()
            .any(|e| e.kind == "local_ref" && e.symbol_id == def.symbol_id);
    if !has_other_references {
        if let Some(stmt) = ancestor_statement(entries, def) {
            if stmt.kind == "local" {
                let vars: Vec<&AstEntry> = children_of(entries, stmt.id)
                    .into_iter()
                    .filter(|e| e.slot == "var")
                    .collect();
                let inits: Vec<&AstEntry> = children_of(entries, stmt.id)
                    .into_iter()
                    .filter(|e| e.slot == "init")
                    .collect();
                let safe_init = inits.iter().all(|i| {
                    matches!(
                        i.kind.as_str(),
                        "const_nil"
                            | "const_bool"
                            | "const_number"
                            | "const_string"
                            | "table"
                            | "func_expr"
                    )
                });
                if vars.len() == 1 && safe_init {
                    let stmt_range = stmt.start..stmt.end;
                    if let Some(lines) = full_line_span(source, &stmt_range) {
                        fixes.push(FixSuggestion {
                            title: "Remove unused declaration".to_owned(),
                            detail: format!("Deletes the `local {name}` statement entirely."),
                            edits: vec![TextEdit {
                                span: lines,
                                replacement: String::new(),
                            }],
                        });
                    }
                }
            }
        }
    }
    fixes
}

fn fix_shadowed_local(source: &str, diag: &Diagnostic, entries: &[AstEntry]) -> Vec<FixSuggestion> {
    let Some(def) = entries
        .iter()
        .find(|e| e.kind == "local_def" && e.start == diag.span.start && e.end == diag.span.end)
    else {
        return Vec::new();
    };
    let name = def.name.clone();
    if name.is_empty() || def.symbol_id == 0 {
        return Vec::new();
    }
    let all_names: HashSet<String> = entries
        .iter()
        .filter(|e| e.kind == "local_def" && !e.name.is_empty())
        .map(|e| e.name.clone())
        .collect();
    let new_name = unique_name(&all_names, &format!("{name}_inner"));
    let mut edits = Vec::new();
    for e in entries {
        if e.symbol_id == def.symbol_id && e.kind == "local_def" && e.start == def.start {
            edits.push(TextEdit {
                span: e.start..e.end,
                replacement: new_name.clone(),
            });
        } else if e.symbol_id == def.symbol_id && e.kind == "local_ref" {
            edits.push(TextEdit {
                span: e.start..e.end,
                replacement: new_name.clone(),
            });
        }
    }
    if edits.is_empty() {
        return Vec::new();
    }
    let _ = source;
    vec![FixSuggestion {
        title: format!("Rename inner `{name}` to `{new_name}`"),
        detail: "Renames the inner declaration and its references so it no longer shadows the outer variable."
            .to_owned(),
        edits,
    }]
}

fn fix_constant_condition(
    source: &str,
    diag: &Diagnostic,
    entries: &[AstEntry],
) -> Vec<FixSuggestion> {
    let Some(if_entry) = entries.iter().find(|e| {
        e.kind == "if"
            && entries.iter().any(|c| {
                c.parent == e.id
                    && c.slot == "cond"
                    && c.start == diag.span.start
                    && c.end == diag.span.end
            })
    }) else {
        return Vec::new();
    };
    let Some(cond) = child_in_slot(entries, if_entry, "cond") else {
        return Vec::new();
    };
    let always_true = cond.kind == "const_bool" && cond.name == "true";
    let then_block = child_in_slot(entries, if_entry, "then");
    let else_entry = child_in_slot(entries, if_entry, "else");
    let if_range = if_entry.start.min(source.len())..if_entry.end.min(source.len());

    let body_text = |block: &AstEntry| -> String {
        let start = block.start.min(source.len());
        let end = block.end.min(source.len());
        if start >= end {
            String::new()
        } else {
            dedent_block_text(&source[start..end])
        }
    };
    let line_mode = full_line_span(source, &if_range).is_some();

    let replace_span = full_line_span(source, &if_range).unwrap_or(if_range.clone());
    if always_true {
        let body = then_block.map(&body_text).unwrap_or_default();
        if body.trim().is_empty() {
            if let Some(lines) = full_line_span(source, &if_range) {
                return vec![FixSuggestion {
                    title: "Remove empty `if true then` block".to_owned(),
                    detail: "The block has an always-true condition and an empty body.".to_owned(),
                    edits: vec![TextEdit {
                        span: lines,
                        replacement: String::new(),
                    }],
                }];
            }
            return Vec::new();
        }
        let mut replacement = body;
        if line_mode && !replacement.ends_with('\n') {
            replacement.push('\n');
        }
        vec![FixSuggestion {
            title: "Unwrap `if true then` block".to_owned(),
            detail: "The condition is always true, so run the body directly without the branch."
                .to_owned(),
            edits: vec![TextEdit {
                span: replace_span,
                replacement,
            }],
        }]
    } else {
        if let Some(else_entry) = else_entry {
            let body = body_text(else_entry);
            if body.trim().is_empty() {
                if let Some(lines) = full_line_span(source, &if_range) {
                    return vec![FixSuggestion {
                        title: "Remove `if false then` block".to_owned(),
                        detail: "The condition is always false and the else branch is empty."
                            .to_owned(),
                        edits: vec![TextEdit {
                            span: lines,
                            replacement: String::new(),
                        }],
                    }];
                }
                return Vec::new();
            }
            let mut replacement = body;
            if line_mode && !replacement.ends_with('\n') {
                replacement.push('\n');
            }
            vec![FixSuggestion {
                title: "Keep only the `else` branch".to_owned(),
                detail: "The condition is always false, so the else body can run directly."
                    .to_owned(),
                edits: vec![TextEdit {
                    span: replace_span,
                    replacement,
                }],
            }]
        } else if let Some(lines) = full_line_span(source, &if_range) {
            vec![FixSuggestion {
                title: "Remove `if false then` block".to_owned(),
                detail: "The condition is always false and there is no else branch.".to_owned(),
                edits: vec![TextEdit {
                    span: lines,
                    replacement: String::new(),
                }],
            }]
        } else {
            vec![FixSuggestion {
                title: "Remove `if false then` block".to_owned(),
                detail: "The condition is always false and there is no else branch.".to_owned(),
                edits: vec![TextEdit {
                    span: if_range,
                    replacement: String::new(),
                }],
            }]
        }
    }
}

fn fix_unreachable(source: &str, diag: &Diagnostic) -> Vec<FixSuggestion> {
    let mut fixes = Vec::new();
    let span = diag.span.start.min(source.len())..diag.span.end.min(source.len());
    if let Some(lines) = full_line_span(source, &span) {
        fixes.push(FixSuggestion {
            title: "Delete unreachable statement".to_owned(),
            detail: "Removes code that can never run after a return, break, or continue."
                .to_owned(),
            edits: vec![TextEdit {
                span: lines,
                replacement: String::new(),
            }],
        });
    }
    let start = line_start_of(source, span.start);
    let end = line_end_incl_newline(source, span.end);
    let raw = &source[start..end];
    let mut commented = String::new();
    for piece in raw.split_inclusive('\n') {
        let (line, nl) = match piece.strip_suffix('\n') {
            Some(l) => (l, "\n"),
            None => (piece, ""),
        };
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            commented.push_str(line);
            commented.push_str(nl);
        } else {
            let indent: String = line
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let rest = &line[indent.len()..];
            commented.push_str(&indent);
            commented.push_str("-- ");
            commented.push_str(rest);
            commented.push_str(nl);
        }
    }
    if commented != raw {
        fixes.push(FixSuggestion {
            title: "Comment out unreachable code".to_owned(),
            detail: "Prefixes the unreachable lines with `-- ` so they stay as documentation."
                .to_owned(),
            edits: vec![TextEdit {
                span: start..end,
                replacement: commented,
            }],
        });
    }
    fixes
}

fn fix_nil_access(source: &str, diag: &Diagnostic, entries: &[AstEntry]) -> Vec<FixSuggestion> {
    let Some(var) = diag.title.split('`').nth(1).map(str::to_owned) else {
        return Vec::new();
    };
    if var.is_empty() {
        return Vec::new();
    }
    let target = diag.span.start;
    let Some(entry) = innermost_entry_at(entries, target) else {
        return Vec::new();
    };
    let Some(stmt) = ancestor_statement(entries, entry) else {
        return Vec::new();
    };
    let insert_at = line_start_of(source, stmt.start);
    let indent = line_indent(source, insert_at);
    let guard = format!("{indent}assert({var} ~= nil, \"{var} is nil\")\n");
    vec![FixSuggestion {
        title: "Insert nil guard (assert)".to_owned(),
        detail: format!("Adds `assert({var} ~= nil, ...)` before the statement."),
        edits: vec![TextEdit {
            span: insert_at..insert_at,
            replacement: guard,
        }],
    }]
}

fn fix_unbounded_loop(source: &str, diag: &Diagnostic, entries: &[AstEntry]) -> Vec<FixSuggestion> {
    let Some(while_entry) = entries
        .iter()
        .find(|e| e.kind == "while" && e.start == diag.span.start)
    else {
        return Vec::new();
    };
    let Some(body) = child_in_slot(entries, while_entry, "body") else {
        return Vec::new();
    };
    let body_start = body.start.min(source.len());
    let body_end = body.end.min(source.len());
    if body_start >= body_end {
        return Vec::new();
    }
    let first_code = source[body_start..body_end]
        .find(|c: char| !c.is_whitespace())
        .map(|off| body_start + off)
        .unwrap_or(body_start);
    let line_start = line_start_of(source, first_code);
    let indent = line_indent(source, line_start);
    let insertion = format!("{indent}task.wait(0.1)\n");
    vec![FixSuggestion {
        title: "Add `task.wait(0.1)` inside loop".to_owned(),
        detail: "Yields once per iteration so an infinite loop cannot freeze the game thread."
            .to_owned(),
        edits: vec![TextEdit {
            span: line_start..line_start,
            replacement: insertion,
        }],
    }]
}

fn fix_retained_connection(
    source: &str,
    diag: &Diagnostic,
    entries: &[AstEntry],
) -> Vec<FixSuggestion> {
    let target = diag.span.start;
    let Some(entry) = innermost_entry_at(entries, target) else {
        return Vec::new();
    };
    let Some(stmt) = ancestor_statement(entries, entry) else {
        return Vec::new();
    };
    if stmt.kind != "expr_stat" {
        return Vec::new();
    }
    let line_start = line_start_of(source, stmt.start);
    if !source[line_start..stmt.start.min(source.len())]
        .trim()
        .is_empty()
    {
        return Vec::new();
    }
    vec![FixSuggestion {
        title: "Store connection in `_connection`".to_owned(),
        detail: "Assigns the returned connection so it can be disconnected during cleanup."
            .to_owned(),
        edits: vec![TextEdit {
            span: stmt.start..stmt.start,
            replacement: "local _connection = ".to_owned(),
        }],
    }]
}

fn fix_syntax_error(source: &str, diag: &Diagnostic) -> Vec<FixSuggestion> {
    let lower = diag.message.to_lowercase();
    if !lower.contains("expected 'end'") || !lower.contains("<eof>") {
        return Vec::new();
    }
    let insert_at = source.len();
    let needs_newline = !source.is_empty() && !source.ends_with('\n');
    let mut replacement = String::new();
    if needs_newline {
        replacement.push('\n');
    }
    replacement.push_str("end\n");
    vec![FixSuggestion {
        title: "Append missing `end` at end of file".to_owned(),
        detail: "Adds the closing `end` the parser expected.".to_owned(),
        edits: vec![TextEdit {
            span: insert_at..insert_at,
            replacement,
        }],
    }]
}

#[cfg(test)]
mod tests {
    use super::{FixSuggestion, apply_edits, compute_fixes};
    use crate::analysis::analyze;

    fn fixes_for(source: &str, code: &str) -> Vec<FixSuggestion> {
        let result = analyze(source);
        let fixes = compute_fixes(source, &result.diagnostics);
        result
            .diagnostics
            .iter()
            .zip(fixes)
            .filter(|(d, _)| d.code == code)
            .flat_map(|(_, f)| f)
            .collect()
    }

    #[test]
    fn unused_local_can_be_renamed_or_removed() {
        let source = "local unused = 5\nprint(1)\n";
        let fixes = fixes_for(source, "UNUSED_LOCAL");
        assert!(!fixes.is_empty());
        assert!(
            fixes
                .iter()
                .any(|f| f.title.contains("Rename to `_unused`"))
        );
        let rename = fixes
            .iter()
            .find(|f| f.title.starts_with("Rename"))
            .unwrap();
        let edited = apply_edits(source, &rename.edits);
        assert!(edited.starts_with("local _unused = 5"));
        let remove = fixes
            .iter()
            .find(|f| f.title.starts_with("Remove"))
            .unwrap();
        let edited = apply_edits(source, &remove.edits);
        assert_eq!(edited.trim(), "print(1)");
    }

    #[test]
    fn shadowed_local_renames_declaration_and_references() {
        let source = "local x = 1\ndo\n    local x = 2\n    print(x)\nend\nprint(x)\n";
        let fixes = fixes_for(source, "SHADOWED_LOCAL");
        assert!(!fixes.is_empty());
        let fix = &fixes[0];
        let edited = apply_edits(source, &fix.edits);
        assert!(edited.contains("local x_inner = 2"));
        assert!(edited.contains("print(x_inner)"));
        assert!(edited.contains("print(x)\n"));
    }

    #[test]
    fn constant_if_can_be_unwrapped_or_removed() {
        let source = "if true then\n    print(1)\nend\nprint(2)\n";
        let fixes = fixes_for(source, "CONSTANT_CONDITION");
        assert!(!fixes.is_empty());
        let edited = apply_edits(source, &fixes[0].edits);
        assert!(edited.contains("print(1)\nprint(2)"));
        assert!(!edited.contains("if true"));

        let source = "if false then\n    print(1)\nend\nprint(2)\n";
        let fixes = fixes_for(source, "CONSTANT_CONDITION");
        let edited = apply_edits(source, &fixes[0].edits);
        assert_eq!(edited.trim(), "print(2)");
    }

    #[test]
    fn unbounded_loop_gets_a_yield() {
        let source = "local function spin()\n    while true do\n        x = 1\n    end\nend\n";
        let fixes = fixes_for(source, "UNBOUNDED_LOOP");
        assert!(!fixes.is_empty());
        let edited = apply_edits(source, &fixes[0].edits);
        assert!(edited.contains("while true do\n        task.wait(0.1)\n        x = 1"));
    }

    #[test]
    fn missing_end_syntax_error_appends_end() {
        let source = "local function broken()\n    if true then\n        print(1)\n";
        let fixes = fixes_for(source, "SYNTAX_ERROR");
        let fix = fixes
            .iter()
            .find(|f| f.title.contains("Append missing"))
            .expect("expected append fix");
        let edited = apply_edits(source, &fix.edits);
        assert!(edited.trim_end().ends_with("end"));
    }

    #[test]
    fn unreachable_code_can_be_removed_or_commented() {
        let source = "local function f(flag)\n    if flag then\n        return 1\n    else\n        return 2\n    end\n    print(2)\nend\nprint(f(true))\n";
        let fixes = fixes_for(source, "UNREACHABLE_CODE");
        assert!(fixes.len() >= 2);
        let commented = fixes
            .iter()
            .find(|f| f.title.starts_with("Comment"))
            .unwrap();
        let edited = apply_edits(source, &commented.edits);
        assert!(edited.contains("    -- print(2)"));
        let removed = fixes
            .iter()
            .find(|f| f.title.starts_with("Delete"))
            .unwrap();
        let edited = apply_edits(source, &removed.edits);
        assert!(!edited.contains("print(2)"));
    }

    #[test]
    fn nil_access_gets_an_assert_guard() {
        let source = "local door = workspace:FindFirstChild(\"Door\")\nprint(door.Name)\n";
        let fixes = fixes_for(source, "POSSIBLE_NIL_ACCESS");
        assert!(!fixes.is_empty(), "expected nil-access quick fix");
        assert!(fixes[0].title.contains("assert"));
        let edited = apply_edits(source, &fixes[0].edits);
        assert!(edited.contains("assert(door ~= nil"));
        assert!(edited.find("assert(door").unwrap() < edited.find("print(door.Name)").unwrap());
    }

    #[test]
    fn write_only_unused_local_rename_keeps_assignment_local() {
        let source = "local counter = 0\ncounter = 2\nprint(1)\n";
        let result = analyze(source);
        assert!(
            result.diagnostics.iter().any(|d| d.code == "UNUSED_LOCAL"),
            "write-only local should be flagged: {:?}",
            result.diagnostics
        );
        let fixes = compute_fixes(source, &result.diagnostics);
        let unused: Vec<&FixSuggestion> = result
            .diagnostics
            .iter()
            .zip(fixes.iter())
            .filter(|(d, _)| d.code == "UNUSED_LOCAL")
            .flat_map(|(_, f)| f.iter())
            .collect();
        assert!(!unused.is_empty());
        assert!(
            !unused.iter().any(|f| f.title.starts_with("Remove")),
            "must not offer deleting a declaration that has a later write"
        );
        let rename = unused
            .iter()
            .find(|f| f.title.starts_with("Rename"))
            .unwrap();
        let edited = apply_edits(source, &rename.edits);
        assert!(edited.contains("local _counter = 0"));
        assert!(edited.contains("_counter = 2"));
        assert!(!edited.contains("\ncounter = 2"));

        // "Fix all" takes the first suggestion per diagnostic; verify the
        // combined result stays valid and keeps the write bound to the local.
        let mut all_edits = Vec::new();
        for group in compute_fixes(source, &result.diagnostics) {
            if let Some(first) = group.first() {
                all_edits.extend(first.edits.iter().cloned());
            }
        }
        let fixed_all = apply_edits(source, &all_edits);
        assert!(fixed_all.contains("local _counter = 0"));
        assert!(fixed_all.contains("_counter = 2"));
    }

    #[test]
    fn each_first_fix_clears_its_diagnostic() {
        let cases: &[(&str, &str)] = &[
            (
                "UNUSED_LOCAL",
                "local unused = 5\nprint(1)\n",
            ),
            (
                "SHADOWED_LOCAL",
                "local x = 1\ndo\n    local x = 2\n    print(x)\nend\nprint(x)\n",
            ),
            (
                "CONSTANT_CONDITION",
                "if true then\n    print(1)\nend\nprint(2)\n",
            ),
            (
                "UNREACHABLE_CODE",
                "local function f(flag)\n    if flag then\n        return 1\n    else\n        return 2\n    end\n    print(2)\nend\nprint(f(true))\n",
            ),
            (
                "POSSIBLE_NIL_ACCESS",
                "local door = workspace:FindFirstChild(\"Door\")\nlocal color = door.BrickColor\nprint(color)\n",
            ),
            (
                "UNBOUNDED_LOOP",
                "local function spin()\n    while true do\n        x = 1\n    end\nend\n",
            ),
            (
                "RETAINED_CONNECTION",
                "local button = Instance.new(\"TextButton\")\nbutton.Activated:Connect(function()\n    print(\"clicked\")\nend)\n",
            ),
        ];
        for (code, source) in cases {
            let before = analyze(source);
            let idx = before
                .diagnostics
                .iter()
                .position(|d| d.code == *code)
                .unwrap_or_else(|| panic!("{code} was not reported for {source:?}"));
            let fixes = compute_fixes(source, &before.diagnostics);
            let fix = fixes[idx]
                .first()
                .unwrap_or_else(|| panic!("{code} has no quick fix"));
            let edited = apply_edits(source, &fix.edits);
            assert_ne!(edited, *source, "{code} fix changed nothing");
            let after = analyze(&edited);
            let remaining: Vec<&str> =
                after.diagnostics.iter().map(|d| d.code).collect();
            assert!(
                !remaining.contains(code),
                "{code} is still reported after its first fix\n--- source ---\n{edited}\n--- diags ---\n{remaining:?}"
            );
        }
    }

    #[test]
    fn retained_connection_is_assigned_to_local() {
        let source = "local button = Instance.new(\"TextButton\")\nbutton.Activated:Connect(function()\n    print(\"clicked\")\nend)\n";
        let fixes = fixes_for(source, "RETAINED_CONNECTION");
        assert!(!fixes.is_empty(), "expected connection quick fix");
        let edited = apply_edits(source, &fixes[0].edits);
        assert!(edited.contains("local _connection = button.Activated:Connect"));
    }
}
