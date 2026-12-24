#![allow(dead_code)]
//! Visual design system: charcoal industrial palette, chunky beveled controls,
//! lime/cyan/amber accents, custom-painted icons and canvas helpers.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Margin, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2,
    Visuals,
    epaint::{CubicBezierShape, Shadow, text::LayoutJob, text::TextFormat},
    style::WidgetVisuals,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(10, 10, 10);
pub const HEADER_BG: Color32 = Color32::from_rgb(10, 11, 11);
pub const HEADER_BG_HI: Color32 = Color32::from_rgb(18, 19, 19);
pub const PANEL_DEEP: Color32 = Color32::from_rgb(15, 15, 15);
pub const PANEL: Color32 = Color32::from_rgb(27, 27, 26);
pub const PANEL_TOP: Color32 = Color32::from_rgb(35, 35, 34);
pub const PANEL_SOFT: Color32 = Color32::from_rgb(22, 22, 21);
pub const SURFACE: Color32 = Color32::from_rgb(38, 38, 37);
pub const SURFACE_TOP: Color32 = Color32::from_rgb(56, 56, 54);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(49, 49, 47);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(60, 60, 57);
pub const EDITOR_BG: Color32 = Color32::from_rgb(20, 21, 20);
pub const EDITOR_INNER: Color32 = Color32::from_rgb(18, 19, 18);
pub const CANVAS_BG: Color32 = Color32::from_rgb(15, 17, 16);
pub const CANVAS_GRID: Color32 = Color32::from_rgb(29, 32, 30);
pub const CANVAS_GRID_MAJOR: Color32 = Color32::from_rgb(38, 42, 39);
pub const CANVAS_DOT: Color32 = Color32::from_rgb(40, 46, 42);
pub const BORDER_DARK: Color32 = Color32::from_rgb(9, 9, 9);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(38, 38, 36);
pub const BORDER: Color32 = Color32::from_rgb(62, 62, 59);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(88, 88, 83);
pub const TEXT: Color32 = Color32::from_rgb(242, 242, 239);
pub const MUTED: Color32 = Color32::from_rgb(168, 168, 163);
pub const FAINT: Color32 = Color32::from_rgb(116, 116, 111);

// Accent: acid lime (active tabs, corner brackets, start node, Analyze).
pub const LIME: Color32 = Color32::from_rgb(203, 242, 27);
pub const LIME_BRIGHT: Color32 = Color32::from_rgb(225, 250, 96);
pub const LIME_DEEP: Color32 = Color32::from_rgb(138, 164, 20);
pub const LIME_BG: Color32 = Color32::from_rgb(44, 50, 16);
pub const ACCENT: Color32 = LIME;
pub const ACCENT_HOVER: Color32 = LIME_BRIGHT;
pub const ACCENT_LIGHT: Color32 = LIME_BRIGHT;

// Cyan / teal (graph nodes, edges, roblox context).
pub const CYAN: Color32 = Color32::from_rgb(98, 203, 214);
pub const CYAN_BRIGHT: Color32 = Color32::from_rgb(146, 229, 238);
pub const CYAN_DIM: Color32 = Color32::from_rgb(47, 109, 119);
pub const CYAN_BG: Color32 = Color32::from_rgb(20, 38, 43);
pub const SKY: Color32 = Color32::from_rgb(109, 196, 238);
pub const BLUE: Color32 = Color32::from_rgb(78, 183, 238);
pub const BLUE_BRIGHT: Color32 = Color32::from_rgb(143, 214, 247);

// Amber (warnings, diagnostics, literals in the editor).
pub const AMBER: Color32 = Color32::from_rgb(240, 168, 60);
pub const AMBER_TEXT: Color32 = Color32::from_rgb(232, 182, 98);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(245, 207, 140);
pub const AMBER_BG: Color32 = Color32::from_rgb(58, 45, 28);
pub const AMBER_BORDER: Color32 = Color32::from_rgb(185, 138, 58);
pub const WARNING: Color32 = AMBER;
pub const WARNING_TEXT: Color32 = AMBER_TEXT;
pub const WARNING_SOFT: Color32 = AMBER_SOFT;

// Red (errors, exit node).
pub const RED: Color32 = Color32::from_rgb(243, 102, 102);
pub const RED_BRIGHT: Color32 = Color32::from_rgb(255, 178, 174);
pub const RED_BG: Color32 = Color32::from_rgb(58, 33, 31);
pub const RED_BORDER: Color32 = Color32::from_rgb(188, 78, 78);
pub const ERROR: Color32 = RED;

pub const SUCCESS: Color32 = Color32::from_rgb(118, 220, 170);
pub const GREEN_BG: Color32 = Color32::from_rgb(24, 45, 35);
pub const GREEN_BORDER: Color32 = Color32::from_rgb(70, 150, 112);
pub const WALKTHROUGH: Color32 = LIME;
pub const WALKTHROUGH_LIGHT: Color32 = LIME_BRIGHT;
pub const WALK_BG: Color32 = Color32::from_rgb(22, 22, 21);
pub const ROSE: Color32 = Color32::from_rgb(240, 138, 138);

// Syntax colors (sampled from the reference editor).
pub const SYN_KEYWORD: Color32 = Color32::from_rgb(224, 138, 143);
pub const SYN_TYPE: Color32 = Color32::from_rgb(104, 208, 196);
pub const SYN_STRING: Color32 = Color32::from_rgb(224, 177, 112);
pub const SYN_NUMBER: Color32 = Color32::from_rgb(109, 196, 238);
pub const SYN_FUNCTION: Color32 = Color32::from_rgb(236, 217, 160);
pub const SYN_BUILTIN: Color32 = Color32::from_rgb(109, 196, 238);
pub const SYN_COMMENT: Color32 = Color32::from_rgb(122, 134, 126);
pub const SYN_CONSTANT: Color32 = Color32::from_rgb(109, 196, 238);
pub const SYN_TEXT: Color32 = Color32::from_rgb(233, 233, 230);
pub const SYN_PUNCT: Color32 = Color32::from_rgb(206, 206, 201);

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn panel_shadow() -> Shadow {
    Shadow {
        offset: [0, 5],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(150),
    }
}

pub fn button_shadow() -> Shadow {
    Shadow {
        offset: [0, 3],
        blur: 7,
        spread: 0,
        color: Color32::from_black_alpha(135),
    }
}

// ---------------------------------------------------------------------------
// Typography & theme
// ---------------------------------------------------------------------------

pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Heavy condensed uppercase face used for the app title and panel headings.
pub fn font_display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn windows_font(name: &str) -> Option<Vec<u8>> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let path: PathBuf = PathBuf::from(windir).join("Fonts").join(name);
    fs::read(path).ok()
}

pub fn install_theme(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut regular_ok = false;
    if let Some(bytes) = windows_font("segoeui.ttf") {
        fonts
            .font_data
            .insert("ui_regular".into(), Arc::new(FontData::from_owned(bytes)));
        regular_ok = true;
    }
    if let Some(bytes) = windows_font("seguisb.ttf") {
        fonts
            .font_data
            .insert("ui_semibold".into(), Arc::new(FontData::from_owned(bytes)));
    }
    if let Some(bytes) = windows_font("segoeuib.ttf") {
        fonts
            .font_data
            .insert("ui_bold".into(), Arc::new(FontData::from_owned(bytes)));
    }
    let mut display_ok = false;
    for file in ["ARIALNB.TTF", "arialnb.ttf", "bahnschrift.ttf"] {
        if let Some(bytes) = windows_font(file) {
            fonts
                .font_data
                .insert("ui_display".into(), Arc::new(FontData::from_owned(bytes)));
            display_ok = true;
            break;
        }
    }
    if regular_ok {
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "ui_regular".to_string());
        }
    }
    let mut proportional_fallback: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut semibold_list: Vec<String> = Vec::new();
    if fonts.font_data.contains_key("ui_semibold") {
        semibold_list.push("ui_semibold".to_string());
    }
    semibold_list.extend(
        proportional_fallback
            .iter()
            .filter(|n| *n != "ui_semibold")
            .cloned(),
    );
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_list);

    let mut bold_list: Vec<String> = Vec::new();
    if fonts.font_data.contains_key("ui_bold") {
        bold_list.push("ui_bold".to_string());
    }
    bold_list.extend(
        proportional_fallback
            .iter()
            .filter(|n| *n != "ui_bold")
            .cloned(),
    );
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), bold_list);

    let mut display_list: Vec<String> = Vec::new();
    if display_ok {
        display_list.push("ui_display".to_string());
    }
    if fonts.font_data.contains_key("ui_bold") {
        display_list.push("ui_bold".to_string());
    }
    if fonts.font_data.contains_key("ui_semibold") {
        display_list.push("ui_semibold".to_string());
    }
    display_list.extend(proportional_fallback.drain(..));
    fonts
        .families
        .insert(FontFamily::Name("display".into()), display_list);

    // Crisp coding font (Cascadia Mono ships with modern Windows terminals).
    for (key, file) in [
        ("code_mono", "CascadiaMono.ttf"),
        ("code_mono_fallback", "CascadiaCode.ttf"),
    ] {
        if let Some(bytes) = windows_font(file) {
            fonts
                .font_data
                .insert(key.into(), Arc::new(FontData::from_owned(bytes)));
            if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
                list.insert(0, key.to_string());
            }
        }
    }

    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20.0, FontFamily::Name("display".into())),
    );
    style
        .text_styles
        .insert(TextStyle::Body, font_regular(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, font_semibold(12.5));
    style
        .text_styles
        .insert(TextStyle::Small, font_regular(11.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, font_mono(12.5));
    style.spacing.item_spacing = Vec2::new(7.0, 5.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.menu_margin = Margin::same(7);
    style.spacing.window_margin = Margin::same(10);
    style.spacing.combo_width = 190.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 8.0;
    style.visuals = build_visuals();
    ctx.set_style(style);
}

pub fn build_visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::from(10.0);
    v.menu_corner_radius = CornerRadius::from(8.0);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(170),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(160),
    };
    v.extreme_bg_color = EDITOR_INNER;
    v.faint_bg_color = PANEL;
    v.code_bg_color = EDITOR_INNER;
    v.hyperlink_color = LIME_BRIGHT;
    v.selection.bg_fill = with_alpha(CYAN, 64);
    v.selection.stroke = Stroke::new(1.0_f32, CYAN_BRIGHT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, CYAN_BRIGHT);
    v.widgets.noninteractive = WidgetVisuals {
        bg_fill: PANEL,
        weak_bg_fill: PANEL,
        bg_stroke: Stroke::new(1.0_f32, BORDER_SOFT),
        corner_radius: CornerRadius::from(6.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.inactive = WidgetVisuals {
        bg_fill: Color32::from_rgb(28, 28, 27),
        weak_bg_fill: SURFACE,
        bg_stroke: Stroke::new(1.0_f32, BORDER),
        corner_radius: CornerRadius::from(6.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.hovered = WidgetVisuals {
        bg_fill: Color32::from_rgb(40, 40, 38),
        weak_bg_fill: SURFACE_HOVER,
        bg_stroke: Stroke::new(1.0_f32, BORDER_STRONG),
        corner_radius: CornerRadius::from(6.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.active = WidgetVisuals {
        bg_fill: Color32::from_rgb(52, 52, 49),
        weak_bg_fill: SURFACE_ACTIVE,
        bg_stroke: Stroke::new(1.0_f32, LIME_DEEP),
        corner_radius: CornerRadius::from(6.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.open = WidgetVisuals {
        bg_fill: Color32::from_rgb(40, 40, 38),
        weak_bg_fill: SURFACE_HOVER,
        bg_stroke: Stroke::new(1.0_f32, BORDER_STRONG),
        corner_radius: CornerRadius::from(6.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.override_text_color = None;
    v
}

// ---------------------------------------------------------------------------
// Low-level paint helpers
// ---------------------------------------------------------------------------

/// Rounded box with a soft top-to-bottom vertical gradient, outline and optional drop shadow.
pub fn paint_surface_box(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
    border: Color32,
    shadow: Option<Shadow>,
) {
    if let Some(sh) = shadow {
        painter.add(sh.as_shape(rect, radius));
    }
    painter.rect_filled(rect, radius, bottom);
    let r8 = radius.round().clamp(0.0, 255.0) as u8;
    let h = rect.height().max(1.0);
    let cap_h = radius.min(h * 0.5).max(0.0);
    if h > 1.0 {
        // Top cap with rounded upper corners.
        if cap_h > 0.0 {
            painter.rect_filled(
                Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + cap_h)),
                CornerRadius {
                    nw: r8,
                    ne: r8,
                    sw: 0,
                    se: 0,
                },
                top,
            );
        }
        // Soft gradient bands down to ~62% of the height.
        let grad_bottom = (h * 0.62).max(cap_h);
        let bands = 7;
        for i in 0..bands {
            let t0 = i as f32 / bands as f32;
            let t1 = (i + 1) as f32 / bands as f32;
            let y0 = rect.top() + cap_h + (grad_bottom - cap_h) * t0;
            let y1 = rect.top() + cap_h + (grad_bottom - cap_h) * t1;
            if y1 > y0 + 0.05 {
                let c = mix(mix(top, bottom, 0.12), bottom, (t0 + t1) * 0.5);
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
                    0.0,
                    c,
                );
            }
        }
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
    // Subtle top highlight to sell the bevel.
    if rect.width() > radius * 2.0 + 2.0 {
        painter.line_segment(
            [
                Pos2::new(rect.left() + radius, rect.top() + 1.2),
                Pos2::new(rect.right() - radius, rect.top() + 1.2),
            ],
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 26)),
        );
    }
}

/// Flat dark panel with outline and shadow.
pub fn paint_panel_box(painter: &Painter, rect: Rect, radius: f32, fill: Color32, border: Color32) {
    painter.add(panel_shadow().as_shape(rect, radius));
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    if rect.width() > radius * 2.0 + 2.0 {
        painter.line_segment(
            [
                Pos2::new(rect.left() + radius, rect.top() + 1.2),
                Pos2::new(rect.right() - radius, rect.top() + 1.2),
            ],
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 14)),
        );
    }
}

/// Draws text with extra letter spacing; returns the laid-out rect.
pub fn paint_text_tracked(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    tracking: f32,
) -> Rect {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: tracking,
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Acid-lime L-shaped focus brackets at chosen corners of a rectangle.
pub fn paint_corner_brackets(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    arm: f32,
    thickness: f32,
    top_right: bool,
    bottom_left: bool,
) {
    let stroke = Stroke::new(thickness, color);
    let cap = thickness * 0.5;
    let draw_arm = |pts: [Pos2; 3]| {
        painter.add(Shape::line(pts.to_vec(), stroke));
        for pt in [pts[0], pts[2]] {
            painter.circle_filled(pt, cap, color);
        }
        painter.circle_filled(pts[1], cap, color);
    };
    // Slight dark backing so the bracket reads over any panel edge.
    let back = Stroke::new(thickness + 2.0, Color32::from_black_alpha(90));
    if top_right {
        let c = rect.right_top();
        let pts = [
            Pos2::new(c.x - arm, c.y),
            Pos2::new(c.x, c.y),
            Pos2::new(c.x, c.y + arm),
        ];
        painter.add(Shape::line(pts.to_vec(), back));
        draw_arm(pts);
    }
    if bottom_left {
        let c = rect.left_bottom();
        let pts = [
            Pos2::new(c.x, c.y - arm),
            Pos2::new(c.x, c.y),
            Pos2::new(c.x + arm, c.y),
        ];
        painter.add(Shape::line(pts.to_vec(), back));
        draw_arm(pts);
    }
}

/// Canvas overlay chip with a dark beveled background.
pub fn paint_chip(painter: &Painter, rect: Rect, anchor: Align2, text: &str, pad: Vec2) -> Rect {
    let font = font_regular(10.6);
    let galley = painter.layout_no_wrap(text.to_owned(), font, MUTED);
    let size = galley.size() + pad * 2.0;
    let chip = anchor.anchor_size(
        match anchor {
            Align2::RIGHT_BOTTOM => Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0),
            Align2::LEFT_BOTTOM => Pos2::new(rect.left() + 10.0, rect.bottom() - 10.0),
            Align2::RIGHT_TOP => Pos2::new(rect.right() - 10.0, rect.top() + 10.0),
            _ => Pos2::new(rect.left() + 10.0, rect.top() + 10.0),
        },
        size,
    );
    painter.rect_filled(chip, 5.0, Color32::from_rgba_unmultiplied(25, 25, 24, 235));
    painter.rect_stroke(
        chip,
        5.0,
        Stroke::new(1.0_f32, Color32::from_rgb(58, 58, 55)),
        StrokeKind::Inside,
    );
    painter.galley(chip.min + pad, galley, MUTED);
    chip
}

// ---------------------------------------------------------------------------
// Icons (hand-drawn on a 14x14 grid, solid/bold weights)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Clipboard,
    File,
    Folder,
    Trash,
    Play,
    Check,
    CircleCheck,
    Close,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Sparkle,
    Flow,
    Map,
    Code,
    Pin,
    Plus,
    Minus,
    Fit,
    Gear,
    Key,
    Warning,
    Info,
    ArrowUpRight,
}

pub fn paint_icon(painter: &Painter, icon: Icon, center: Pos2, color: Color32, size: f32) {
    let u = size / 14.0;
    let p = |x: f32, y: f32| Pos2::new(center.x + x * u, center.y + y * u);
    let stroke = Stroke::new((1.8 * u).max(1.2), color);
    let thin = Stroke::new((1.5 * u).max(1.0), color);
    let fill = |pts: Vec<Pos2>| {
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    match icon {
        Icon::Clipboard => {
            painter.rect_filled(
                Rect::from_min_max(p(-4.6, -3.4), p(4.6, 6.4)),
                1.8 * u,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(p(-2.5, -6.4), p(2.5, -3.0)),
                1.3 * u,
                color,
            );
        }
        Icon::File => {
            // Solid document with a folded corner.
            fill(vec![
                p(-4.6, -6.2),
                p(1.6, -6.2),
                p(4.8, -3.0),
                p(4.8, 6.2),
                p(-4.6, 6.2),
            ]);
            painter.add(Shape::convex_polygon(
                vec![p(1.8, -5.6), p(4.4, -3.0), p(1.8, -3.0)],
                Color32::from_rgba_unmultiplied(0, 0, 0, 90),
                Stroke::NONE,
            ));
        }
        Icon::Folder => {
            fill(vec![
                p(-6.2, -4.4),
                p(-1.8, -4.4),
                p(-0.2, -2.8),
                p(6.2, -2.8),
                p(6.2, 5.2),
                p(-6.2, 5.2),
            ]);
            painter.rect_filled(Rect::from_min_max(p(-5.2, -1.8), p(5.2, 4.4)), 1.2 * u, with_alpha(Color32::BLACK, 34));
        }
        Icon::Trash => {
            painter.rect_filled(Rect::from_min_max(p(-4.4, -3.4), p(4.4, 6.2)), 1.4 * u, color);
            painter.rect_filled(Rect::from_min_max(p(-6.0, -4.6), p(6.0, -3.2)), 0.8 * u, color);
            painter.rect_filled(Rect::from_min_max(p(-1.9, -6.2), p(1.9, -4.4)), 0.8 * u, color);
            painter.rect_filled(Rect::from_min_max(p(-1.0, -2.0), p(-0.2, 4.4)), 0.4 * u, with_alpha(Color32::BLACK, 110));
            painter.rect_filled(Rect::from_min_max(p(0.8, -2.0), p(1.6, 4.4)), 0.4 * u, with_alpha(Color32::BLACK, 110));
        }
        Icon::Play => fill(vec![p(-3.6, -5.6), p(5.6, 0.0), p(-3.6, 5.6)]),
        Icon::Check => {
            painter.add(Shape::line(
                vec![p(-5.0, 0.6), p(-1.5, 4.2), p(5.2, -4.0)],
                Stroke::new((2.2 * u).max(1.5), color),
            ));
        }
        Icon::CircleCheck => {
            painter.circle_filled(center, 6.4 * u, color);
            painter.add(Shape::line(
                vec![p(-3.0, 0.3), p(-0.9, 2.6), p(3.2, -2.4)],
                Stroke::new((1.8 * u).max(1.2), Color32::from_rgb(30, 30, 29)),
            ));
        }
        Icon::Close => {
            painter.line_segment([p(-4.0, -4.0), p(4.0, 4.0)], stroke);
            painter.line_segment([p(-4.0, 4.0), p(4.0, -4.0)], stroke);
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(
                vec![p(-4.2, -2.0), p(0.0, 2.4), p(4.2, -2.0)],
                stroke,
            ));
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(
                vec![p(-2.2, -4.2), p(2.4, 0.0), p(-2.2, 4.2)],
                stroke,
            ));
        }
        Icon::ChevronLeft => {
            painter.add(Shape::line(
                vec![p(2.2, -4.2), p(-2.4, 0.0), p(2.2, 4.2)],
                stroke,
            ));
        }
        Icon::Sparkle => {
            fill(vec![
                p(0.0, -6.8),
                p(1.8, -1.8),
                p(6.8, 0.0),
                p(1.8, 1.8),
                p(0.0, 6.8),
                p(-1.8, 1.8),
                p(-6.8, 0.0),
                p(-1.8, -1.8),
            ]);
        }
        Icon::Flow => {
            // Three-node branching glyph.
            painter.line_segment([p(-4.4, -4.2), p(4.2, 0.0)], thin);
            painter.line_segment([p(-4.4, 4.2), p(4.2, 0.0)], thin);
            painter.line_segment([p(-4.4, -4.2), p(-4.4, 4.2)], thin);
            painter.circle_filled(p(-4.4, -4.4), 2.0 * u, color);
            painter.circle_filled(p(-4.4, 4.4), 2.0 * u, color);
            painter.circle_filled(p(4.4, 0.0), 2.2 * u, color);
        }
        Icon::Map => {
            // 2x2 layout block glyph.
            painter.rect_filled(Rect::from_min_max(p(-5.4, -5.2), p(-0.8, -0.8)), 1.2 * u, color);
            painter.rect_filled(Rect::from_min_max(p(0.8, -5.2), p(5.4, -0.8)), 1.2 * u, color);
            painter.rect_filled(Rect::from_min_max(p(-5.4, 0.8), p(-0.8, 5.4)), 1.2 * u, color);
            painter.rect_filled(Rect::from_min_max(p(0.8, 0.8), p(5.4, 5.4)), 1.2 * u, color);
        }
        Icon::Code => {
            let thick = Stroke::new((1.9 * u).max(1.2), color);
            painter.add(Shape::line(
                vec![p(-2.6, -4.6), p(-6.4, 0.0), p(-2.6, 4.6)],
                thick,
            ));
            painter.add(Shape::line(
                vec![p(2.6, -4.6), p(6.4, 0.0), p(2.6, 4.6)],
                thick,
            ));
        }
        Icon::Pin => {
            painter.circle_filled(p(0.0, -2.4), 3.6 * u, color);
            painter.rect_filled(Rect::from_min_max(p(-3.2, -0.6), p(3.2, 1.2)), 1.0 * u, color);
            painter.line_segment([p(0.0, 1.0), p(0.0, 6.4)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([p(-4.8, 0.0), p(4.8, 0.0)], stroke);
            painter.line_segment([p(0.0, -4.8), p(0.0, 4.8)], stroke);
        }
        Icon::Minus => {
            painter.line_segment([p(-4.8, 0.0), p(4.8, 0.0)], stroke);
        }
        Icon::Fit => {
            let thick = Stroke::new((1.7 * u).max(1.1), color);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.line_segment([p(sx * 5.2, sy * 2.4), p(sx * 5.2, sy * 5.2)], thick);
                painter.line_segment([p(sx * 2.4, sy * 5.2), p(sx * 5.2, sy * 5.2)], thick);
            }
        }
        Icon::Gear => {
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0 + std::f32::consts::FRAC_PI_8;
                let d = Vec2::new(a.cos(), a.sin());
                painter.line_segment(
                    [center + d * (3.4 * u), center + d * (5.6 * u)],
                    Stroke::new((2.2 * u).max(1.4), color),
                );
            }
            painter.circle_stroke(center, 3.7 * u, Stroke::new((2.2 * u).max(1.4), color));
            painter.circle_filled(center, 1.0 * u, color);
        }
        Icon::Key => {
            let thick = Stroke::new((2.3 * u).max(1.5), color);
            painter.circle_stroke(p(-2.8, -2.8), 2.8 * u, thick);
            painter.line_segment([p(-0.6, -0.6), p(5.0, 5.0)], thick);
            painter.line_segment([p(2.0, 2.0), p(3.6, 0.4)], thick);
            painter.line_segment([p(3.5, 3.5), p(5.0, 2.0)], thick);
        }
        Icon::Warning => {
            let tri = vec![p(0.0, -5.6), p(6.0, 5.2), p(-6.0, 5.2)];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
            let cut = Color32::from_rgba_unmultiplied(16, 10, 3, 190);
            painter.rect_filled(Rect::from_min_max(p(-0.72, -2.0), p(0.72, 1.9)), 0.5 * u, cut);
            painter.circle_filled(p(0.0, 3.6), 0.82 * u, cut);
        }
        Icon::Info => {
            painter.circle_filled(center, 6.2 * u, color);
            let cut = Color32::from_rgb(13, 30, 35);
            painter.circle_filled(p(0.0, -3.4), 0.95 * u, cut);
            painter.rect_filled(Rect::from_min_max(p(-0.85, -1.2), p(0.85, 4.0)), 0.6 * u, cut);
        }
        Icon::ArrowUpRight => {
            painter.line_segment([p(-4.6, 4.6), p(4.6, -4.6)], stroke);
            painter.add(Shape::line(
                vec![p(-1.0, -4.6), p(4.6, -4.6), p(4.6, 1.0)],
                stroke,
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Buttons, chips, tabs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnStyle {
    /// Standard dark beveled button (white text).
    Primary,
    Secondary,
    /// Dark beveled button with lime text + icon (Analyze).
    Lime,
    /// Filled lime button with dark text (primary action while walking through).
    LimeFill,
    Ghost,
    GhostStrong,
    Danger,
    /// Dark beveled button with lime-tinted border/text (toggled state).
    AccentSoft,
    Violet,
}

impl BtnStyle {
    fn is_solid(self) -> bool {
        matches!(
            self,
            BtnStyle::Primary
                | BtnStyle::Secondary
                | BtnStyle::Lime
                | BtnStyle::LimeFill
                | BtnStyle::AccentSoft
                | BtnStyle::Violet
                | BtnStyle::Danger
        )
    }

    fn fg(self, hovered: bool, enabled: bool) -> Color32 {
        let c = match self {
            BtnStyle::Primary | BtnStyle::Secondary => TEXT,
            BtnStyle::Lime => {
                if hovered {
                    LIME_BRIGHT
                } else {
                    Color32::from_rgb(211, 243, 57)
                }
            }
            BtnStyle::LimeFill => Color32::from_rgb(16, 18, 5),
            BtnStyle::Ghost => {
                if hovered {
                    TEXT
                } else {
                    MUTED
                }
            }
            BtnStyle::GhostStrong => TEXT,
            BtnStyle::Danger => {
                if hovered {
                    RED_BRIGHT
                } else {
                    MUTED
                }
            }
            BtnStyle::AccentSoft => {
                if hovered {
                    LIME_BRIGHT
                } else {
                    LIME
                }
            }
            BtnStyle::Violet => {
                if hovered {
                    LIME_BRIGHT
                } else {
                    LIME
                }
            }
        };
        if enabled { c } else { with_alpha(c, 95) }
    }
}

fn bevel_colors(style: BtnStyle, hovered: bool, pressed: bool, enabled: bool) -> (Color32, Color32, Color32) {
    let (top, bottom, border) = match style {
        BtnStyle::Primary | BtnStyle::Secondary | BtnStyle::Lime | BtnStyle::Danger => {
            if pressed {
                (
                    Color32::from_rgb(38, 38, 36),
                    Color32::from_rgb(30, 30, 29),
                    BORDER_DARK,
                )
            } else if hovered {
                (
                    Color32::from_rgb(66, 66, 63),
                    Color32::from_rgb(44, 44, 42),
                    Color32::from_rgb(16, 16, 15),
                )
            } else {
                (
                    Color32::from_rgb(56, 56, 54),
                    Color32::from_rgb(35, 35, 34),
                    Color32::from_rgb(12, 12, 12),
                )
            }
        }
        BtnStyle::LimeFill => {
            let top = if pressed {
                Color32::from_rgb(190, 222, 34)
            } else if hovered {
                Color32::from_rgb(226, 251, 96)
            } else {
                Color32::from_rgb(214, 244, 62)
            };
            let bottom = if pressed {
                Color32::from_rgb(166, 196, 22)
            } else {
                Color32::from_rgb(182, 220, 22)
            };
            (top, bottom, Color32::from_rgb(14, 18, 4))
        }
        BtnStyle::AccentSoft | BtnStyle::Violet => {
            if pressed {
                (
                    Color32::from_rgb(40, 42, 26),
                    Color32::from_rgb(32, 34, 21),
                    Color32::from_rgb(104, 124, 22),
                )
            } else if hovered {
                (
                    Color32::from_rgb(60, 62, 38),
                    Color32::from_rgb(42, 44, 27),
                    Color32::from_rgb(150, 178, 30),
                )
            } else {
                (
                    Color32::from_rgb(48, 51, 31),
                    Color32::from_rgb(35, 37, 23),
                    Color32::from_rgb(114, 136, 24),
                )
            }
        }
        _ => (SURFACE_TOP, SURFACE, BORDER_DARK),
    };
    if enabled {
        (top, bottom, border)
    } else {
        (top.gamma_multiply(0.6), bottom.gamma_multiply(0.6), border)
    }
}

fn button_core(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    style: BtnStyle,
    height: f32,
    min_width: f32,
    icon_only: bool,
) -> Response {
    let enabled = ui.is_enabled();
    let font_size = if height <= 26.0 {
        11.0
    } else if height <= 30.0 {
        11.8
    } else {
        12.8
    };
    let font = font_semibold(font_size);
    let measure = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE);
    let text_w = if label.is_empty() {
        0.0
    } else {
        measure.size().x
    };
    let icon_slot = if icon.is_some() { 15.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        7.0
    } else {
        0.0
    };
    let pad_x = if icon_only {
        ((height - 15.0) * 0.5).max(5.0)
    } else if icon.is_some() {
        12.0
    } else {
        13.0
    };
    let width = (pad_x * 2.0 + text_w + icon_slot + gap).max(min_width);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (top, bottom, border) = bevel_colors(style, hovered, pressed, enabled);
    let fg = style.fg(hovered, enabled);
    let painter = ui.painter();
    let radius = (height * 0.19).clamp(4.5, 7.0);

    if style.is_solid() {
        let paint_rect = if pressed {
            rect.translate(Vec2::new(0.0, 1.0))
        } else {
            rect
        };
        let shadow = if pressed {
            Some(Shadow {
                offset: [0, 1],
                blur: 3,
                spread: 0,
                color: Color32::from_black_alpha(110),
            })
        } else {
            Some(button_shadow())
        };
        paint_surface_box(painter, paint_rect, radius, top, bottom, border, shadow);
    } else if hovered {
        painter.rect_filled(rect, radius, with_alpha(SURFACE, 210));
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, BORDER_SOFT),
            StrokeKind::Inside,
        );
    }

    let content_w = text_w + icon_slot + gap;
    let mut x = rect.center().x - content_w * 0.5;
    let y = rect.center().y + if pressed { 1.0 } else { 0.3 };
    if let Some(icon) = icon {
        paint_icon(painter, icon, Pos2::new(x + 7.5, y - 0.2), fg, 15.0);
        x += icon_slot + gap;
    }
    if !label.is_empty() {
        painter.text(Pos2::new(x, y), Align2::LEFT_CENTER, label, font, fg);
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    style: BtnStyle,
    height: f32,
) -> Response {
    button_core(ui, label, icon, style, height, 0.0, false)
}

pub fn icon_button(ui: &mut Ui, icon: Icon, style: BtnStyle, size: f32) -> Response {
    button_core(ui, "", Some(icon), style, size, size, true)
}

/// Label + circular check toggle, styled like the chunky toolbar buttons.
pub fn switch_chip(ui: &mut Ui, label: &str, on: bool, height: f32) -> Response {
    let enabled = ui.is_enabled();
    let font_size = if height <= 30.0 { 11.8 } else { 12.8 };
    let font = font_semibold(font_size);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = 12.0 + 15.0 + 7.0 + text_w + 13.0;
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
    let (top, bottom, border) = bevel_colors(BtnStyle::Secondary, hovered, pressed, enabled);
    let painter = ui.painter();
    let radius = (height * 0.19).clamp(4.5, 7.0);
    let paint_rect = if pressed {
        rect.translate(Vec2::new(0.0, 1.0))
    } else {
        rect
    };
    paint_surface_box(
        painter,
        paint_rect,
        radius,
        top,
        bottom,
        border,
        Some(button_shadow()),
    );
    let cy = paint_rect.center().y - 0.2;
    let cx = paint_rect.left() + 12.0 + 7.5;
    let fg = if on { TEXT } else { MUTED };
    if on {
        painter.circle_filled(Pos2::new(cx, cy), 7.4, TEXT);
        painter.add(Shape::line(
            vec![
                Pos2::new(cx - 3.4, cy + 0.2),
                Pos2::new(cx - 1.0, cy + 2.7),
                Pos2::new(cx + 3.6, cy - 2.6),
            ],
            Stroke::new(2.0_f32, Color32::from_rgb(30, 30, 29)),
        ));
    } else {
        painter.circle_stroke(Pos2::new(cx, cy), 6.4, Stroke::new(1.8_f32, MUTED));
    }
    painter.text(
        Pos2::new(paint_rect.left() + 12.0 + 15.0 + 7.0, paint_rect.center().y + 0.3),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Small non-interactive status badge.
pub fn badge(
    ui: &mut Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Option<Color32>,
) -> Response {
    badge_sized(ui, text, fg, bg, border, 10.0, 19.0)
}

pub fn badge_sized(
    ui: &mut Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Option<Color32>,
    font_size: f32,
    height: f32,
) -> Response {
    let font = font_semibold(font_size);
    let text_w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = text_w + 14.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, height * 0.32, bg);
    }
    if let Some(border) = border {
        painter.rect_stroke(
            rect,
            height * 0.32,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
    painter.text(
        rect.center() + Vec2::new(0.0, 0.3),
        Align2::CENTER_CENTER,
        text,
        font,
        fg,
    );
    response
}

pub fn toolbar_sep(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, 20.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        (rect.center().y - 9.0)..=(rect.center().y + 9.0),
        Stroke::new(1.0_f32, BORDER_SOFT),
    );
}

pub fn legend_item(ui: &mut Ui, label: &str, color: Color32, dashed: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 14.0), Sense::hover());
    let y = rect.center().y;
    let stroke = Stroke::new(1.8_f32, color);
    if dashed {
        for i in 0..3 {
            let x = rect.left() + i as f32 * 8.0;
            ui.painter()
                .line_segment([Pos2::new(x, y), Pos2::new(x + 4.5, y)], stroke);
        }
    } else {
        ui.painter().line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            stroke,
        );
    }
    ui.label(
        egui::RichText::new(label)
            .font(font_regular(11.0))
            .color(MUTED),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceTab {
    Code,
    Flow,
    Map,
}

impl WorkspaceTab {
    pub fn icon(self) -> Icon {
        match self {
            WorkspaceTab::Code => Icon::Code,
            WorkspaceTab::Flow => Icon::Flow,
            WorkspaceTab::Map => Icon::Map,
        }
    }
}

/// Reference-style segmented tab strip: dark inset container, active tab filled acid lime.
pub fn segmented_tabs(ui: &mut Ui, current: &mut WorkspaceTab, tabs: &[(WorkspaceTab, &str)]) {
    egui::Frame::new()
        .fill(Color32::from_rgb(27, 27, 26))
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(7.0)
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (tab, label) in tabs {
                    if tab_pill(ui, *tab, &label.to_uppercase(), *current == *tab).clicked() {
                        *current = *tab;
                    }
                }
            });
        });
}

fn tab_pill(ui: &mut Ui, tab: WorkspaceTab, label: &str, selected: bool) -> Response {
    let font = font_display(14.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = 10.0 + 13.0 + 6.0 + text_w + 11.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 27.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if selected {
        paint_surface_box(
            painter,
            rect,
            4.5,
            Color32::from_rgb(222, 250, 82),
            Color32::from_rgb(190, 230, 24),
            Color32::from_rgb(110, 138, 11),
            Some(Shadow {
                offset: [0, 2],
                blur: 5,
                spread: 0,
                color: Color32::from_black_alpha(120),
            }),
        );
    } else if hovered {
        painter.rect_filled(rect, 4.5, with_alpha(SURFACE_HOVER, 220));
    }
    let fg = if selected {
        Color32::from_rgb(15, 17, 4)
    } else if hovered {
        TEXT
    } else {
        MUTED
    };
    paint_icon(
        painter,
        tab.icon(),
        Pos2::new(rect.left() + 10.0 + 6.5, rect.center().y),
        fg,
        13.0,
    );
    paint_text_tracked(
        painter,
        Pos2::new(rect.left() + 10.0 + 13.0 + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
        0.5,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Selectable file row for the explorer sidebar.
pub fn file_row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 5.0, SURFACE);
        painter.rect_stroke(
            rect,
            5.0,
            Stroke::new(1.0_f32, BORDER),
            StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, 5.0, with_alpha(SURFACE, 160));
    }
    if selected {
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 1.0, rect.center().y - 8.0),
                Vec2::new(3.0, 16.0),
            ),
            1.5,
            LIME,
        );
    }
    paint_icon(
        painter,
        Icon::File,
        Pos2::new(rect.left() + 17.0, rect.center().y),
        if selected { LIME } else { FAINT },
        11.5,
    );
    let clipped = painter.with_clip_rect(rect.shrink2(Vec2::new(4.0, 0.0)));
    clipped.text(
        Pos2::new(rect.left() + 29.0, rect.center().y + 0.3),
        Align2::LEFT_CENTER,
        label,
        if selected {
            font_semibold(11.5)
        } else {
            font_regular(11.5)
        },
        if selected { TEXT } else { MUTED },
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn ellipsize(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Blue tile logo matching the reference mark.
pub fn draw_logo(painter: &Painter, rect: Rect) {
    let r = rect.height() * 0.2;
    paint_surface_box(
        painter,
        rect,
        r,
        Color32::from_rgb(92, 197, 246),
        Color32::from_rgb(45, 152, 218),
        Color32::from_rgb(22, 104, 160),
        Some(Shadow {
            offset: [0, 3],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(120),
        }),
    );
    let w = rect.width();
    let h = rect.height();
    // Inner dark-blue window block.
    let block = Rect::from_min_max(
        Pos2::new(rect.left() + w * 0.15, rect.top() + h * 0.30),
        Pos2::new(rect.left() + w * 0.63, rect.top() + h * 0.72),
    );
    painter.rect_filled(block, w * 0.07, Color32::from_rgb(24, 106, 168));
    let bar = Rect::from_min_max(
        block.min,
        Pos2::new(block.right(), block.top() + block.height() * 0.36),
    );
    painter.rect_filled(
        bar,
        CornerRadius {
            nw: (w * 0.07) as u8,
            ne: (w * 0.07) as u8,
            sw: 0,
            se: 0,
        },
        Color32::from_rgb(50, 148, 210),
    );
    // Bright satellite dot at the top-right corner.
    let dot = Pos2::new(rect.right() - w * 0.25, rect.top() + h * 0.27);
    painter.circle_filled(dot, w * 0.155, Color32::from_rgb(132, 218, 252));
    painter.circle_filled(dot, w * 0.075, Color32::from_rgb(22, 98, 152));
}

pub fn spinner(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let time = ui.ctx().input(|i| i.time) as f32;
    let painter = ui.painter();
    let r = size * 0.36;
    let center = rect.center();
    let start = time * 4.2;
    let mut prev: Option<Pos2> = None;
    for step in 0..=14 {
        let t = start + step as f32 / 14.0 * std::f32::consts::TAU * 0.78;
        let pt = center + Vec2::new(t.cos(), t.sin()) * r;
        if let Some(p) = prev {
            let frac = step as f32 / 14.0;
            painter.line_segment(
                [p, pt],
                Stroke::new(1.8_f32, with_alpha(color, (40.0 + 215.0 * frac) as u8)),
            );
        }
        prev = Some(pt);
    }
}

// ---------------------------------------------------------------------------
// Luau syntax highlighting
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

/// Hand-tuned Luau highlighter matched to the reference editor palette:
/// salmon keywords, teal types, cream function names, amber strings, sky-blue numbers/globals.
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

        // Whitespace runs stay in the default color.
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
// Canvas helpers
// ---------------------------------------------------------------------------

/// Subtle square grid matching the reference graph canvas.
pub fn draw_dot_grid(painter: &Painter, rect: Rect, camera_pan: Vec2, zoom: f32) {
    let mut step = 50.0 * zoom;
    while step < 22.0 {
        step *= 2.0;
    }
    while step > 96.0 {
        step /= 2.0;
    }
    let (alpha, major_alpha) = if step < 30.0 { (120, 190) } else { (150, 230) };
    let origin = rect.center() + camera_pan * zoom;
    let start_x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
    let start_y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
    let line = Stroke::new(1.0_f32, with_alpha(CANVAS_GRID, alpha));
    let mut col = 0usize;
    let mut x = start_x;
    while x <= rect.right() {
        let ix = ((x - origin.x) / step).round() as i64;
        let s = if ix.rem_euclid(4) == 0 {
            Stroke::new(1.0_f32, with_alpha(CANVAS_GRID_MAJOR, major_alpha))
        } else {
            line
        };
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], s);
        x += step;
        col += 1;
        let _ = col;
    }
    let mut y = start_y;
    while y <= rect.bottom() {
        let iy = ((y - origin.y) / step).round() as i64;
        let s = if iy.rem_euclid(4) == 0 {
            Stroke::new(1.0_f32, with_alpha(CANVAS_GRID_MAJOR, major_alpha))
        } else {
            line
        };
        painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], s);
        y += step;
    }
}

pub fn cubic_point(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let x = u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x;
    let y = u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y;
    Pos2::new(x, y)
}

pub fn paint_curve(painter: &Painter, p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, stroke: Stroke) {
    painter.add(CubicBezierShape::from_points_stroke(
        [p0, p1, p2, p3],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
}

/// Dashed version of a cubic bezier, sampled evenly along its length.
pub fn paint_dashed_curve(
    painter: &Painter,
    p0: Pos2,
    p1: Pos2,
    p2: Pos2,
    p3: Pos2,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    const STEPS: usize = 36;
    let mut prev = p0;
    let mut dist = 0.0_f32;
    let period = dash + gap;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let pt = cubic_point(p0, p1, p2, p3, t);
        let seg_len = (pt - prev).length();
        let mut travelled = 0.0_f32;
        while travelled < seg_len {
            let phase = (dist + travelled) % period;
            if phase < dash {
                let remain = (dash - phase).min(seg_len - travelled);
                let a = prev + (pt - prev) * (travelled / seg_len.max(0.001));
                let b = prev + (pt - prev) * ((travelled + remain) / seg_len.max(0.001));
                painter.line_segment([a, b], stroke);
                travelled += remain;
            } else {
                let remain = (period - phase).min(seg_len - travelled);
                travelled += remain.max(0.001);
            }
        }
        dist += seg_len;
        prev = pt;
    }
}

pub fn paint_arrow_head(painter: &Painter, from: Pos2, to: Pos2, color: Color32, size: f32) {
    let dir = (to - from).normalized();
    if !dir.is_finite() {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let p1 = to - dir * size + perp * (size * 0.62);
    let p2 = to - dir * size - perp * (size * 0.62);
    painter.add(Shape::convex_polygon(vec![to, p1, p2], color, Stroke::NONE));
}

pub struct CardVisual<'a> {
    pub accent: Color32,
    pub badge: &'a str,
    pub label: &'a str,
    pub selected: bool,
    pub hovered: bool,
    pub current: bool,
    pub visited: bool,
    pub warning: bool,
    pub pill: bool,
    pub zoom: f32,
    pub clip: Rect,
}

/// Draws a glowing dark node card (or pill for START / EXIT / FILE).
pub fn paint_card_node(painter: &Painter, rect: Rect, v: &CardVisual<'_>) {
    let radius = if v.pill { rect.height() * 0.5 } else { 5.5 };
    let z = v.zoom;
    let accent = if v.warning { AMBER } else { v.accent };

    // Outer glow.
    if v.current {
        painter.rect_stroke(
            rect.expand(2.6),
            radius + 2.6,
            Stroke::new(4.0_f32, with_alpha(LIME, 46)),
            StrokeKind::Outside,
        );
        painter.rect_stroke(
            rect.expand(0.8),
            radius + 0.8,
            Stroke::new(1.6_f32, with_alpha(LIME, 120)),
            StrokeKind::Outside,
        );
    } else if v.selected {
        painter.rect_stroke(
            rect.expand(2.4),
            radius + 2.4,
            Stroke::new(3.6_f32, with_alpha(CYAN_BRIGHT, 70)),
            StrokeKind::Outside,
        );
    } else {
        let glow = if v.hovered { 78 } else { 44 };
        painter.rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(3.2_f32, with_alpha(accent, glow)),
            StrokeKind::Outside,
        );
    }

    let base_dark = Color32::from_rgb(14, 16, 15);
    let fill = if v.current {
        mix(base_dark, LIME, 0.16)
    } else if v.selected {
        mix(base_dark, CYAN, 0.20)
    } else if v.hovered {
        mix(base_dark, accent, 0.22)
    } else if v.visited {
        mix(base_dark, accent, 0.17)
    } else {
        mix(base_dark, accent, 0.15)
    };
    painter.rect_filled(rect, radius, fill);
    // Subtle inner top sheen.
    painter.rect_stroke(
        rect.shrink(1.0),
        (radius - 1.0).max(0.0),
        Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 12)),
        StrokeKind::Inside,
    );
    let border_color = if v.current {
        LIME
    } else if v.selected {
        Color32::from_rgb(236, 250, 255)
    } else if v.hovered {
        mix(accent, TEXT, 0.25)
    } else {
        accent
    };
    let border_w = if v.current || v.selected { 2.0 } else { 1.5_f32 };
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(border_w, border_color),
        StrokeKind::Inside,
    );

    let clip = painter.with_clip_rect(rect.intersect(v.clip));
    if v.pill {
        // Parse the label into a marker + bold heading + monospace tail.
        let (marker, heading, tail): (u8, String, String) =
            if let Some(rest) = v.label.strip_prefix("Start") {
                (0, "START".to_owned(), rest.trim().to_owned())
            } else if v.label.eq_ignore_ascii_case("exit") {
                (1, "EXIT".to_owned(), String::new())
            } else {
                (1, v.label.to_uppercase(), String::new())
            };
        let head_font = font_display((10.8 * z).clamp(8.2, 13.0));
        let tail_font = font_mono((8.8 * z).clamp(7.0, 11.0));
        let head_w = if heading.is_empty() {
            0.0
        } else {
            clip.layout_no_wrap(heading.clone(), head_font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let tail_w = if tail.is_empty() {
            0.0
        } else {
            clip.layout_no_wrap(tail.clone(), tail_font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let mark_w = 7.5;
        let gap = 4.5;
        let tail_gap = if tail.is_empty() { 0.0 } else { 3.5 };
        let total = mark_w + gap + head_w + tail_gap + tail_w;
        let mut x = rect.center().x - total * 0.5;
        let cy = rect.center().y;
        let mark_color = mix(accent, TEXT, 0.15);
        if marker == 0 {
            clip.add(Shape::convex_polygon(
                vec![
                    Pos2::new(x, cy - 3.4),
                    Pos2::new(x + 6.4, cy),
                    Pos2::new(x, cy + 3.4),
                ],
                mark_color,
                Stroke::NONE,
            ));
        } else {
            clip.circle_filled(Pos2::new(x + 3.2, cy), 3.4, mark_color);
        }
        x += mark_w + gap;
        if !heading.is_empty() {
            clip.text(
                Pos2::new(x, cy + 0.2),
                Align2::LEFT_CENTER,
                &heading,
                head_font,
                mix(TEXT, accent, 0.28),
            );
            x += head_w + tail_gap;
        }
        if !tail.is_empty() {
            clip.text(
                Pos2::new(x, cy + 0.2),
                Align2::LEFT_CENTER,
                &tail,
                tail_font,
                mix(TEXT, accent, 0.52),
            );
        }
    } else {
        let pad = (11.0 * z).clamp(6.0, 11.0);
        let badge_size = (7.8 * z).clamp(6.4, 9.6);
        paint_text_tracked(
            &clip,
            Pos2::new(rect.left() + pad, rect.top() + rect.height() * 0.30),
            Align2::LEFT_CENTER,
            v.badge,
            font_semibold(badge_size),
            mix(accent, TEXT, 0.22),
            0.55,
        );
        let mut label_size = (10.9 * z).clamp(6.4, 12.6);
        let avail = (rect.width() - pad * 2.0).max(8.0);
        let measured = clip
            .layout_no_wrap(v.label.to_owned(), font_mono(label_size), Color32::WHITE)
            .size()
            .x;
        if measured > avail {
            label_size = (label_size * avail / measured).max(4.4);
        }
        clip.text(
            Pos2::new(rect.left() + pad, rect.top() + rect.height() * 0.69),
            Align2::LEFT_CENTER,
            v.label,
            font_mono(label_size),
            if v.warning {
                Color32::from_rgb(244, 232, 212)
            } else {
                Color32::from_rgb(220, 232, 235)
            },
        );
    }
}

pub fn edge_label_chip(painter: &Painter, center: Pos2, text: &str, color: Color32, zoom: f32) {
    let size = (9.2 * zoom).clamp(8.0, 10.6);
    let font = font_semibold(size);
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let rect = Rect::from_center_size(
        center,
        Vec2::new(galley.size().x + 12.0, (17.0 * zoom).clamp(15.0, 20.0)),
    );
    painter.rect_filled(rect, 4.0, Color32::from_rgb(17, 19, 18));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0_f32, with_alpha(color, 140)),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            center.x - galley.size().x * 0.5,
            center.y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
}

pub fn status_dot(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    p.circle_filled(rect.center(), size * 0.5, with_alpha(color, 42));
    p.circle_filled(rect.center(), size * 0.27, color);
}
