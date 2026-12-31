use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::{Confidence, Diagnostic, DiagnosticSource, Severity};

pub fn detect_luau_analyze() -> Option<PathBuf> {
    let candidates = if cfg!(windows) {
        vec!["luau-analyze.exe", "luau-analyze"]
    } else {
        vec!["luau-analyze"]
    };

    for name in candidates {
        if let Ok(output) = Command::new(name).arg("--version").output() {
            if output.status.success() || !output.stdout.is_empty() || !output.stderr.is_empty() {
                return Some(PathBuf::from(name));
            }
        }
    }
    None
}

pub struct AnalyzeSubprocessResult {
    pub diagnostics: Vec<Diagnostic>,
    pub summary: String,
}

pub fn run_luau_analyze(
    source: &str,
    executable: &PathBuf,
) -> Result<AnalyzeSubprocessResult, String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!("luau_visual_analyzer_{stamp}.luau"));

    fs::write(&temp_path, source)
        .map_err(|e| format!("Could not write temporary file for luau-analyze: {e}"))?;

    let output = Command::new(executable).arg(&temp_path).output();

    let _ = fs::remove_file(&temp_path);

    let output = output.map_err(|e| format!("Failed to run luau-analyze: {e}"))?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let diagnostics = parse_plain_output(&combined, source);
    let count = diagnostics.len();
    let summary = if count == 0 {
        "luau-analyze: no type or lint findings".to_owned()
    } else {
        format!("luau-analyze: {count} finding(s)")
    };

    Ok(AnalyzeSubprocessResult {
        diagnostics,
        summary,
    })
}

/// Parses lines emitted by `luau-analyze`:
/// `path/to/file.luau:12:5-8: (W0) TypeError: Type 'string' could not be converted into 'number'`
/// and also accepts the older `path/to/file.luau(12,5): TypeError: ...` shape.
///
/// The location is found by locating the numeric coordinate fields rather than
/// splitting on the first `(`, because folder names may contain brackets/parentheses.
pub fn parse_plain_output(output: &str, source: &str) -> Vec<Diagnostic> {
    let mut results = Vec::new();
    let line_starts = compute_line_starts(source);

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(location) = parse_location(line) else {
            continue;
        };
        let line_num = location.line;
        let col_num = location.column;

        let rest = line[location.rest_start..].trim_start();
        let rest = rest.strip_prefix(':').unwrap_or(rest).trim_start();
        // luau-analyze may prefix the category with a diagnostic id such as
        // `(W0)` or `(E1)`; strip that tag for the display title.
        let (tag, rest) = match rest.strip_prefix('(').and_then(|r| r.split_once(')')) {
            Some((tag, remainder)) => (Some(tag.trim().to_owned()), remainder.trim_start()),
            None => (None, rest),
        };
        let (kind, message) = match rest.split_once(':') {
            Some((k, m)) => (k.trim(), m.trim()),
            None => ("Diagnostic", rest),
        };
        if message.is_empty() {
            continue;
        }

        let severity = if kind.contains("Error") || kind.contains("Syntax") {
            Severity::Error
        } else if kind.contains("Warning") || kind.contains("Lint") {
            Severity::Warning
        } else if tag.as_deref().is_some_and(|t| t.starts_with('E')) {
            Severity::Error
        } else if tag.as_deref().is_some_and(|t| t.starts_with('W')) {
            Severity::Warning
        } else {
            Severity::Info
        };

        let offset = line_col_to_byte(source, &line_starts, line_num, col_num);
        let end = line_starts
            .get(line_num)
            .copied()
            .unwrap_or(source.len())
            .max(offset)
            .min(source.len());

        results.push(Diagnostic {
            code: "LUAU_ANALYZE",
            title: kind.to_owned(),
            severity,
            confidence: Confidence::Confirmed,
            source: DiagnosticSource::TypeChecker,
            message: message.to_owned(),
            explanation: format!(
                "Reported by the official `luau-analyze` CLI tool on line {line_num}."
            ),
            technical_detail: raw_line.to_owned(),
            evidence: format!("Line {line_num}, column {col_num}"),
            suggestion: "Review the types/definitions at this location. Note: standalone luau-analyze lacks Roblox Studio globals unless definitions are configured.".to_owned(),
            line: Some(line_num),
            span: offset..end,
            cfg_function: None,
            cfg_node: None,
        });
    }

    results
}

struct SourceLocation {
    line: usize,
    column: usize,
    rest_start: usize,
}

/// Finds the `line:column[-end]:` (or legacy `(line,column):`) coordinate
/// portion starting after the file path, skipping brackets and colons that are
/// part of the path (including a Windows drive prefix).
fn parse_location(line: &str) -> Option<SourceLocation> {
    let bytes = line.as_bytes();

    // Current luau-analyze default format: file:line:column[-endcol]: rest
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b':' {
            continue;
        }
        let Some(line_num) = parse_usize(&bytes, idx + 1) else {
            continue;
        };
        let after_line = idx + 1 + digit_len(&bytes[idx + 1..]);
        if bytes.get(after_line) != Some(&b':') {
            continue;
        }
        let col_start = after_line + 1;
        let Some(col_num) = parse_usize(&bytes, col_start) else {
            continue;
        };
        let mut cursor = col_start + digit_len(&bytes[col_start..]);
        if bytes.get(cursor) == Some(&b'-') {
            let end_col_start = cursor + 1;
            if parse_usize(&bytes, end_col_start).is_some() {
                cursor = end_col_start + digit_len(&bytes[end_col_start..]);
            }
        }
        if bytes.get(cursor) != Some(&b':') {
            continue;
        }
        return Some(SourceLocation {
            line: line_num,
            column: col_num,
            rest_start: cursor + 1,
        });
    }

    // Legacy format: file(line,column): rest. Scan every '(' so parentheses in
    // folder names do not confuse the coordinate lookup.
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b'(' {
            continue;
        }
        let Some(line_num) = parse_usize(&bytes, idx + 1) else {
            continue;
        };
        let comma = idx + 1 + digit_len(&bytes[idx + 1..]);
        if bytes.get(comma) != Some(&b',') {
            continue;
        }
        let col_start = comma + 1;
        let Some(col_num) = parse_usize(&bytes, col_start) else {
            continue;
        };
        let close = col_start + digit_len(&bytes[col_start..]);
        if bytes.get(close) != Some(&b')') {
            continue;
        }
        let rest_start = if bytes.get(close + 1) == Some(&b':') {
            close + 2
        } else {
            close + 1
        };
        return Some(SourceLocation {
            line: line_num,
            column: col_num,
            rest_start,
        });
    }

    None
}

fn parse_usize(bytes: &[u8], start: usize) -> Option<usize> {
    let len = digit_len(bytes.get(start..)?);
    if len == 0 {
        return None;
    }
    std::str::from_utf8(&bytes[start..start + len])
        .ok()?
        .parse::<usize>()
        .ok()
}

fn digit_len(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|b| b.is_ascii_digit()).count()
}

fn compute_line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (idx, b) in source.bytes().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

fn line_col_to_byte(source: &str, line_starts: &[usize], line_1: usize, col_1: usize) -> usize {
    let idx = line_1.saturating_sub(1);
    let base = line_starts.get(idx).copied().unwrap_or(source.len());
    (base + col_1.saturating_sub(1)).min(source.len())
}

#[cfg(test)]
mod tests {
    use super::parse_plain_output;
    use crate::model::{DiagnosticSource, Severity};

    #[test]
    fn parses_luau_analyze_default_diagnostics_with_bracketed_paths() {
        let source = "local x: number = \"oops\"\nlocal y = 1\n";
        let sample = "C:\\Users\\dev\\[Roblox Projects]\\game (copy)\\sample.luau:1:19-25: (W0) TypeError: Type 'string' could not be converted into 'number'\n";
        let diags = parse_plain_output(sample, source);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Error);
        assert_eq!(diags[0].source, DiagnosticSource::TypeChecker);
        assert_eq!(diags[0].line, Some(1));
        assert_eq!(diags[0].evidence, "Line 1, column 19");
        assert_eq!(diags[0].title, "TypeError");
        assert!(diags[0].message.contains("could not be converted"));
    }

    #[test]
    fn parses_luau_analyze_output_on_later_lines_and_legacy_format() {
        let source = "local a = 1\nlocal b = 2\nlocal c: string = b\n";
        let sample = "C:\\temp\\sample.luau:3:7-8: (W0) TypeError: Type 'number' could not be converted into 'string'\nC:\\temp\\sample.luau(2,1): Warning: unreachable\n";
        let diags = parse_plain_output(sample, source);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].line, Some(3));
        assert_eq!(diags[1].line, Some(2));
        assert_eq!(
            diags[0].span.start,
            source.lines().take(2).map(|l| l.len() + 1).sum::<usize>() + 6
        );
    }

    /// Runs the real CLI when it is installed on PATH; otherwise the captured
    /// output fixtures above keep the parser covered in CI.
    #[test]
    fn runs_real_luau_analyze_when_installed() {
        let Some(bin) = super::detect_luau_analyze() else {
            return;
        };
        let source = "local value: number = \"text\"\n";
        let result = super::run_luau_analyze(source, &bin)
            .expect("installed luau-analyze should run on a temporary file");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.line == Some(1) && d.severity == Severity::Error),
            "expected a line-1 type error from luau-analyze, got: {:?}",
            result.diagnostics
        );
    }

    #[test]
    fn parses_real_luau_analyze_multiple_diagnostics() {
        let source =
            "local function f(x: number): string\n    return x\nend\nlocal y: string = f(1)\n";
        let sample = concat!(
            "C:\\work\\src\\main.client.luau:2:12-12: (E0) TypeError: Type 'number' could not be converted into 'string'\n",
            "C:\\work\\src\\main.client.luau:4:22-22: (W1) ImportUnused: unknown\n"
        );
        let diags = parse_plain_output(sample, source);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].line, Some(2));
        assert_eq!(diags[0].severity, Severity::Error);
        assert_eq!(diags[1].line, Some(4));
    }
}
