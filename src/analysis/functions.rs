use super::*;

#[derive(Clone)]
pub(super) struct FunctionDecl<'a> {
    pub(super) id: FunctionId,
    pub(super) name: String,
    pub(super) params: Vec<String>,
    pub(super) body_entry: &'a AstEntry,
    pub(super) body_span: Span,
    pub(super) scope_span: Span,
    pub(super) span: Span,
    pub(super) symbol_id: u32,
    pub(super) def_entry_id: u32,
}

pub(super) struct FunctionResolver<'a> {
    decls: &'a [FunctionDecl<'a>],
    symbol_to_fn: HashMap<u32, FunctionId>,
    pub(super) def_to_fn: HashMap<u32, FunctionId>,
    by_name: HashMap<String, Vec<FunctionId>>,
}

impl<'a> FunctionResolver<'a> {
    pub(super) fn new(decls: &'a [FunctionDecl<'a>]) -> Self {
        let mut symbol_to_fn = HashMap::new();
        let mut def_to_fn = HashMap::new();
        let mut by_name: HashMap<String, Vec<FunctionId>> = HashMap::new();
        for decl in decls {
            if decl.symbol_id != 0 {
                symbol_to_fn.entry(decl.symbol_id).or_insert(decl.id);
            }
            def_to_fn.entry(decl.def_entry_id).or_insert(decl.id);
            by_name.entry(decl.name.clone()).or_default().push(decl.id);
        }
        Self {
            decls,
            symbol_to_fn,
            def_to_fn,
            by_name,
        }
    }

    fn decl(&self, id: FunctionId) -> Option<&'a FunctionDecl<'a>> {
        self.decls.iter().find(|d| d.id == id)
    }

    pub(super) fn resolve_call(
        &self,
        call: &super::cfg::PrimaryCall,
        call_site: usize,
    ) -> Option<FunctionId> {
        if call.callee_symbol != 0 {
            if let Some(&id) = self.symbol_to_fn.get(&call.callee_symbol) {
                return Some(id);
            }
        }
        let ids = self.by_name.get(&call.name)?;
        if ids.len() == 1 {
            return Some(ids[0]);
        }

        let mut visible: Vec<&FunctionDecl<'a>> = ids
            .iter()
            .filter_map(|&id| self.decl(id))
            .filter(|d| d.scope_span.contains(call_site) || d.body_span.contains(call_site))
            .collect();
        if visible.is_empty() {
            visible = ids.iter().filter_map(|&id| self.decl(id)).collect();
        }

        // Prefer the declaration in the most specific lexical scope.
        let best_scope = visible
            .iter()
            .map(|d| {
                if d.body_span.contains(call_site) {
                    d.body_span.len()
                } else {
                    d.scope_span.len()
                }
            })
            .min()?;
        let mut scoped: Vec<&FunctionDecl<'a>> = visible
            .into_iter()
            .filter(|d| {
                let size = if d.body_span.contains(call_site) {
                    d.body_span.len()
                } else {
                    d.scope_span.len()
                };
                size == best_scope
            })
            .collect();

        // Among same-scope duplicates, the latest declaration before the call wins;
        // otherwise fall back to the earliest declaration after it (forward reference).
        if let Some(best_before) = scoped
            .iter()
            .filter(|d| d.span.start <= call_site)
            .max_by_key(|d| d.span.start)
        {
            return Some(best_before.id);
        }
        scoped.sort_by_key(|d| d.span.start);
        scoped.first().map(|d| d.id)
    }
}

pub(super) fn collect_functions<'a>(
    ast: &'a AstView<'a>,
    root: &'a AstEntry,
) -> Vec<FunctionDecl<'a>> {
    let mut decls = Vec::new();
    let mut next_id = 1usize; // 0 is reserved for <script>
    let root_span = ast.span(root);

    for entry in ast.entries {
        if entry.kind != "func_expr" {
            continue;
        }
        let Some(body) = ast.first_in_slot(entry.id, "body") else {
            continue;
        };
        let parent = if entry.parent == NO_PARENT {
            None
        } else {
            ast.entries.get(entry.parent as usize)
        };
        let params: Vec<String> = ast
            .children_in_slot(entry.id, "param")
            .map(|p| p.name.clone())
            .collect();

        let mut name = String::new();
        let mut symbol_id = 0u32;
        let mut def_entry_id = entry.id;
        let mut span = ast.span(entry);

        match parent.map(|p| p.kind.as_str()) {
            Some("local_function") | Some("function") => {
                let p = parent.unwrap();
                name = p.name.clone();
                symbol_id = p.symbol_id;
                def_entry_id = p.id;
                span = ast.span(p);
            }
            Some("local") => {
                let p = parent.unwrap();
                let inits: Vec<&AstEntry> = ast.children_in_slot(p.id, "init").collect();
                let vars: Vec<&AstEntry> = ast.children_in_slot(p.id, "var").collect();
                let index = inits.iter().position(|i| i.id == entry.id).unwrap_or(0);
                if let Some(var) = vars.get(index) {
                    name = var.name.clone();
                    symbol_id = var.symbol_id;
                }
                def_entry_id = p.id;
                span = ast.span(p);
            }
            Some("assign") => {
                let p = parent.unwrap();
                let inits: Vec<&AstEntry> = ast.children_in_slot(p.id, "init").collect();
                let vars: Vec<&AstEntry> = ast.children_in_slot(p.id, "var").collect();
                let index = inits.iter().position(|i| i.id == entry.id).unwrap_or(0);
                if let Some(var) = vars.get(index) {
                    name = if !var.name.is_empty() {
                        var.name.clone()
                    } else {
                        ast.snippet(var, 32)
                    };
                }
                def_entry_id = p.id;
                span = ast.span(p);
            }
            Some("table") => {
                let p = parent.unwrap();
                let siblings: Vec<&AstEntry> = ast.children_of(p.id).collect();
                if let Some(pos) = siblings.iter().position(|c| c.id == entry.id) {
                    if pos > 0 && siblings[pos - 1].slot == "key" {
                        let key = &siblings[pos - 1];
                        let raw = if !key.name.is_empty() {
                            key.name.clone()
                        } else {
                            ast.snippet(key, 24)
                        };
                        if !raw.is_empty() {
                            name = format!("table.{raw}");
                        }
                    }
                }
                if name.is_empty() {
                    name = format!("table_fn_{}", next_id);
                }
            }
            Some("call") | Some("method_call") => {
                let p = parent.unwrap();
                if p.name.ends_with(":Connect") {
                    name = format!("Connect callback (line {})", ast.span(p).line);
                } else if !p.name.is_empty() {
                    name = format!("{} callback", p.name);
                } else {
                    name = format!("callback_{}", next_id);
                }
            }
            _ => {}
        }

        if name.is_empty() {
            name = format!("fn_{}", next_id);
        }
        let id = next_id;
        next_id += 1;
        let body_span = ast.span(body);
        decls.push(FunctionDecl {
            id,
            name,
            params,
            body_entry: body,
            body_span,
            scope_span: root_span.clone(),
            span,
            symbol_id,
            def_entry_id,
        });
    }

    // Record the enclosing function body for each declaration so same-name
    // functions in separate scopes can be disambiguated.
    for idx in 0..decls.len() {
        let decl_start = decls[idx].span.start;
        let decl_id = decls[idx].id;
        let mut best: Option<Span> = None;
        for other in &decls {
            if other.id == decl_id {
                continue;
            }
            if other.body_span.start <= decl_start && decl_start < other.body_span.end {
                let better = best
                    .as_ref()
                    .is_none_or(|b| other.body_span.len() < b.len());
                if better {
                    best = Some(other.body_span.clone());
                }
            }
        }
        if let Some(scope) = best {
            decls[idx].scope_span = scope;
        }
    }

    decls
}
