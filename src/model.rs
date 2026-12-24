use std::ops::Range;

use serde::{Deserialize, Serialize};

pub type NodeId = usize;
pub type FunctionId = usize;
pub type SymbolId = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub end_line: usize,
}

impl Span {
    pub fn byte_range(&self) -> Range<usize> {
        self.start..self.end
    }

    pub fn contains(&self, byte_offset: usize) -> bool {
        if self.start == self.end {
            byte_offset == self.start
        } else {
            byte_offset >= self.start && byte_offset < self.end
        }
    }

    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    Confirmed,
    High,
    Medium,
    Low,
}

impl Confidence {
    pub fn label(self) -> &'static str {
        match self {
            Confidence::Confirmed => "Confirmed",
            Confidence::High => "High confidence",
            Confidence::Medium => "Medium confidence",
            Confidence::Low => "Heuristic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSource {
    Parser,
    TypeChecker,
    Heuristic,
}

impl DiagnosticSource {
    pub fn label(self) -> &'static str {
        match self {
            DiagnosticSource::Parser => "Luau parser",
            DiagnosticSource::TypeChecker => "luau-analyze",
            DiagnosticSource::Heuristic => "Logic check",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub title: String,
    pub severity: Severity,
    pub confidence: Confidence,
    pub source: DiagnosticSource,
    pub message: String,
    pub explanation: String,
    pub technical_detail: String,
    pub evidence: String,
    pub suggestion: String,
    pub line: Option<usize>,
    pub span: Range<usize>,
    pub cfg_function: Option<FunctionId>,
    pub cfg_node: Option<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CfgNodeKind {
    Start,
    Exit,
    Statement,
    Condition,
    LoopHeader,
    Call,
    Return,
    Break,
    Continue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CfgEdgeKind {
    Next,
    True,
    False,
    LoopEnter,
    LoopExit,
    LoopBack,
    Break,
    Continue,
}

impl CfgEdgeKind {
    pub fn label(self) -> &'static str {
        match self {
            CfgEdgeKind::Next => "",
            CfgEdgeKind::True => "Yes",
            CfgEdgeKind::False => "No",
            CfgEdgeKind::LoopEnter => "Repeat",
            CfgEdgeKind::LoopExit => "Done",
            CfgEdgeKind::LoopBack => "Loop",
            CfgEdgeKind::Break => "Break",
            CfgEdgeKind::Continue => "Continue",
        }
    }

    pub fn is_back_edge(self) -> bool {
        matches!(self, CfgEdgeKind::LoopBack | CfgEdgeKind::Continue)
    }
}

#[derive(Clone, Debug)]
pub struct CfgEdge {
    pub from: NodeId,
    pub to: NodeId,
    pub kind: CfgEdgeKind,
}

#[derive(Clone, Debug)]
pub struct StaticEffect {
    pub var_name: String,
    pub value_summary: String,
    pub is_unknown: bool,
}

#[derive(Clone, Debug)]
pub struct CfgNode {
    pub id: NodeId,
    pub kind: CfgNodeKind,
    pub label: String,
    pub detail: String,
    pub explanation: String,
    pub span: Span,
    pub target_function: Option<FunctionId>,
    pub callee_name: Option<String>,
    pub effect: Option<StaticEffect>,
    pub unreachable: bool,
}

#[derive(Clone, Debug)]
pub struct CfgGraph {
    pub function_id: FunctionId,
    pub name: String,
    pub params: Vec<String>,
    pub nodes: Vec<CfgNode>,
    pub edges: Vec<CfgEdge>,
    pub entry: NodeId,
    pub exit: NodeId,
}

impl CfgGraph {
    pub fn outgoing(&self, node: NodeId) -> Vec<&CfgEdge> {
        self.edges.iter().filter(|e| e.from == node).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapNodeKind {
    File,
    Section,
    Function,
    TypeAlias,
    Variable,
    Require,
    ExternalGlobal,
    EventConnection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapEdgeKind {
    Contains,
    Calls,
    Requires,
    UsesGlobal,
    ConnectsEvent,
}

impl MapEdgeKind {
    pub fn is_structural(self) -> bool {
        matches!(self, MapEdgeKind::Contains)
    }
}

#[derive(Clone, Debug)]
pub struct MapNode {
    pub id: NodeId,
    pub kind: MapNodeKind,
    pub label: String,
    pub span: Option<Span>,
    pub function_id: Option<FunctionId>,
}

#[derive(Clone, Debug)]
pub struct MapEdge {
    pub from: NodeId,
    pub to: NodeId,
    pub kind: MapEdgeKind,
}

#[derive(Clone, Debug, Default)]
pub struct MapGraph {
    pub nodes: Vec<MapNode>,
    pub edges: Vec<MapEdge>,
}

#[derive(Clone, Debug)]
pub struct SymbolInfo {
    pub id: SymbolId,
    pub name: String,
    pub kind: String,
    pub span: Span,
    pub reads: usize,
    pub writes: usize,
}

#[derive(Clone, Debug)]
pub struct AnalysisResult {
    pub revision: u64,
    pub parse_time_ms: f64,
    pub statement_count: usize,
    pub functions: Vec<CfgGraph>,
    pub map: MapGraph,
    pub diagnostics: Vec<Diagnostic>,
    pub roblox_globals_used: Vec<String>,
}

impl AnalysisResult {
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }
}
