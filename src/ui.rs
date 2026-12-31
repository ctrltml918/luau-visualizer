//! Flat terminal-style theme, shared widget painters and canvas helpers.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Margin, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2,
    Visuals,
    epaint::Shadow,
    epaint::text::{LayoutJob, TextFormat},
    style::{HandleShape, ScrollStyle, WidgetVisuals},
};

use crate::model::{CfgNodeKind, MapNodeKind};

// ---------------------------------------------------------------------------
// Palette (single source of truth for every colour in the app)
// ---------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(0x0E, 0x10, 0x0F);
pub const RAISED: Color32 = Color32::from_rgb(0x19, 0x1D, 0x1B);
pub const BORDER: Color32 = Color32::from_rgb(0x2E, 0x34, 0x31);
pub const TEXT: Color32 = Color32::from_rgb(0xD6, 0xDA, 0xD7);
pub const DIM: Color32 = Color32::from_rgb(0x7C, 0x85, 0x7F);
pub const ACCENT: Color32 = Color32::from_rgb(0xCB, 0xF2, 0x1B);
pub const WARNING: Color32 = Color32::from_rgb(0xE8, 0xB6, 0x62);
pub const ERROR: Color32 = Color32::from_rgb(0xF3, 0x66, 0x66);

// Muted Luau syntax palette.
pub const SYN_KEYWORD: Color32 = Color32::from_rgb(196, 142, 146);
pub const SYN_TYPE: Color32 = Color32::from_rgb(130, 188, 180);
pub const SYN_STRING: Color32 = Color32::from_rgb(200, 170, 122);
pub const SYN_NUMBER: Color32 = Color32::from_rgb(136, 178, 204);
pub const SYN_FUNCTION: Color32 = Color32::from_rgb(204, 198, 165);
pub const SYN_BUILTIN: Color32 = Color32::from_rgb(136, 178, 204);
pub const SYN_COMMENT: Color32 = Color32::from_rgb(104, 114, 108);
pub const SYN_CONSTANT: Color32 = Color32::from_rgb(136, 178, 204);
pub const SYN_TEXT: Color32 = TEXT;
pub const SYN_PUNCT: Color32 = Color32::from_rgb(160, 166, 160);

// Node / edge semantic colours, all derived from the palette above.
pub const NODE_ENTRY: Color32 = TEXT;
pub const NODE_CONTROL: Color32 = SYN_KEYWORD;
pub const NODE_LOOP: Color32 = SYN_STRING;
pub const NODE_CALL: Color32 = SYN_NUMBER;
pub const NODE_RETURN: Color32 = SYN_TYPE;
pub const NODE_NEUTRAL: Color32 = DIM;
pub const NODE_TYPE: Color32 = SYN_STRING;
pub const NODE_VARIABLE: Color32 = SYN_FUNCTION;

pub const EDGE_NEXT: Color32 = DIM;
pub const EDGE_TRUE: Color32 = SYN_TYPE;
pub const EDGE_FALSE: Color32 = SYN_KEYWORD;
pub const EDGE_LOOP: Color32 = SYN_STRING;
pub const EDGE_EXIT: Color32 = DIM;
pub const EDGE_BREAK: Color32 = WARNING;
pub const EDGE_CONTINUE: Color32 = SYN_FUNCTION;
pub const EDGE_STRUCTURE: Color32 = BORDER;
pub const EDGE_CALL: Color32 = SYN_NUMBER;
pub const EDGE_REQUIRE: Color32 = SYN_STRING;
pub const EDGE_GLOBAL: Color32 = DIM;
pub const EDGE_EVENT: Color32 = SYN_KEYWORD;
pub const EDGE_VISITED: Color32 = TEXT;

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

// ---------------------------------------------------------------------------
// Typography & theme
// ---------------------------------------------------------------------------

pub const FONT_SIZE: f32 = 13.0;

pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_theme(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.clear();
    fonts.families.clear();
    fonts.font_data.insert(
        "jbmono_regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "jbmono_bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Bold.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Proportional, vec!["jbmono_regular".to_owned()]);
    fonts
        .families
        .insert(FontFamily::Monospace, vec!["jbmono_regular".to_owned()]);
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["jbmono_bold".to_owned(), "jbmono_regular".to_owned()],
    );
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(TextStyle::Heading, font_bold(FONT_SIZE));
    style
        .text_styles
        .insert(TextStyle::Body, font_regular(FONT_SIZE));
    style
        .text_styles
        .insert(TextStyle::Button, font_regular(FONT_SIZE));
    style
        .text_styles
        .insert(TextStyle::Small, font_regular(11.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, font_mono(FONT_SIZE));

    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.window_margin = Margin::same(8);
    style.spacing.combo_width = 176.0;
    style.spacing.interact_size = Vec2::new(24.0, 24.0);
    style.spacing.slider_width = 96.0;
    style.spacing.tooltip_width = 360.0;
    style.spacing.scroll = ScrollStyle {
        floating: false,
        bar_width: 8.0,
        handle_min_length: 16.0,
        bar_inner_margin: 0.0,
        bar_outer_margin: 0.0,
        foreground_color: false,
        ..ScrollStyle::solid()
    };
    style.visuals = build_visuals();
    ctx.set_style(style);
}

pub fn build_visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = None;
    v.panel_fill = BG;
    v.window_fill = RAISED;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::same(0);
    v.menu_corner_radius = CornerRadius::same(0);
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.extreme_bg_color = BG;
    v.faint_bg_color = RAISED;
    v.code_bg_color = BG;
    v.hyperlink_color = TEXT;
    v.warn_fg_color = WARNING;
    v.error_fg_color = ERROR;
    v.selection.bg_fill = with_alpha(ACCENT, 48);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    v.striped = false;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = false;
    v.handle_shape = HandleShape::Rect { aspect_ratio: 0.5 };
    v.image_loading_spinners = false;
    v.window_highlight_topmost = false;

    let flat = |bg_fill: Color32, bg_stroke: Color32| WidgetVisuals {
        bg_fill,
        weak_bg_fill: bg_fill,
        bg_stroke: Stroke::new(1.0_f32, bg_stroke),
        corner_radius: CornerRadius::same(0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.noninteractive = flat(BG, BORDER);
    v.widgets.inactive = flat(BG, BORDER);
    v.widgets.hovered = flat(RAISED, BORDER);
    v.widgets.active = flat(RAISED, BORDER);
    v.widgets.open = flat(RAISED, BORDER);
    v
}

// ---------------------------------------------------------------------------
// Flat helpers & shared widget painters
// ---------------------------------------------------------------------------

/// 1px horizontal rule in the shared border colour.
pub fn rule_h(painter: &Painter, x0: f32, x1: f32, y: f32) {
    painter.hline(x0..=x1, y, Stroke::new(1.0_f32, BORDER));
}

const HINT_FONT_SIZE: f32 = 11.0;
const BUTTON_PAD_X: f32 = 8.0;
const BUTTON_H: f32 = 24.0;

fn measure_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    ui.painter()
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x
}

fn button_response(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    active: bool,
    dim_inactive: bool,
    height: f32,
) -> Response {
    let enabled = ui.is_enabled();
    let font = font_regular(FONT_SIZE);
    let hint_font = font_mono(HINT_FONT_SIZE);
    let label_w = measure_width(ui, label, &font);
    let hint_text = hint.filter(|h| !h.is_empty());
    let hint_w = hint_text
        .map(|h| 8.0 + measure_width(ui, h, &hint_font))
        .unwrap_or(0.0);
    let width = label_w + hint_w + BUTTON_PAD_X * 2.0;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    if hovered || pressed {
        ui.painter().rect_filled(rect, 0.0, RAISED);
    }
    let fg = if !enabled {
        with_alpha(DIM, 140)
    } else if active {
        ACCENT
    } else if dim_inactive && !hovered {
        DIM
    } else {
        TEXT
    };
    let cy = rect.center().y + 0.5;
    let x = rect.left() + BUTTON_PAD_X;
    ui.painter()
        .text(Pos2::new(x, cy), Align2::LEFT_CENTER, label, font, fg);
    if let Some(h) = hint_text {
        ui.painter().text(
            Pos2::new(x + label_w + 8.0, cy),
            Align2::LEFT_CENTER,
            h,
            hint_font,
            if enabled { DIM } else { with_alpha(DIM, 140) },
        );
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Plain text button: no frame at rest, raised background on hover.
pub fn text_button(ui: &mut Ui, label: &str) -> Response {
    button_response(ui, label, None, false, false, BUTTON_H)
}

/// Plain text button with a dim shortcut hint rendered beside the label.
pub fn text_button_hint(ui: &mut Ui, label: &str, hint: Option<&str>) -> Response {
    button_response(ui, label, hint, false, false, BUTTON_H)
}

/// Plain text toggle: accent text when on, dim when off.
pub fn toggle_button(ui: &mut Ui, label: &str, on: bool) -> Response {
    button_response(ui, label, None, on, true, BUTTON_H)
}

/// Full-width flat list row used by the project explorer.
pub fn list_row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let enabled = ui.is_enabled();
    let font = font_regular(FONT_SIZE);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, BUTTON_H),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    if selected || hovered {
        ui.painter().rect_filled(rect, 0.0, RAISED);
    }
    let fg = if !enabled {
        with_alpha(DIM, 140)
    } else if selected {
        ACCENT
    } else if hovered {
        TEXT
    } else {
        DIM
    };
    let shown = ellipsize_to_width(ui.painter(), label, &font, width - BUTTON_PAD_X * 2.0);
    ui.painter().text(
        Pos2::new(rect.left() + BUTTON_PAD_X, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        shown,
        font,
        fg,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Tab button rendered as `[active]  inactive` in pure text.
pub fn tab_button(ui: &mut Ui, label: &str, active: bool) -> Response {
    let shown = if active {
        format!("[{label}]")
    } else {
        label.to_owned()
    };
    let enabled = ui.is_enabled();
    let font = font_regular(FONT_SIZE);
    let galley = ui
        .painter()
        .layout_no_wrap(shown.clone(), font.clone(), Color32::WHITE);
    let width = galley.size().x + BUTTON_PAD_X * 2.0;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, BUTTON_H),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    if hovered && !active {
        ui.painter().rect_filled(rect, 0.0, RAISED);
    }
    let fg = if !enabled {
        with_alpha(DIM, 140)
    } else if active {
        ACCENT
    } else if hovered {
        TEXT
    } else {
        DIM
    };
    ui.painter().text(
        rect.center() + Vec2::new(0.0, 0.5),
        Align2::CENTER_CENTER,
        &shown,
        font,
        fg,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn ellipsize(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Truncates text with an ellipsis so it fits within `max_width` pixels.
pub fn ellipsize_to_width(painter: &Painter, text: &str, font: &FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let width_of = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if width_of(text) <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut candidate: String = chars.iter().take(mid).collect();
        candidate.push('…');
        if width_of(&candidate) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars.iter().take(lo).collect();
    out.push('…');
    out
}

/// Legend sample: short coloured line plus lowercase label.
pub fn legend_item(ui: &mut Ui, label: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(24.0, 16.0), Sense::hover());
    let y = rect.center().y;
    let line_end = Pos2::new(rect.left() + 17.0, y);
    ui.painter().line_segment(
        [Pos2::new(rect.left() + 2.0, y), line_end],
        Stroke::new(1.0_f32, color),
    );
    paint_arrow_head(
        ui.painter(),
        Pos2::new(rect.left() + 10.0, y),
        line_end,
        color,
        4.5,
    );
    ui.label(
        egui::RichText::new(label)
            .font(font_regular(11.0))
            .color(DIM),
    );
}

// ---------------------------------------------------------------------------
// Luau syntax highlighting (muted)
// ---------------------------------------------------------------------------

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn format_for(color: Color32, font_id: &FontId) -> TextFormat {
    TextFormat {
        font_id: font_id.clone(),
        color,
        ..Default::default()
    }
}

fn long_bracket_level(rest: &str) -> Option<(usize, usize)> {
    let bytes = rest.as_bytes();
    if bytes.first() != Some(&b'[') {
        return None;
    }
    let mut level = 0usize;
    while bytes.get(1 + level) == Some(&b'=') {
        level += 1;
    }
    if bytes.get(1 + level) == Some(&b'[') {
        Some((level, level + 2))
    } else {
        None
    }
}

fn long_close(level: usize) -> String {
    format!("]{}]", "=".repeat(level))
}

fn is_luau_builtin(word: &str) -> bool {
    matches!(
        word,
        "print"
            | "warn"
            | "error"
            | "assert"
            | "typeof"
            | "tostring"
            | "tonumber"
            | "pairs"
            | "ipairs"
            | "next"
            | "select"
            | "pcall"
            | "xpcall"
            | "require"
            | "setmetatable"
            | "getmetatable"
            | "rawget"
            | "rawset"
            | "rawequal"
            | "rawlen"
            | "unpack"
            | "newproxy"
            | "workspace"
            | "game"
            | "script"
            | "task"
            | "math"
            | "os"
            | "debug"
            | "string"
            | "table"
            | "coroutine"
            | "utf8"
            | "bit32"
            | "buffer"
            | "shared"
            | "tick"
            | "time"
            | "wait"
            | "spawn"
            | "delay"
            | "settings"
            | "_G"
            | "_VERSION"
    )
}

fn is_roblox_global(word: &str) -> bool {
    matches!(
        word,
        "BrickColor"
            | "Vector2"
            | "Vector3"
            | "CFrame"
            | "Color3"
            | "ColorSequence"
            | "NumberRange"
            | "NumberSequence"
            | "UDim"
            | "UDim2"
            | "Instance"
            | "Enum"
            | "Ray"
            | "Rect"
            | "Region3"
            | "TweenInfo"
            | "Random"
            | "RaycastParams"
            | "OverlapParams"
            | "PhysicalProperties"
            | "Font"
            | "DateTime"
            | "Faces"
            | "Axes"
            | "PathWaypoint"
            | "CatalogSearchParams"
            | "FloatCurveKey"
            | "RotationCurveKey"
    )
}

/// Hand-tuned Luau highlighter using the muted terminal palette.
pub fn highlight_luau(text: &str, font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let font = font_mono(font_size);

    let mut pending = String::new();
    let mut pending_color = SYN_TEXT;

    macro_rules! flush {
        () => {
            if !pending.is_empty() {
                job.append(&pending, 0.0, format_for(pending_color, &font));
                pending.clear();
            }
        };
    }
    macro_rules! push {
        ($chunk:expr, $color:expr) => {{
            if pending_color != $color && !pending.is_empty() {
                flush!();
            }
            pending_color = $color;
            pending.push_str($chunk);
        }};
    }

    let bytes = text.as_bytes();
    let len = text.len();
    let mut i = 0usize;
    let mut after_function = false;
    let mut prev_sig: Option<char> = None;

    while i < len {
        let ch = text[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        // Comments (line and long block comments)
        if text[i..].starts_with("--") {
            after_function = false;
            if let Some((level, open_len)) = long_bracket_level(&text[i + 2..]) {
                let content_start = i + 2 + open_len;
                let close = long_close(level);
                let end = text[content_start..]
                    .find(&close)
                    .map(|off| content_start + off + close.len())
                    .unwrap_or(len);
                push!(&text[i..end], SYN_COMMENT);
                i = end;
                continue;
            }
            let end = text[i..].find('\n').map(|off| i + off).unwrap_or(len);
            push!(&text[i..end], SYN_COMMENT);
            i = end;
            continue;
        }

        // Long strings [[ ... ]] / [=[ ... ]=]
        if ch == '[' {
            if let Some((level, open_len)) = long_bracket_level(&text[i..]) {
                let content_start = i + open_len;
                let close = long_close(level);
                let end = text[content_start..]
                    .find(&close)
                    .map(|off| content_start + off + close.len())
                    .unwrap_or(len);
                push!(&text[i..end], SYN_STRING);
                i = end;
                after_function = false;
                prev_sig = Some(']');
                continue;
            }
        }

        // Quoted strings
        if ch == '"' || ch == '\'' || ch == '\u{60}' {
            let quote = ch;
            let mut j = i + ch_len;
            let mut escaped = false;
            while j < len {
                let c = text[j..].chars().next().unwrap();
                if c == '\n' && quote != '\u{60}' {
                    break;
                }
                j += c.len_utf8();
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == quote {
                    break;
                }
            }
            push!(&text[i..j], SYN_STRING);
            i = j;
            after_function = false;
            prev_sig = Some(quote);
            continue;
        }

        // Numbers
        if ch.is_ascii_digit()
            || (ch == '.' && bytes.get(i + 1).is_some_and(|b| b.is_ascii_digit()))
        {
            let mut j = i;
            let mut seen_dot = ch == '.';
            let mut seen_exp = false;
            while j < len {
                let c = text[j..].chars().next().unwrap();
                if c.is_ascii_alphanumeric() || c == '_' {
                    j += c.len_utf8();
                } else if c == '.' && !seen_dot && !seen_exp {
                    seen_dot = true;
                    j += 1;
                } else if (c == '+' || c == '-')
                    && !seen_exp
                    && (text[i..j].ends_with(['e', 'E', 'p', 'P']))
                {
                    seen_exp = true;
                    j += 1;
                } else {
                    break;
                }
            }
            push!(&text[i..j], SYN_NUMBER);
            i = j;
            after_function = false;
            prev_sig = Some('0');
            continue;
        }

        // Identifiers & keywords
        if is_ident_start(ch) {
            let start = i;
            let mut j = i + ch_len;
            while j < len {
                let c = text[j..].chars().next().unwrap();
                if is_ident_continue(c) {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            let word = &text[start..j];
            let was_function_name = after_function;
            let next_non_ws = text[j..].chars().find(|c| !c.is_whitespace());
            let is_keyword = matches!(
                word,
                "and"
                    | "break"
                    | "continue"
                    | "do"
                    | "else"
                    | "elseif"
                    | "end"
                    | "export"
                    | "for"
                    | "function"
                    | "if"
                    | "in"
                    | "local"
                    | "not"
                    | "or"
                    | "repeat"
                    | "return"
                    | "then"
                    | "type"
                    | "until"
                    | "while"
            );
            let is_type_kw = matches!(
                word,
                "string"
                    | "number"
                    | "boolean"
                    | "any"
                    | "unknown"
                    | "never"
                    | "table"
                    | "thread"
                    | "buffer"
                    | "vector"
            );
            let color = if is_keyword {
                SYN_KEYWORD
            } else if matches!(word, "true" | "false" | "nil") {
                SYN_CONSTANT
            } else if is_luau_builtin(word) {
                SYN_BUILTIN
            } else if is_roblox_global(word) {
                SYN_BUILTIN
            } else if is_type_kw {
                SYN_TYPE
            } else if was_function_name {
                SYN_FUNCTION
            } else if prev_sig == Some(':') {
                SYN_FUNCTION
            } else if prev_sig == Some('.') {
                if word.chars().next().is_some_and(|c| c.is_uppercase()) {
                    SYN_BUILTIN
                } else if next_non_ws == Some('(') {
                    SYN_FUNCTION
                } else {
                    SYN_TEXT
                }
            } else if next_non_ws == Some('(') || next_non_ws == Some('{') {
                SYN_FUNCTION
            } else if word.chars().next().is_some_and(|c| c.is_uppercase()) {
                SYN_TYPE
            } else {
                SYN_TEXT
            };
            let is_function_kw = word == "function";
            push!(word, color);
            after_function = is_function_kw;
            prev_sig = Some(word.chars().last().unwrap_or(' '));
            i = j;
            continue;
        }

        // Whitespace runs stay in the default colour.
        if ch == '\n' || ch.is_whitespace() {
            let start = i;
            let mut j = i + ch_len;
            while j < len {
                let c = text[j..].chars().next().unwrap();
                if c == '\n' || c.is_whitespace() {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            after_function = false;
            push!(&text[start..j], SYN_TEXT);
            i = j;
            continue;
        }

        after_function = false;
        prev_sig = Some(ch);
        push!(&text[i..i + ch_len], SYN_PUNCT);
        i += ch_len;
    }
    flush!();
    job
}

// ---------------------------------------------------------------------------
// Node / edge rendering
// ---------------------------------------------------------------------------

pub fn cfg_prefix(kind: CfgNodeKind) -> &'static str {
    match kind {
        CfgNodeKind::Start => "start",
        CfgNodeKind::Exit => "exit",
        CfgNodeKind::Statement => "stmt",
        CfgNodeKind::Condition => "if",
        CfgNodeKind::LoopHeader => "loop",
        CfgNodeKind::Call => "call",
        CfgNodeKind::Return => "ret",
        CfgNodeKind::Break => "break",
        CfgNodeKind::Continue => "cont",
    }
}

pub fn map_prefix(kind: MapNodeKind, require_exact: Option<bool>) -> &'static str {
    match kind {
        MapNodeKind::File => "file",
        MapNodeKind::Section => "sec",
        MapNodeKind::Function => "fn",
        MapNodeKind::TypeAlias => "type",
        MapNodeKind::Variable => "var",
        MapNodeKind::Require if require_exact == Some(false) => "req?",
        MapNodeKind::Require => "req",
        MapNodeKind::ExternalGlobal => "global",
        MapNodeKind::EventConnection => "event",
    }
}

pub struct NodeVisual<'a> {
    pub prefix: &'a str,
    pub label: &'a str,
    pub border: Color32,
    pub selected: bool,
    pub hovered: bool,
    pub visited: bool,
    pub unreachable: bool,
    pub zoom: f32,
    pub clip: Rect,
}

/// Draws a flat square node with a single line of monospace text.
/// Returns `true` when the label or prefix had to be truncated.
pub fn paint_node(painter: &Painter, rect: Rect, v: &NodeVisual<'_>) -> bool {
    let border = if v.selected {
        ACCENT
    } else if v.unreachable {
        ERROR
    } else {
        v.border
    };
    let fill = if v.selected || v.hovered || v.visited {
        RAISED
    } else {
        BG
    };
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    let font_size = (12.0 * v.zoom).clamp(5.0, 22.0);
    let pad = (8.0 * v.zoom).max(2.0);
    let font = font_mono(font_size);
    let avail = (rect.width() - pad * 2.0).max(0.0);
    let prefix_galley = if v.prefix.is_empty() {
        None
    } else {
        Some(painter.layout_no_wrap(v.prefix.to_owned(), font.clone(), Color32::WHITE))
    };
    let space_w = if v.prefix.is_empty() {
        0.0
    } else {
        painter
            .layout_no_wrap(" ".to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    let prefix_w = prefix_galley
        .as_ref()
        .map(|g| g.size().x + space_w)
        .unwrap_or(0.0);
    let label_avail = (avail - prefix_w).max(0.0);
    let (shown_label, truncated) = if v.label.is_empty() {
        (String::new(), false)
    } else if label_avail <= 0.0 {
        (String::new(), true)
    } else {
        let shown = ellipsize_to_width(painter, v.label, &font, label_avail);
        let truncated = shown != v.label;
        (shown, truncated)
    };

    let tp = painter.with_clip_rect(rect.intersect(v.clip));
    let cy = rect.center().y + 0.5;
    let mut x = rect.left() + pad;
    if !v.prefix.is_empty() {
        tp.text(
            Pos2::new(x, cy),
            Align2::LEFT_CENTER,
            v.prefix,
            font.clone(),
            if v.unreachable { ERROR } else { v.border },
        );
        x += prefix_w;
    }
    if !shown_label.is_empty() {
        tp.text(
            Pos2::new(x, cy),
            Align2::LEFT_CENTER,
            &shown_label,
            font,
            TEXT,
        );
    }
    truncated
}

/// Draws a thin polyline connector.
pub fn paint_edge_line(painter: &Painter, points: &[Pos2], color: Color32, width: f32) {
    if points.len() < 2 {
        return;
    }
    painter.add(Shape::line(points.to_vec(), Stroke::new(width, color)));
}

/// Small solid arrow head pointing from `from` to `to`.
pub fn paint_arrow_head(painter: &Painter, from: Pos2, to: Pos2, color: Color32, size: f32) {
    let dir = (to - from).normalized();
    if !dir.is_finite() {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let p1 = to - dir * size + perp * (size * 0.55);
    let p2 = to - dir * size - perp * (size * 0.55);
    painter.add(Shape::convex_polygon(vec![to, p1, p2], color, Stroke::NONE));
}

/// Compact flat text label placed over an edge.
pub fn paint_edge_label(painter: &Painter, center: Pos2, text: &str, color: Color32, zoom: f32) {
    if text.is_empty() {
        return;
    }
    let font = font_mono((10.0 * zoom).clamp(8.0, 10.5));
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let rect = Rect::from_center_size(center, galley.size() + Vec2::new(8.0, 2.0));
    painter.rect_filled(rect, 0.0, BG);
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
}

/// Flat dim hint painted in the corner of a canvas.
pub fn paint_canvas_hint(painter: &Painter, rect: Rect, text: &str) {
    let font = font_regular(11.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, DIM);
    let pos = Pos2::new(rect.left() + 8.0, rect.bottom() - 8.0 - galley.size().y);
    let backing = Rect::from_min_size(pos, galley.size());
    painter.rect_filled(backing, 0.0, BG);
    painter.galley(pos, galley, DIM);
}
