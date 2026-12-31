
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

#[test]
fn nil_guard_only_covers_access_it_dominates() {
    let guarded = r#"
local part = workspace:FindFirstChild("Door")
if part then
    print(part.Name)
end
"#;
    assert!(
        !analyze(guarded)
            .diagnostics
            .iter()
            .any(|d| d.code == "POSSIBLE_NIL_ACCESS")
    );

    let early_exit = r#"
local part = workspace:FindFirstChild("Door")
if not part then
    return
end
print(part.Name)
"#;
    assert!(
        !analyze(early_exit)
            .diagnostics
            .iter()
            .any(|d| d.code == "POSSIBLE_NIL_ACCESS")
    );

    let unguarded_after_if = r#"
local part = workspace:FindFirstChild("Door")
if part then
    print(part.Name)
end
if part then
    print("still unrelated")
end
print(part.Name)
"#;
    let result = analyze(unguarded_after_if);
    let hit = result
        .diagnostics
        .iter()
        .find(|d| d.code == "POSSIBLE_NIL_ACCESS")
        .expect("access outside the guarded branch should still be reported");
    assert_eq!(hit.line, Some(9));

    let access_before_guard = r#"
local part = workspace:FindFirstChild("Door")
print(part.Name)
if part then
    print("later guard")
end
"#;
    let result = analyze(access_before_guard);
    let hit = result
        .diagnostics
        .iter()
        .find(|d| d.code == "POSSIBLE_NIL_ACCESS")
        .expect("a guard later in the file must not hide an earlier access");
    assert_eq!(hit.line, Some(3));
}

#[test]
fn nested_loop_break_does_not_exit_outer_infinite_loop() {
    let source = r#"
while true do
    while true do
        break
    end
end
"#;
    let result = analyze(source);
    let hits: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|d| d.code == "UNBOUNDED_LOOP")
        .collect();
    assert_eq!(hits.len(), 1, "only the outer loop is unbounded");
    assert_eq!(hits[0].line, Some(2));

    let inner_return = r#"
while true do
    while true do
        return 1
    end
end
"#;
    assert!(
        !analyze(inner_return)
            .diagnostics
            .iter()
            .any(|d| d.code == "UNBOUNDED_LOOP"),
        "return from an inner loop still exits the enclosing function"
    );
}

#[test]
fn event_callbacks_and_table_functions_get_cfg_entries() {
    let source = r#"
local button = Instance.new("TextButton")
button.Activated:Connect(function()
    print("clicked")
end)
local api = {}
function api.onEvent()
    print("event")
end
api.handler = function()
    return 1
end
local handlers = {
    clicked = function()
        print("table")
    end,
}
"#;
    let result = analyze(source);
    let names: Vec<String> = result.functions.iter().map(|f| f.name.clone()).collect();
    assert!(
        names
            .iter()
            .any(|n| n.contains("Connect") && n.contains("callback")),
        "missing event callback CFG in {names:?}"
    );
    assert!(names.iter().any(|n| n == "api.onEvent"), "in {names:?}");
    assert!(
        names.iter().any(|n| n.contains("api.handler")),
        "missing assigned callback CFG in {names:?}"
    );
    assert!(
        names.iter().any(|n| n.contains("table.clicked")),
        "missing table callback CFG in {names:?}"
    );
    for name in ["api.onEvent"] {
        let cfg = result.functions.iter().find(|f| f.name == name).unwrap();
        assert!(
            cfg.nodes.len() > 2,
            "callback {name} should have a body, got {:?}",
            cfg.nodes
                .iter()
                .map(|n| n.label.clone())
                .collect::<Vec<_>>()
        );
    }
    for needle in ["Connect", "api.handler", "table.clicked"] {
        let cfg = result
            .functions
            .iter()
            .find(|f| f.name.contains(needle))
            .unwrap();
        assert!(cfg.nodes.len() > 2, "callback {needle} has no body");
    }
}

#[test]
fn duplicate_function_names_resolve_by_scope_and_identity() {
    let source = r#"
local function first()
    local function helper()
        return 1
    end
    helper()
end
local function second()
    local function helper()
        return 2
    end
    helper()
end
print(first(), second())
"#;
    let result = analyze(source);
    let helpers: Vec<_> = result
        .functions
        .iter()
        .filter(|f| f.name == "helper")
        .collect();
    assert_eq!(helpers.len(), 2);
    let first_helper_id = helpers
        .iter()
        .min_by_key(|f| f.nodes[0].span.start)
        .unwrap()
        .function_id;
    let second_helper_id = helpers
        .iter()
        .max_by_key(|f| f.nodes[0].span.start)
        .unwrap()
        .function_id;

    let call_target = |name: &str| {
        result
            .functions
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.kind == CfgNodeKind::Call && n.callee_name.as_deref() == Some("helper"))
            .and_then(|n| n.target_function)
    };
    assert_eq!(call_target("first"), Some(first_helper_id));
    assert_eq!(call_target("second"), Some(second_helper_id));
}

#[test]
fn long_unicode_strings_and_raw_byte_escapes_are_safe() {
    let unicode = format!("{}{}", "😀".repeat(48), "Tiếng Việt ".repeat(8));
    let source = format!("local title = \"{unicode}\"\nlocal raw = \"\\255\"\nprint(title, raw)\n");
    // Parsing must not panic or split a UTF-8 code point while truncating.
    let parsed = crate::luau_bridge::parse_luau(&source);
    let strings: Vec<_> = parsed
        .entries
        .iter()
        .filter(|e| e.kind == "const_string")
        .collect();
    assert_eq!(strings.len(), 2);
    assert!(strings[0].name.len() <= 64);
    assert!(strings[0].name.starts_with('😀'));
    assert!(
        !strings[1].name.is_empty(),
        "raw invalid-UTF-8 string should be converted lossily"
    );

    let result = analyze(&source);
    assert!(
        result.functions.iter().any(|f| f.name == "<script>"),
        "analysis should still produce a script CFG"
    );
    assert!(
        result.diagnostics.iter().all(|d| d.code != "PANIC"),
        "unexpected diagnostics: {:?}",
        result.diagnostics
    );
}
