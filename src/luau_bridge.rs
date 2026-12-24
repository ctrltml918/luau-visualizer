#[cxx::bridge]
mod ffi {
    struct AstEntry {
        id: u32,
        parent: u32,
        symbol_id: u32,
        slot: String,
        kind: String,
        name: String,
        detail: String,
        start: usize,
        end: usize,
        line: usize,
        end_line: usize,
    }

    struct ParserDiagnostic {
        message: String,
        line: usize,
        start: usize,
        end: usize,
    }

    struct ParseOutput {
        entries: Vec<AstEntry>,
        diagnostics: Vec<ParserDiagnostic>,
    }

    unsafe extern "C++" {
        include!("luau-visual-analyzer/src/luau_bridge.h");

        fn parse_luau(source: &str) -> ParseOutput;
    }
}

pub use ffi::{AstEntry, ParseOutput, ParserDiagnostic, parse_luau};
