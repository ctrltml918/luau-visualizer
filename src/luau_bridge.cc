#include "luau-visual-analyzer/src/luau_bridge.rs.h"
#include "luau-visual-analyzer/src/luau_bridge.h"

#include "Luau/Ast.h"
#include "Luau/Parser.h"

#include <algorithm>
#include <cstdint>
#include <limits>
#include <string>
#include <unordered_map>
#include <vector>

namespace
{
constexpr uint32_t NO_PARENT = std::numeric_limits<uint32_t>::max();

struct LineIndex
{
    std::vector<size_t> starts;
    size_t total_len = 0;

    explicit LineIndex(const std::string& source)
        : total_len(source.size())
    {
        starts.push_back(0);
        for (size_t i = 0; i < source.size(); ++i)
        {
            if (source[i] == '\n')
                starts.push_back(i + 1);
        }
    }

    size_t offset(unsigned int line, unsigned int column) const
    {
        if (line >= starts.size())
            return total_len;
        const size_t base = starts[line];
        return std::min(base + static_cast<size_t>(column), total_len);
    }
};

std::string truncate_utf8(const std::string& value, size_t max_bytes)
{
    if (value.size() <= max_bytes)
        return value;
    size_t cut = max_bytes;
    while (cut > 0 && (static_cast<unsigned char>(value[cut]) & 0xC0) == 0x80)
        --cut;
    return value.substr(0, cut);
}

std::string ast_name_str(const Luau::AstName& name)
{
    return name.value ? std::string(name.value) : std::string();
}

std::string expr_path_name(const Luau::AstExpr* expr)
{
    if (!expr)
        return {};
    if (auto* g = expr->as<Luau::AstExprGlobal>())
        return ast_name_str(g->name);
    if (auto* l = expr->as<Luau::AstExprLocal>())
        return l->local ? ast_name_str(l->local->name) : std::string();
    if (auto* idx = expr->as<Luau::AstExprIndexName>())
    {
        const std::string base = expr_path_name(idx->expr);
        const std::string member = ast_name_str(idx->index);
        if (base.empty())
            return member;
        return base + idx->op + member;
    }
    if (auto* grp = expr->as<Luau::AstExprGroup>())
        return expr_path_name(grp->expr);
    return {};
}

class AstExporter
{
public:
    AstExporter(const std::string& source, const LineIndex& lines, ParseOutput& output)
        : source(source)
        , lines(lines)
        , output(output)
    {
    }

    void export_root(Luau::AstStatBlock* root)
    {
        if (!root)
            return;
        emit_stat(root, NO_PARENT, "root");
    }

private:
    uint32_t symbol_id_for(const Luau::AstLocal* local)
    {
        if (!local)
            return 0;
        auto it = local_ids.find(local);
        if (it != local_ids.end())
            return it->second;
        const uint32_t id = next_symbol_id++;
        local_ids.emplace(local, id);
        return id;
    }

    uint32_t push_entry(
        uint32_t parent,
        const char* slot,
        const char* kind,
        const std::string& name,
        const std::string& detail,
        const Luau::Location& location,
        uint32_t symbol_id = 0
    )
    {
        const uint32_t id = static_cast<uint32_t>(output.entries.size());
        size_t start = lines.offset(location.begin.line, location.begin.column);
        size_t end = lines.offset(location.end.line, location.end.column);
        if (end < start)
            end = start;

        output.entries.push_back(AstEntry{
            id,
            parent,
            symbol_id,
            rust::String::lossy(slot),
            rust::String::lossy(kind),
            rust::String::lossy(name),
            rust::String::lossy(detail),
            start,
            end,
            location.begin.line + 1,
            location.end.line + 1,
        });
        return id;
    }

    void emit_stat(Luau::AstStat* stat, uint32_t parent, const char* slot)
    {
        if (!stat)
            return;

        if (auto* block = stat->as<Luau::AstStatBlock>())
        {
            const uint32_t id = push_entry(parent, slot, "block", "", "", block->location);
            for (Luau::AstStat* child : block->body)
                emit_stat(child, id, "body");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatIf>())
        {
            const uint32_t id = push_entry(parent, slot, "if", "", "", s->location);
            emit_expr(s->condition, id, "cond");
            emit_stat(s->thenbody, id, "then");
            if (s->elsebody)
                emit_stat(s->elsebody, id, "else");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatWhile>())
        {
            const uint32_t id = push_entry(parent, slot, "while", "", "", s->location);
            emit_expr(s->condition, id, "cond");
            emit_stat(s->body, id, "body");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatRepeat>())
        {
            const uint32_t id = push_entry(parent, slot, "repeat", "", "", s->location);
            emit_stat(s->body, id, "body");
            emit_expr(s->condition, id, "cond");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatFor>())
        {
            const std::string var_name = s->var ? ast_name_str(s->var->name) : std::string();
            const uint32_t sym = symbol_id_for(s->var);
            const uint32_t id = push_entry(parent, slot, "for", var_name, "", s->location, sym);
            if (s->var)
                push_entry(id, "var", "local_def", var_name, "loop", s->var->location, sym);
            emit_expr(s->from, id, "from");
            emit_expr(s->to, id, "to");
            if (s->step)
                emit_expr(s->step, id, "step");
            emit_stat(s->body, id, "body");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatForIn>())
        {
            const uint32_t id = push_entry(parent, slot, "for_in", "", "", s->location);
            for (Luau::AstLocal* var : s->vars)
            {
                if (!var)
                    continue;
                push_entry(id, "var", "local_def", ast_name_str(var->name), "loop", var->location, symbol_id_for(var));
            }
            for (Luau::AstExpr* val : s->values)
                emit_expr(val, id, "iter");
            emit_stat(s->body, id, "body");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatReturn>())
        {
            const uint32_t id = push_entry(parent, slot, "return", "", "", s->location);
            for (Luau::AstExpr* val : s->list)
                emit_expr(val, id, "value");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatBreak>())
        {
            push_entry(parent, slot, "break", "", "", s->location);
            return;
        }

        if (auto* s = stat->as<Luau::AstStatContinue>())
        {
            push_entry(parent, slot, "continue", "", "", s->location);
            return;
        }

        if (auto* s = stat->as<Luau::AstStatLocal>())
        {
            const uint32_t id = push_entry(parent, slot, "local", "", "", s->location);
            for (Luau::AstLocal* var : s->vars)
            {
                if (!var)
                    continue;
                const std::string name = ast_name_str(var->name);
                const char* typed = var->annotation ? "typed" : "";
                push_entry(id, "var", "local_def", name, typed, var->location, symbol_id_for(var));
            }
            for (Luau::AstExpr* val : s->values)
                emit_expr(val, id, "init");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatAssign>())
        {
            const uint32_t id = push_entry(parent, slot, "assign", "", "", s->location);
            for (Luau::AstExpr* var : s->vars)
                emit_expr(var, id, "var");
            for (Luau::AstExpr* val : s->values)
                emit_expr(val, id, "init");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatCompoundAssign>())
        {
            const uint32_t id = push_entry(parent, slot, "compound_assign", expr_path_name(s->var), "", s->location);
            emit_expr(s->var, id, "var");
            emit_expr(s->value, id, "init");
            return;
        }

        if (auto* s = stat->as<Luau::AstStatLocalFunction>())
        {
            const std::string name = s->name ? ast_name_str(s->name->name) : std::string();
            const uint32_t sym = symbol_id_for(s->name);
            const uint32_t id = push_entry(parent, slot, "local_function", name, "", s->location, sym);
            if (s->name)
                push_entry(id, "var", "local_def", name, "function", s->name->location, sym);
            emit_func(s->func, id, "func", name);
            return;
        }

        if (auto* s = stat->as<Luau::AstStatFunction>())
        {
            const std::string name = expr_path_name(s->name);
            const uint32_t id = push_entry(parent, slot, "function", name, "", s->location);
            emit_func(s->func, id, "func", name);
            return;
        }

        if (auto* s = stat->as<Luau::AstStatTypeAlias>())
        {
            const std::string detail = s->exported ? "export" : "";
            push_entry(parent, slot, "type_alias", ast_name_str(s->name), detail, s->location);
            return;
        }

        if (auto* s = stat->as<Luau::AstStatExpr>())
        {
            const uint32_t id = push_entry(parent, slot, "expr_stat", "", "", s->location);
            emit_expr(s->expr, id, "expr");
            return;
        }

        push_entry(parent, slot, "other", "", "", stat->location);
    }

    void emit_func(Luau::AstExprFunction* func, uint32_t parent, const char* slot, const std::string& name_hint)
    {
        if (!func)
            return;
        const std::string name = !name_hint.empty() ? name_hint : ast_name_str(func->debugname);
        const std::string detail = func->vararg ? "vararg" : "";
        const uint32_t id = push_entry(parent, slot, "func_expr", name, detail, func->location);
        if (func->self)
            push_entry(id, "param", "local_def", ast_name_str(func->self->name), "param", func->self->location, symbol_id_for(func->self));
        for (Luau::AstLocal* arg : func->args)
        {
            if (!arg)
                continue;
            push_entry(id, "param", "local_def", ast_name_str(arg->name), "param", arg->location, symbol_id_for(arg));
        }
        emit_stat(func->body, id, "body");
    }

    void emit_expr(Luau::AstExpr* expr, uint32_t parent, const char* slot)
    {
        if (!expr)
            return;

        if (auto* e = expr->as<Luau::AstExprGroup>())
        {
            emit_expr(e->expr, parent, slot);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprConstantNil>())
        {
            push_entry(parent, slot, "const_nil", "nil", "", e->location);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprConstantBool>())
        {
            push_entry(parent, slot, "const_bool", e->value ? "true" : "false", "", e->location);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprConstantNumber>())
        {
            push_entry(parent, slot, "const_number", std::to_string(e->value), "", e->location);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprConstantString>())
        {
            std::string val = truncate_utf8(std::string(e->value.data, e->value.size), 64);
            push_entry(parent, slot, "const_string", val, "", e->location);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprLocal>())
        {
            const std::string name = e->local ? ast_name_str(e->local->name) : std::string();
            const std::string detail = e->upvalue ? "upvalue" : "";
            push_entry(parent, slot, "local_ref", name, detail, e->location, symbol_id_for(e->local));
            return;
        }

        if (auto* e = expr->as<Luau::AstExprGlobal>())
        {
            push_entry(parent, slot, "global_ref", ast_name_str(e->name), "", e->location);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprIndexName>())
        {
            const std::string member = ast_name_str(e->index);
            const std::string full = expr_path_name(e);
            const std::string detail(1, e->op);
            const uint32_t id = push_entry(parent, slot, "index", full, detail, e->location);
            emit_expr(e->expr, id, "base");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprIndexExpr>())
        {
            const uint32_t id = push_entry(parent, slot, "index_expr", expr_path_name(e->expr), "", e->location);
            emit_expr(e->expr, id, "base");
            emit_expr(e->index, id, "key");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprCall>())
        {
            const std::string callee = expr_path_name(e->func);
            const char* kind = e->self ? "method_call" : "call";
            const uint32_t id = push_entry(parent, slot, kind, callee, e->self ? "self" : "", e->location);
            emit_expr(e->func, id, "callee");
            for (Luau::AstExpr* arg : e->args)
                emit_expr(arg, id, "arg");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprFunction>())
        {
            emit_func(e, parent, slot, "");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprTable>())
        {
            const uint32_t id = push_entry(parent, slot, "table", "", "", e->location);
            for (const Luau::AstExprTable::Item& item : e->items)
            {
                if (item.key)
                    emit_expr(item.key, id, "key");
                emit_expr(item.value, id, "value");
            }
            return;
        }

        if (auto* e = expr->as<Luau::AstExprBinary>())
        {
            const uint32_t id = push_entry(parent, slot, "binary", "", std::string(Luau::toString(e->op)), e->location);
            emit_expr(e->left, id, "left");
            emit_expr(e->right, id, "right");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprUnary>())
        {
            const uint32_t id = push_entry(parent, slot, "unary", "", std::string(Luau::toString(e->op)), e->location);
            emit_expr(e->expr, id, "expr");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprTypeAssertion>())
        {
            emit_expr(e->expr, parent, slot);
            return;
        }

        if (auto* e = expr->as<Luau::AstExprIfElse>())
        {
            const uint32_t id = push_entry(parent, slot, "if_else_expr", "", "", e->location);
            emit_expr(e->condition, id, "cond");
            emit_expr(e->trueExpr, id, "then");
            emit_expr(e->falseExpr, id, "else");
            return;
        }

        if (auto* e = expr->as<Luau::AstExprInterpString>())
        {
            const uint32_t id = push_entry(parent, slot, "interp_string", "", "", e->location);
            for (Luau::AstExpr* sub : e->expressions)
                emit_expr(sub, id, "expr");
            return;
        }
    }

    const std::string& source;
    const LineIndex& lines;
    ParseOutput& output;
    std::unordered_map<const Luau::AstLocal*, uint32_t> local_ids;
    uint32_t next_symbol_id = 1;
};
} // namespace

ParseOutput parse_luau(rust::Str source)
{
    const std::string text(source.data(), source.size());
    const LineIndex lines(text);

    Luau::Allocator allocator;
    Luau::AstNameTable names(allocator);
    Luau::ParseResult parsed = Luau::Parser::parse(text.data(), text.size(), names, allocator);

    ParseOutput output;
    for (const Luau::ParseError& error : parsed.errors)
    {
        const Luau::Location& location = error.getLocation();
        size_t start = lines.offset(location.begin.line, location.begin.column);
        size_t end = lines.offset(location.end.line, location.end.column);
        if (end < start)
            end = start;
        output.diagnostics.push_back(ParserDiagnostic{
            rust::String::lossy(error.getMessage()),
            location.begin.line + 1,
            start,
            end,
        });
    }

    if (parsed.root)
    {
        AstExporter exporter(text, lines, output);
        exporter.export_root(parsed.root);
    }

    return output;
}
