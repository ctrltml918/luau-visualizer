/// Configuration for the Luau beautifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatConfig {
    /// Insert/keep `--// SECTION` comment indicators between top-level groups.
    pub section_comments: bool,
}

impl Default for FormatConfig {
    fn default() -> Self {
        Self {
            section_comments: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    Number,
    Str,
    Comment,
    Sym,
}

#[derive(Clone, Debug)]
struct Tok {
    kind: Kind,
    text: String,
    leading_space: bool,
}

#[derive(Clone, Debug, Default)]
struct SrcLine {
    raw: bool,
    raw_text: String,
    tokens: Vec<Tok>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LexState {
    Normal,
    LongString(usize),
    LongComment(usize),
}

fn long_bracket_open(chars: &[char], pos: usize) -> Option<(usize, usize)> {
    if pos >= chars.len() || chars[pos] != '[' {
        return None;
    }
    let mut idx = pos + 1;
    let mut level = 0usize;
    while idx < chars.len() && chars[idx] == '=' {
        level += 1;
        idx += 1;
    }
    if idx < chars.len() && chars[idx] == '[' {
        Some((level, idx + 1))
    } else {
        None
    }
}

fn long_close_pattern(level: usize) -> String {
    format!("]{}]", "=".repeat(level))
}

fn lex(source: &str) -> Vec<SrcLine> {
    let mut lines = Vec::new();
    let mut state = LexState::Normal;
    for raw_line in source.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        match state {
            LexState::LongString(level) | LexState::LongComment(level) => {
                let close = long_close_pattern(level);
                if line.contains(&close) {
                    state = LexState::Normal;
                }
                lines.push(SrcLine {
                    raw: true,
                    raw_text: line.to_owned(),
                    tokens: Vec::new(),
                });
            }
            LexState::Normal => {
                let (sl, new_state) = lex_line(line);
                state = new_state;
                lines.push(sl);
            }
        }
    }
    lines
}

fn lex_line(line: &str) -> (SrcLine, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut i = 0usize;
    let mut had_space = false;
    let mut tokens: Vec<Tok> = Vec::new();

    while i < n {
        let c = chars[i];
        if c == ' ' || c == '\t' || c == '\r' {
            had_space = true;
            i += 1;
            continue;
        }
        if c == '-' && i + 1 < n && chars[i + 1] == '-' {
            if let Some((level, after_open)) = long_bracket_open(&chars, i + 2) {
                let close = long_close_pattern(level);
                let rest: String = chars[after_open..].iter().collect();
                if let Some(pos) = rest.find(&close) {
                    let end_char = after_open + rest[..pos].chars().count() + close.chars().count();
                    let end_char = end_char.min(n);
                    tokens.push(Tok {
                        kind: Kind::Comment,
                        text: chars[i..end_char].iter().collect(),
                        leading_space: had_space,
                    });
                    i = end_char;
                    had_space = false;
                    continue;
                }
                return (
                    SrcLine {
                        raw: true,
                        raw_text: line.to_owned(),
                        tokens: Vec::new(),
                    },
                    LexState::LongComment(level),
                );
            }
            tokens.push(Tok {
                kind: Kind::Comment,
                text: chars[i..].iter().collect::<String>().trim_end().to_owned(),
                leading_space: had_space,
            });
            break;
        }
        if c == '"' || c == '\'' {
            let quote = c;
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let end = i.min(n);
            tokens.push(Tok {
                kind: Kind::Str,
                text: chars[start..end].iter().collect(),
                leading_space: had_space,
            });
            i = end;
            had_space = false;
            continue;
        }
        if c == '[' {
            if let Some((level, after_open)) = long_bracket_open(&chars, i) {
                let close = long_close_pattern(level);
                let rest: String = chars[after_open..].iter().collect();
                if let Some(pos) = rest.find(&close) {
                    let end_char = after_open + rest[..pos].chars().count() + close.chars().count();
                    let end_char = end_char.min(n);
                    tokens.push(Tok {
                        kind: Kind::Str,
                        text: chars[i..end_char].iter().collect(),
                        leading_space: had_space,
                    });
                    i = end_char;
                    had_space = false;
                    continue;
                }
                return (
                    SrcLine {
                        raw: true,
                        raw_text: line.to_owned(),
                        tokens: Vec::new(),
                    },
                    LexState::LongString(level),
                );
            }
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            i += 1;
            while i < n && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(Tok {
                kind: Kind::Word,
                text: chars[start..i].iter().collect(),
                leading_space: had_space,
            });
            had_space = false;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < n && chars[i + 1].is_ascii_digit()) {
            let start = i;
            i += 1;
            if c == '0' && i < n && (chars[i] == 'x' || chars[i] == 'X') {
                i += 1;
                while i < n && chars[i].is_ascii_hexdigit() {
                    i += 1;
                }
            } else {
                while i < n && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < n && chars[i] == '.' && !(i + 1 < n && chars[i + 1] == '.') {
                    i += 1;
                    while i < n && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < n && (chars[i] == 'e' || chars[i] == 'E') {
                    let save = i;
                    i += 1;
                    if i < n && (chars[i] == '+' || chars[i] == '-') {
                        i += 1;
                    }
                    if i < n && chars[i].is_ascii_digit() {
                        while i < n && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    } else {
                        i = save;
                    }
                }
            }
            tokens.push(Tok {
                kind: Kind::Number,
                text: chars[start..i].iter().collect(),
                leading_space: had_space,
            });
            had_space = false;
            continue;
        }
        const SYMS: &[&str] = &[
            "...", "..=", "<<=", ">>=", "//=", "..", "==", "~=", "<=", ">=", "+=", "-=", "*=",
            "/=", "%=", "^=", "//", "::", "->", "&&", "||", "<<", ">>",
        ];
        let mut matched: Option<&str> = None;
        for s in SYMS {
            let sc: Vec<char> = s.chars().collect();
            if i + sc.len() <= n && chars[i..i + sc.len()] == sc[..] {
                matched = Some(s);
                break;
            }
        }
        if let Some(s) = matched {
            tokens.push(Tok {
                kind: Kind::Sym,
                text: s.to_owned(),
                leading_space: had_space,
            });
            i += s.chars().count();
        } else {
            tokens.push(Tok {
                kind: Kind::Sym,
                text: c.to_string(),
                leading_space: had_space,
            });
            i += 1;
        }
        had_space = false;
    }
    (
        SrcLine {
            raw: false,
            raw_text: String::new(),
            tokens,
        },
        LexState::Normal,
    )
}

fn is_operator_text(s: &str) -> bool {
    matches!(
        s,
        "=" | "=="
            | "~="
            | "<="
            | ">="
            | "+"
            | "-"
            | "*"
            | "/"
            | "//"
            | "%"
            | "^"
            | ".."
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "^="
            | "..="
            | "//="
            | "|"
            | "&"
            | "->"
            | "::"
            | "<<="
            | ">>="
            | "<<"
            | ">>"
    ) || matches!(s, "and" | "or")
}

fn is_open(s: &str) -> bool {
    matches!(s, "(" | "[" | "{")
}

fn is_close(s: &str) -> bool {
    matches!(s, ")" | "]" | "}")
}

fn unary_context(prev_prev: Option<&Tok>) -> bool {
    match prev_prev {
        None => true,
        Some(t) => {
            if t.kind == Kind::Sym {
                is_open(&t.text)
                    || t.text == ","
                    || t.text == ";"
                    || is_operator_text(&t.text)
                    || t.text == "="
            } else if t.kind == Kind::Word {
                matches!(
                    t.text.as_str(),
                    "return" | "then" | "do" | "else" | "elseif" | "and" | "or" | "not" | "in"
                )
            } else {
                false
            }
        }
    }
}

fn needs_space(tokens: &[Tok], i: usize) -> bool {
    if i == 0 {
        return false;
    }
    let prev = &tokens[i - 1];
    let cur = &tokens[i];
    let next = tokens.get(i + 1);
    let p = prev.text.as_str();
    let c = cur.text.as_str();

    if cur.kind == Kind::Comment {
        return true;
    }
    if prev.kind == Kind::Comment {
        return false;
    }
    if c == "." || p == "." {
        return false;
    }
    if c == ":" {
        return false;
    }
    if p == ":" {
        if cur.kind == Kind::Word {
            return match next {
                Some(n) if n.text == "(" || n.kind == Kind::Str || n.text == "{" => false,
                _ => true,
            };
        }
        return false;
    }
    if is_close(c) {
        if c == "}" {
            return p != "{";
        }
        return false;
    }
    if c == "," || c == ";" || c == "?" {
        return false;
    }
    if p == "," || p == ";" {
        return true;
    }
    if p == "?" {
        return cur.kind == Kind::Word || cur.kind == Kind::Number || cur.kind == Kind::Str;
    }
    if c == "(" {
        if prev.kind == Kind::Word {
            return matches!(
                p,
                "if" | "while"
                    | "elseif"
                    | "until"
                    | "return"
                    | "and"
                    | "or"
                    | "not"
                    | "in"
                    | "then"
                    | "do"
                    | "else"
                    | "local"
                    | "repeat"
            );
        }
        if is_operator_text(p) || p == "=" {
            return true;
        }
        return false;
    }
    if c == "[" {
        if prev.kind == Kind::Word {
            return matches!(
                p,
                "if" | "while"
                    | "elseif"
                    | "until"
                    | "return"
                    | "and"
                    | "or"
                    | "not"
                    | "in"
                    | "then"
                    | "do"
                    | "else"
            );
        }
        if is_operator_text(p) || p == "=" {
            return true;
        }
        return false;
    }
    if c == "{" {
        if is_open(p) {
            return false;
        }
        if p == ":" {
            return true;
        }
        return true;
    }
    if p == "{" {
        return c != "}";
    }
    if p == "(" || p == "[" {
        return false;
    }

    let prev_unary = (p == "-" || p == "#") && unary_context(i.checked_sub(2).map(|j| &tokens[j]));
    let cur_unary = (c == "-" || c == "#") && unary_context(Some(prev));

    if prev_unary
        && (cur.kind == Kind::Word
            || cur.kind == Kind::Number
            || cur.kind == Kind::Str
            || is_open(c)
            || c == "-"
            || c == "#")
    {
        return false;
    }
    if cur_unary {
        if prev.kind == Kind::Word {
            return true;
        }
        if is_close(p) {
            return true;
        }
        if is_operator_text(p) || p == "=" {
            return true;
        }
        return false;
    }
    if p == "not" {
        return true;
    }
    if c == "not" {
        if prev.kind == Kind::Word || is_close(p) {
            return true;
        }
        if is_operator_text(p) || p == "=" {
            return true;
        }
        return false;
    }
    if p == "<" || p == ">" {
        return cur.leading_space;
    }
    if c == "<" || c == ">" {
        return cur.leading_space;
    }
    if is_operator_text(p) || is_operator_text(c) || p == "=" || c == "=" {
        return true;
    }
    if p == "..." || c == "..." {
        return prev.kind == Kind::Word || cur.kind == Kind::Word;
    }
    if cur.kind == Kind::Word
        && (prev.kind == Kind::Str || prev.kind == Kind::Number || is_close(p))
    {
        return true;
    }
    if (prev.kind == Kind::Word || prev.kind == Kind::Number || prev.kind == Kind::Str)
        && (cur.kind == Kind::Word || cur.kind == Kind::Number || cur.kind == Kind::Str)
    {
        return true;
    }
    false
}

fn format_tokens(tokens: &[Tok]) -> String {
    let mut out = String::new();
    for (i, tok) in tokens.iter().enumerate() {
        if i > 0 && needs_space(tokens, i) {
            out.push(' ');
        }
        out.push_str(tok.text.trim_end());
    }
    out.trim_end().to_owned()
}

fn comment_header_label(text: &str) -> Option<String> {
    let t = text.trim();
    let rest = t.strip_prefix("--")?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix("//")?;
    let label = rest.trim();
    if label.is_empty() {
        None
    } else {
        Some(label.to_owned())
    }
}

fn is_literal_init(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    t == "nil"
        || t == "true"
        || t == "false"
        || t == "{}"
        || t.chars().all(|c| {
            c.is_ascii_digit() || c == '.' || c == 'x' || c == 'X' || c.is_ascii_hexdigit()
        })
        || ((t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
            || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2))
}

fn is_empty_cache_value(text: &str) -> bool {
    let t = text.trim();
    t == "nil" || t == "false" || t == "0" || t == "\"\"" || t == "''"
}

/// Classifies a top-level statement into a section comment label.
pub fn classify_statement(first_line: &str) -> &'static str {
    let code = first_line.trim();
    let lower = code.to_lowercase();
    let code_no_comment = match code.find("--") {
        Some(idx) => code[..idx].trim(),
        None => code,
    };
    let code_nc = code_no_comment;
    let lower_nc = code_nc.to_lowercase();

    if code_nc.starts_with("local function ")
        || code_nc.starts_with("function ")
        || lower_nc.starts_with("local function ")
    {
        return "HELPERS";
    }
    if lower_nc.contains(":getservice(") {
        return "SERVICES";
    }
    if code_nc.starts_with("local ")
        && (lower_nc.contains(".cframe")
            || lower_nc.contains("instance.new(")
            || lower_nc.contains(":clone("))
    {
        return "INSTANCES";
    }
    if lower_nc.contains(":waitforchild(") || lower_nc.contains(":findfirstchild(") {
        return "FOLDERS";
    }
    if lower_nc.contains("require(") {
        return "MODULES";
    }
    if code_nc.starts_with("local ") {
        let rest = code_nc["local ".len()..].trim_start();
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let upper_name = !name.is_empty()
            && name.chars().any(|c| c.is_ascii_uppercase())
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if upper_name {
            return "CONFIG";
        }
        if lower_nc.contains(".cframe")
            || lower_nc.contains("instance.new(")
            || lower_nc.contains("workspace.")
            || lower_nc.contains(":clone(")
        {
            return "INSTANCES";
        }
        if let Some(eq) = rest.find('=') {
            let rhs = rest[eq + 1..].trim();
            if is_empty_cache_value(rhs) {
                return "CACHE";
            }
            if is_literal_init(rhs) {
                return "CONFIG";
            }
        }
        if lower_nc.contains("require(") {
            return "MODULES";
        }
        return "STATE";
    }
    if lower_nc.contains(":connect(") || lower_nc.contains(":once(") {
        return "EVENTS";
    }
    if lower_nc.contains("task.spawn(")
        || lower_nc.contains("task.delay(")
        || code_nc.starts_with("while ")
        || code_nc.starts_with("for ")
        || code_nc.starts_with("repeat")
    {
        return "BACKGROUND TASKS";
    }
    if code_nc.starts_with("return") {
        return "RETURN";
    }
    let _ = lower;
    "INITIALIZATION"
}

fn last_nonempty(out: &[String]) -> bool {
    out.last().is_some_and(|l| !l.is_empty())
}

/// Formats Luau source: normalizes indentation/spacing, collapses excess blank lines,
/// and inserts `--// SECTION` comment indicators between top-level statement groups.
pub fn beautify(source: &str, config: FormatConfig) -> String {
    let lines = lex(source);
    let mut out: Vec<String> = Vec::new();
    let mut block_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut cond_extra = 0usize;
    let mut current_section: Option<String> = None;
    let mut section_is_user = false;
    let mut pending_user_header = false;
    let mut pending_plain: Vec<String> = Vec::new();
    let mut pending_blank = false;
    let mut continues_prev = false;
    let mut just_header = false;

    for line in &lines {
        if line.raw {
            for c in pending_plain.drain(..) {
                out.push(c);
            }
            if pending_blank && last_nonempty(&out) {
                out.push(String::new());
            }
            pending_blank = false;
            out.push(line.raw_text.trim_end().to_owned());
            continue;
        }
        if line.tokens.is_empty() {
            if just_header || !pending_plain.is_empty() {
                continue;
            }
            if block_depth > 0 || bracket_depth > 0 || cond_extra > 0 {
                if last_nonempty(&out) {
                    out.push(String::new());
                }
            } else {
                pending_blank = true;
            }
            continue;
        }

        let first = &line.tokens[0];
        let comment_only = line.tokens.iter().all(|t| t.kind == Kind::Comment);
        let at_top = block_depth == 0 && bracket_depth == 0 && cond_extra == 0;
        let starts_with_closer = matches!(
            first.text.as_str(),
            "end" | "else" | "elseif" | "until" | "}" | ")" | "]"
        );

        if at_top && comment_only {
            let raw_comment = line.tokens[0].text.trim_end().to_owned();
            if let Some(label) = comment_header_label(&raw_comment) {
                for c in pending_plain.drain(..) {
                    out.push(c);
                }
                if last_nonempty(&out) {
                    out.push(String::new());
                }
                out.push(format!("--// {label}"));
                current_section = Some(label);
                section_is_user = true;
                pending_user_header = true;
                pending_blank = false;
                just_header = true;
                continue;
            }
            pending_plain.push(raw_comment.trim_start().to_owned());
            continue;
        }

        let code_end = line
            .tokens
            .iter()
            .position(|t| t.kind == Kind::Comment)
            .unwrap_or(line.tokens.len());
        let code_tokens = &line.tokens[..code_end];
        let formatted_code = format_tokens(code_tokens);
        let new_top_statement =
            at_top && !starts_with_closer && !continues_prev && !formatted_code.is_empty();

        if new_top_statement {
            if config.section_comments {
                if pending_user_header {
                    pending_user_header = false;
                    for c in pending_plain.drain(..) {
                        out.push(c);
                    }
                } else if section_is_user {
                    for c in pending_plain.drain(..) {
                        out.push(c);
                    }
                    if pending_blank && last_nonempty(&out) {
                        out.push(String::new());
                    }
                } else {
                    let cat = classify_statement(&formatted_code);
                    if current_section.as_deref() != Some(cat) {
                        if last_nonempty(&out) {
                            out.push(String::new());
                        }
                        out.push(format!("--// {cat}"));
                        current_section = Some(cat.to_owned());
                    } else if pending_blank && last_nonempty(&out) {
                        out.push(String::new());
                    }
                    for c in pending_plain.drain(..) {
                        out.push(c);
                    }
                }
            } else {
                for c in pending_plain.drain(..) {
                    out.push(c);
                }
                if pending_blank && last_nonempty(&out) {
                    out.push(String::new());
                }
            }
            pending_blank = false;
        } else if at_top && !pending_plain.is_empty() {
            for c in pending_plain.drain(..) {
                out.push(c);
            }
        }

        let display = {
            let mut db = block_depth;
            let mut dbr = bracket_depth;
            let mut i = 0usize;
            while i < line.tokens.len() {
                let t = &line.tokens[i];
                if !matches!(t.kind, Kind::Word | Kind::Sym) {
                    break;
                }
                match t.text.as_str() {
                    "end" | "else" | "elseif" | "until" => {
                        db = db.saturating_sub(1);
                        i += 1;
                    }
                    "}" | ")" | "]" => {
                        dbr = dbr.saturating_sub(1);
                        i += 1;
                    }
                    _ => break,
                }
            }
            let cond_part = if matches!(first.text.as_str(), "elseif" | "else" | "end") {
                0
            } else {
                cond_extra
            };
            db + dbr + cond_part
        };
        let text = format_tokens(&line.tokens);
        out.push(format!("{}{}", "\t".repeat(display), text));
        just_header = false;

        let mut has_then_or_do = false;
        for tok in &line.tokens {
            if !matches!(tok.kind, Kind::Word | Kind::Sym) {
                continue;
            }
            match tok.text.as_str() {
                "function" => block_depth += 1,
                "then" => {
                    block_depth += 1;
                    has_then_or_do = true;
                }
                "do" => {
                    block_depth += 1;
                    has_then_or_do = true;
                }
                "repeat" => block_depth += 1,
                "end" | "until" => block_depth = block_depth.saturating_sub(1),
                "elseif" => block_depth = block_depth.saturating_sub(1),
                "else" => {}
                "(" | "[" | "{" => bracket_depth += 1,
                ")" | "]" | "}" => bracket_depth = bracket_depth.saturating_sub(1),
                _ => {}
            }
        }
        let first_word = line
            .tokens
            .first()
            .filter(|t| t.kind == Kind::Word)
            .map(|t| t.text.as_str())
            .unwrap_or("");
        if matches!(first_word, "if" | "elseif" | "while") && !has_then_or_do {
            cond_extra = 1;
        } else if has_then_or_do {
            cond_extra = 0;
        }
        continues_prev = bracket_depth > 0
            || code_tokens.last().is_some_and(|t| {
                (t.kind == Kind::Sym
                    && (is_operator_text(&t.text)
                        || matches!(t.text.as_str(), "=" | "(" | "[" | "{" | "," | "." | ":")))
                    || (t.kind == Kind::Word
                        && matches!(t.text.as_str(), "and" | "or" | "not" | "then" | "do"))
            });
    }

    for c in pending_plain.drain(..) {
        out.push(c);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    let mut result = out.join("\n");
    if !result.is_empty() {
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{FormatConfig, beautify};

    fn fmt(source: &str) -> String {
        beautify(source, FormatConfig::default())
    }

    #[test]
    fn adds_section_headers_like_the_example() {
        let source = r#"local STAGES_AMOUNT = 10
local ReplicatedStorage = game:GetService("ReplicatedStorage")
local ServerScriptService = game:GetService("ServerScriptService")
local Modules = ReplicatedStorage:WaitForChild("Modules")
local Libs = ServerScriptService:WaitForChild("Libs")
local ObbyGeneratorModule = require(Modules.ObbyGenerator)
local DailyObbySpawnCFrame = workspace:WaitForChild("Locations").DailyObbyStart.CFrame
local cachedSeed = nil
local lastSeedDate = ""
local function getTodayUTC()
return os.date("!%Y-%m-%d")
end
task.wait(2)
generateDailyObby()
task.spawn(function()
while true do
task.wait(1)
end
end)
ObbyGeneratorModule.OnObbyCompleted:Connect(function(plr)
print(plr.Name)
end)
"#;
        let out = fmt(source);
        let headers: Vec<&str> = out.lines().filter(|l| l.starts_with("--//")).collect();
        assert_eq!(
            headers,
            vec![
                "--// CONFIG",
                "--// SERVICES",
                "--// FOLDERS",
                "--// MODULES",
                "--// INSTANCES",
                "--// CACHE",
                "--// HELPERS",
                "--// INITIALIZATION",
                "--// BACKGROUND TASKS",
                "--// EVENTS",
            ]
        );
        assert!(out.contains("local function getTodayUTC()\n\treturn os.date"));
        assert!(out.contains("\t\twhile true do\n\t\t\ttask.wait(1)\n\t\tend"));
        assert!(out.contains("--// HELPERS\nlocal function"));
        assert!(out.ends_with("\n"));
    }

    #[test]
    fn respects_user_section_headers() {
        let source = r#"--// CONFIG
local STAGES_AMOUNT = 10

--// HELPERS
local function a()
return 1
end
local function b()
return 2
end

--// INITIAL GENERATION
task.wait(2) -- Small delay
run()
"#;
        let out = fmt(source);
        assert!(out.contains("--// CONFIG\nlocal STAGES_AMOUNT = 10\n"));
        assert!(out.contains("--// HELPERS\nlocal function a()"));
        // Sticky user section: no auto headers inserted after a user header.
        assert!(!out.contains("--// INITIALIZATION"));
        assert!(!out.contains("--// HELPERS\n\nlocal function b"));
        assert!(out.contains("task.wait(2) -- Small delay\nrun()"));
    }

    #[test]
    fn normalizes_spacing_and_keeps_strings_intact() {
        let source = r#"local  x=1+2 --comment
if x>=2 then print("a  --  b") end
local t={year=2026,month=1}
"#;
        let out = fmt(source);
        assert!(out.contains("local x = 1 + 2 --comment"));
        assert!(out.contains("if x >= 2 then print(\"a  --  b\") end"));
        assert!(out.contains("local t = { year = 2026, month = 1 }"));
    }

    #[test]
    fn preserves_long_strings_and_comments() {
        let source = "local s = [[\n  raw   text\n]]\n--[[\n   block comment\n]]\nlocal y=2\n";
        let out = fmt(source);
        assert!(out.contains("local s = [[\n  raw   text\n]]"));
        assert!(out.contains("--[[\n   block comment\n]]"));
        assert!(out.contains("local y = 2"));
    }

    #[test]
    fn is_idempotent() {
        let source = r#"local function f(a,b)
if a>b then
return {x=a,y=b}
end
end
local result=f(1,2)
"#;
        let once = fmt(source);
        let twice = fmt(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn indents_multiline_calls_and_tables() {
        let source = r#"ObbyGeneratorModule.Overwrite(
DailyObbySpawnCFrame,
themedSeed,
"DailyObby",
STAGES_AMOUNT
)
local cfg = {
a = 1,
b = 2,
}
"#;
        let out = fmt(source);
        assert!(out.contains("ObbyGeneratorModule.Overwrite(\n\tDailyObbySpawnCFrame,"));
        assert!(out.contains("\tSTAGES_AMOUNT\n)"));
        assert!(out.contains("local cfg = {\n\ta = 1,\n\tb = 2,\n}"));
    }
}
