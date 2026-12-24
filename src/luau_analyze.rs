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

    let output = Command::new(executable)
        .arg("--formatter=plain")
        .arg(&temp_path)
        .output();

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

/// Parses lines shaped like:
/// `path/to/file.luau(12,5): TypeError: Type 'string' could not be converted into 'number'`
/// or `path/to/file.luau(12,5): Warning: ...`
pub fn parse_plain_output(output: &str, source: &str) -> Vec<Diagnostic> {
    let mut results = Vec::new();
    let line_starts = compute_line_starts(source);

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(open_paren) = line.find('(') else {
            continue;
        };
        let Some(close_paren) = line[open_paren..].find(')') else {
            continue;
        };
        let coords = &line[open_paren + 1..open_paren + close_paren];
        let mut parts = coords.split(',');
        let Some(line_num) = parts.next().and_then(|s| s.trim().parse::<usize>().ok()) else {
            continue;
        };
        let col_num = parts
            .next()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(1);

        let rest = line[open_paren + close_paren + 1..].trim_start();
        let rest = rest.strip_prefix(':').unwrap_or(rest).trim_start();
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
    fn parses_luau_analyze_plain_diagnostics() {
        let source = "local x: number = \"oops\"\nlocal y = 1\n";
        let sample = "C:\\temp\\sample.luau(1,19): TypeError: Type 'string' could not be converted into 'number'\n";
        let diags = parse_plain_output(sample, source);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, Severity::Error);
        assert_eq!(diags[0].source, DiagnosticSource::TypeChecker);
        assert_eq!(diags[0].line, Some(1));
        assert!(diags[0].message.contains("could not be converted"));
    }
}
