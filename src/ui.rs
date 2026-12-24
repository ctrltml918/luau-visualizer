//! Visual design system: palette, typography, custom-painted widgets and canvas helpers.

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

pub const BG: Color32 = Color32::from_rgb(9, 13, 21);
pub const PANEL_DEEP: Color32 = Color32::from_rgb(12, 17, 27);
pub const PANEL: Color32 = Color32::from_rgb(16, 23, 35);
pub const SURFACE: Color32 = Color32::from_rgb(21, 30, 45);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(27, 39, 58);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(33, 48, 72);
pub const EDITOR_BG: Color32 = Color32::from_rgb(11, 16, 26);
pub const CANVAS_BG: Color32 = Color32::from_rgb(10, 15, 24);
pub const CANVAS_DOT: Color32 = Color32::from_rgb(36, 49, 70);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(24, 34, 51);
pub const BORDER: Color32 = Color32::from_rgb(33, 46, 67);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(48, 65, 92);
pub const TEXT: Color32 = Color32::from_rgb(236, 242, 250);
pub const MUTED: Color32 = Color32::from_rgb(143, 158, 183);
pub const FAINT: Color32 = Color32::from_rgb(89, 105, 131);
pub const ACCENT: Color32 = Color32::from_rgb(124, 140, 255);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(147, 161, 255);
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(184, 195, 255);
pub const CYAN: Color32 = Color32::from_rgb(88, 208, 242);
pub const SUCCESS: Color32 = Color32::from_rgb(70, 223, 180);
pub const WARNING: Color32 = Color32::from_rgb(255, 198, 108);
pub const ERROR: Color32 = Color32::from_rgb(255, 125, 145);
pub const WALKTHROUGH: Color32 = Color32::from_rgb(186, 154, 255);
pub const WALKTHROUGH_LIGHT: Color32 = Color32::from_rgb(216, 198, 255);
pub const ROSE: Color32 = Color32::from_rgb(255, 145, 178);
pub const WALK_BG: Color32 = Color32::from_rgb(17, 18, 34);

// Syntax colors
pub const SYN_KEYWORD: Color32 = Color32::from_rgb(198, 165, 255);
pub const SYN_STRING: Color32 = Color32::from_rgb(247, 199, 140);
pub const SYN_NUMBER: Color32 = Color32::from_rgb(111, 214, 242);
pub const SYN_COMMENT: Color32 = Color32::from_rgb(92, 109, 138);
pub const SYN_TYPE: Color32 = Color32::from_rgb(95, 224, 192);
pub const SYN_FUNCTION: Color32 = Color32::from_rgb(134, 169, 255);
pub const SYN_CONSTANT: Color32 = Color32::from_rgb(255, 157, 178);
pub const SYN_BUILTIN: Color32 = Color32::from_rgb(126, 212, 246);
pub const SYN_TEXT: Color32 = Color32::from_rgb(217, 226, 240);

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

// ---------------------------------------------------------------------------
// Typography & theme
// ---------------------------------------------------------------------------

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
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
    if regular_ok {
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "ui_regular".to_string());
        }
    }

    // A dedicated "semibold" family so headings and controls get real weight.
    let mut semibold_list: Vec<String> = Vec::new();
    if fonts.font_data.contains_key("ui_semibold") {
        semibold_list.push("ui_semibold".to_string());
    }
    let proportional_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    semibold_list.extend(
        proportional_fallback
            .into_iter()
            .filter(|n| n != "ui_semibold"),
    );
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_list);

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
        FontId::new(18.0, FontFamily::Name("semibold".into())),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, font_semibold(12.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.5));
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.window_margin = Margin::same(10);
    style.spacing.combo_width = 180.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 9.0;
    style.visuals = build_visuals();
    ctx.set_style(style);
}

pub fn build_visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::from(12.0);
    v.menu_corner_radius = CornerRadius::from(10.0);
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    v.extreme_bg_color = EDITOR_BG;
    v.faint_bg_color = PANEL;
    v.code_bg_color = EDITOR_BG;
    v.hyperlink_color = ACCENT_LIGHT;
    v.selection.bg_fill = with_alpha(ACCENT, 86);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT_LIGHT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT_LIGHT);
    v.widgets.noninteractive = WidgetVisuals {
        bg_fill: PANEL,
        weak_bg_fill: PANEL,
        bg_stroke: Stroke::new(1.0_f32, BORDER_SOFT),
        corner_radius: CornerRadius::from(8.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.inactive = WidgetVisuals {
        bg_fill: SURFACE,
        weak_bg_fill: SURFACE,
        bg_stroke: Stroke::new(1.0_f32, BORDER),
        corner_radius: CornerRadius::from(8.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.hovered = WidgetVisuals {
        bg_fill: SURFACE_HOVER,
        weak_bg_fill: SURFACE_HOVER,
        bg_stroke: Stroke::new(1.0_f32, BORDER_STRONG),
        corner_radius: CornerRadius::from(8.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.active = WidgetVisuals {
        bg_fill: SURFACE_ACTIVE,
        weak_bg_fill: SURFACE_ACTIVE,
        bg_stroke: Stroke::new(1.0_f32, ACCENT),
        corner_radius: CornerRadius::from(8.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.widgets.open = WidgetVisuals {
        bg_fill: SURFACE_HOVER,
        weak_bg_fill: SURFACE_HOVER,
        bg_stroke: Stroke::new(1.0_f32, BORDER_STRONG),
        corner_radius: CornerRadius::from(8.0),
        fg_stroke: Stroke::new(1.0_f32, TEXT),
        expansion: 0.0,
    };
    v.override_text_color = None;
    v
}

// ---------------------------------------------------------------------------
// Icons (hand-drawn on a 14x14 grid for crisp, consistent strokes)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Clipboard,
    File,
    Folder,
    Trash,
    Play,
    Check,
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
}

pub fn paint_icon(painter: &Painter, icon: Icon, center: Pos2, color: Color32, size: f32) {
    let u = size / 14.0;
    let p = |x: f32, y: f32| Pos2::new(center.x + x * u, center.y + y * u);
    let stroke = Stroke::new((1.55 * u).max(1.1), color);
    let fill = |pts: Vec<Pos2>| {
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    match icon {
        Icon::Clipboard => {
            painter.rect_stroke(
                Rect::from_center_size(p(0.0, 1.2), Vec2::new(9.2 * u, 11.0 * u)),
                2.2 * u,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_filled(
                Rect::from_center_size(p(0.0, -4.9), Vec2::new(5.4 * u, 3.2 * u)),
                1.2 * u,
                color,
            );
        }
        Icon::File => {
            painter.add(Shape::closed_line(
                vec![
                    p(-4.6, -6.0),
                    p(1.4, -6.0),
                    p(4.6, -2.8),
                    p(4.6, 6.0),
                    p(-4.6, 6.0),
                ],
                stroke,
            ));
            painter.add(Shape::line(
                vec![p(1.4, -6.0), p(1.4, -2.8), p(4.6, -2.8)],
                stroke,
            ));
        }
        Icon::Folder => {
            painter.add(Shape::closed_line(
                vec![
                    p(-6.0, -4.4),
                    p(-1.2, -4.4),
                    p(0.6, -2.5),
                    p(6.0, -2.5),
                    p(6.0, 5.0),
                    p(-6.0, 5.0),
                ],
                stroke,
            ));
        }
        Icon::Trash => {
            painter.line_segment([p(-5.6, -4.0), p(5.6, -4.0)], stroke);
            painter.add(Shape::line(
                vec![p(-2.0, -4.0), p(-2.0, -5.8), p(2.0, -5.8), p(2.0, -4.0)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![p(-4.2, -4.0), p(-3.6, 5.6), p(3.6, 5.6), p(4.2, -4.0)],
                stroke,
            ));
            painter.line_segment([p(-1.4, -1.4), p(-1.2, 3.4)], stroke);
            painter.line_segment([p(1.4, -1.4), p(1.2, 3.4)], stroke);
        }
        Icon::Play => fill(vec![p(-3.2, -5.2), p(5.2, 0.0), p(-3.2, 5.2)]),
        Icon::Check => {
            painter.add(Shape::line(
                vec![p(-5.2, 0.6), p(-1.6, 4.2), p(5.4, -4.2)],
                Stroke::new((2.0 * u).max(1.4), color),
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
                p(0.0, -6.6),
                p(1.7, -1.7),
                p(6.6, 0.0),
                p(1.7, 1.7),
                p(0.0, 6.6),
                p(-1.7, 1.7),
                p(-6.6, 0.0),
                p(-1.7, -1.7),
            ]);
        }
        Icon::Flow => {
            let thin = Stroke::new((1.35 * u).max(1.0), color);
            painter.line_segment([p(0.0, -3.8), p(-4.2, 4.0)], thin);
            painter.line_segment([p(0.0, -3.8), p(4.2, 4.0)], thin);
            painter.circle_filled(p(0.0, -4.2), 2.1 * u, color);
            painter.circle_filled(p(-4.2, 4.2), 2.1 * u, color);
            painter.circle_filled(p(4.2, 4.2), 2.1 * u, color);
        }
        Icon::Map => {
            let thin = Stroke::new((1.45 * u).max(1.0), color);
            for y in [-4.2, 0.0, 4.2] {
                painter.circle_filled(p(-4.6, y), 1.5 * u, color);
                painter.line_segment([p(-1.4, y), p(5.2, y)], thin);
            }
        }
        Icon::Code => {
            let thin = Stroke::new((1.65 * u).max(1.1), color);
            painter.add(Shape::line(
                vec![p(-2.4, -4.6), p(-6.4, 0.0), p(-2.4, 4.6)],
                thin,
            ));
            painter.add(Shape::line(
                vec![p(2.4, -4.6), p(6.4, 0.0), p(2.4, 4.6)],
                thin,
            ));
        }
        Icon::Pin => {
            painter.circle_stroke(p(0.0, -2.7), 3.2 * u, stroke);
            painter.line_segment([p(0.0, 0.5), p(0.0, 6.2)], stroke);
            painter.line_segment([p(-3.0, 6.2), p(3.0, 6.2)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([p(-4.6, 0.0), p(4.6, 0.0)], stroke);
            painter.line_segment([p(0.0, -4.6), p(0.0, 4.6)], stroke);
        }
        Icon::Minus => {
            painter.line_segment([p(-4.6, 0.0), p(4.6, 0.0)], stroke);
        }
        Icon::Fit => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.line_segment([p(sx * 5.4, sy * 2.2), p(sx * 5.4, sy * 5.4)], stroke);
                painter.line_segment([p(sx * 2.2, sy * 5.4), p(sx * 5.4, sy * 5.4)], stroke);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Buttons, chips, tabs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnStyle {
    Primary,
    Secondary,
    Ghost,
    GhostStrong,
    Danger,
    AccentSoft,
    Violet,
}

impl BtnStyle {
    fn colors(self, hovered: bool, enabled: bool) -> (Color32, Color32, Option<Color32>) {
        let (bg, fg, border) = match self {
            BtnStyle::Primary => {
                if hovered {
                    (ACCENT_HOVER, BG, None)
                } else {
                    (ACCENT, BG, None)
                }
            }
            BtnStyle::Secondary => (
                if hovered { SURFACE_HOVER } else { SURFACE },
                TEXT,
                Some(if hovered { BORDER_STRONG } else { BORDER }),
            ),
            BtnStyle::Ghost => (
                if hovered {
                    SURFACE
                } else {
                    Color32::TRANSPARENT
                },
                if hovered { TEXT } else { MUTED },
                None,
            ),
            BtnStyle::GhostStrong => (
                if hovered {
                    SURFACE
                } else {
                    Color32::TRANSPARENT
                },
                TEXT,
                None,
            ),
            BtnStyle::Danger => (
                if hovered {
                    with_alpha(ERROR, 30)
                } else {
                    Color32::TRANSPARENT
                },
                if hovered { ERROR } else { MUTED },
                if hovered {
                    Some(with_alpha(ERROR, 80))
                } else {
                    None
                },
            ),
            BtnStyle::AccentSoft => (
                if hovered {
                    with_alpha(ACCENT, 54)
                } else {
                    with_alpha(ACCENT, 28)
                },
                ACCENT_LIGHT,
                Some(with_alpha(ACCENT, if hovered { 150 } else { 90 })),
            ),
            BtnStyle::Violet => (
                if hovered {
                    with_alpha(WALKTHROUGH, 62)
                } else {
                    with_alpha(WALKTHROUGH, 38)
                },
                WALKTHROUGH_LIGHT,
                Some(with_alpha(WALKTHROUGH, if hovered { 160 } else { 100 })),
            ),
        };
        if enabled {
            (bg, fg, border)
        } else {
            (
                bg.gamma_multiply(0.6),
                with_alpha(fg, 90),
                border.map(|b| with_alpha(b, 70)),
            )
        }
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
    let font = font_semibold(if height <= 26.0 { 11.0 } else { 12.0 });
    let measure = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE);
    let text_w = if label.is_empty() {
        0.0
    } else {
        measure.size().x
    };
    let icon_slot = if icon.is_some() { 14.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        6.0
    } else {
        0.0
    };
    let pad_x = if icon_only {
        ((height - 14.0) * 0.5).max(5.0)
    } else if icon.is_some() {
        10.0
    } else {
        12.0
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
    let (mut bg, mut fg, border) = style.colors(hovered, enabled);
    if pressed {
        bg = bg.gamma_multiply(0.88);
        fg = fg.gamma_multiply(0.92);
    }
    let painter = ui.painter();
    let radius = (height * 0.30).min(9.0);
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, bg);
    }
    if let Some(border) = border {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
    let content_w = text_w + icon_slot + gap;
    let mut x = rect.center().x - content_w * 0.5;
    if let Some(icon) = icon {
        paint_icon(painter, icon, Pos2::new(x + 7.0, rect.center().y), fg, 13.5);
        x += icon_slot + gap;
    }
    if !label.is_empty() {
        painter.text(
            Pos2::new(x, rect.center().y + 0.3),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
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

/// Label + pill switch. Returns the click response for the whole chip.
pub fn switch_chip(ui: &mut Ui, label: &str, on: bool, height: f32) -> Response {
    let enabled = ui.is_enabled();
    let font = font_semibold(11.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = 10.0 + 26.0 + 7.0 + text_w + 11.0;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    let radius = (height * 0.30).min(9.0);
    let bg = if on {
        if hovered {
            with_alpha(ACCENT, 54)
        } else {
            with_alpha(ACCENT, 28)
        }
    } else if hovered {
        SURFACE
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, bg);
    }
    if on {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, with_alpha(ACCENT, 95)),
            StrokeKind::Inside,
        );
    }
    let track = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 7.0),
        Vec2::new(26.0, 14.0),
    );
    painter.rect_filled(track, 7.0, if on { ACCENT } else { with_alpha(FAINT, 120) });
    let knob_x = if on {
        track.right() - 7.0
    } else {
        track.left() + 7.0
    };
    painter.circle_filled(
        Pos2::new(knob_x, track.center().y),
        5.0,
        if on { BG } else { MUTED },
    );
    painter.text(
        Pos2::new(track.right() + 7.0, rect.center().y + 0.3),
        Align2::LEFT_CENTER,
        label,
        font,
        if on { TEXT } else { MUTED },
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
    badge_sized(ui, text, fg, bg, border, 9.6, 18.0)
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
    let width = text_w + 13.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, height * 0.5, bg);
    }
    if let Some(border) = border {
        painter.rect_stroke(
            rect,
            height * 0.5,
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
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, 18.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        (rect.center().y - 8.0)..=(rect.center().y + 8.0),
        Stroke::new(1.0_f32, BORDER),
    );
}

pub fn legend_item(ui: &mut Ui, label: &str, color: Color32, dashed: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 14.0), Sense::hover());
    let y = rect.center().y;
    let stroke = Stroke::new(1.6_f32, color);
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
            .font(FontId::proportional(10.8))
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

pub fn segmented_tabs(ui: &mut Ui, current: &mut WorkspaceTab, tabs: &[(WorkspaceTab, &str)]) {
    egui::Frame::new()
        .fill(PANEL_DEEP)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(10.0)
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (tab, label) in tabs {
                    if tab_pill(ui, *tab, label, *current == *tab).clicked() {
                        *current = *tab;
                    }
                }
            });
        });
}

fn tab_pill(ui: &mut Ui, tab: WorkspaceTab, label: &str, selected: bool) -> Response {
    let font = font_semibold(11.8);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = 11.0 + 14.0 + 6.0 + text_w + 12.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let bg = if selected {
        SURFACE_HOVER
    } else if hovered {
        SURFACE
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, 8.0, bg);
    }
    if selected {
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.0_f32, with_alpha(ACCENT, 80)),
            StrokeKind::Inside,
        );
    }
    let fg = if selected || hovered { TEXT } else { MUTED };
    let icon_color = if selected { ACCENT_LIGHT } else { MUTED };
    paint_icon(
        painter,
        tab.icon(),
        Pos2::new(rect.left() + 11.0 + 7.0, rect.center().y),
        icon_color,
        13.5,
    );
    painter.text(
        Pos2::new(rect.left() + 11.0 + 14.0 + 6.0, rect.center().y + 0.3),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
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
        painter.rect_filled(rect, 7.0, SURFACE);
        painter.rect_stroke(rect, 7.0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);
    } else if hovered {
        painter.rect_filled(rect, 7.0, with_alpha(SURFACE, 170));
    }
    if selected {
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 1.0, rect.center().y - 7.0),
                Vec2::new(3.0, 14.0),
            ),
            1.5,
            ACCENT,
        );
    }
    paint_icon(
        painter,
        Icon::File,
        Pos2::new(rect.left() + 17.0, rect.center().y),
        if selected { ACCENT_LIGHT } else { FAINT },
        12.0,
    );
    let clipped = painter.with_clip_rect(rect.shrink2(Vec2::new(4.0, 0.0)));
    clipped.text(
        Pos2::new(rect.left() + 29.0, rect.center().y + 0.3),
        Align2::LEFT_CENTER,
        label,
        if selected {
            font_semibold(11.5)
        } else {
            FontId::proportional(11.5)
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

pub fn draw_logo(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect.expand(3.0), 11.0, with_alpha(ACCENT, 26));
    painter.rect_filled(rect, 9.0, ACCENT);
    painter.rect_stroke(
        rect,
        9.0,
        Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 60)),
        StrokeKind::Inside,
    );
    let c = rect.center();
    let ink = Color32::from_rgb(10, 14, 26);
    let top = Pos2::new(c.x, c.y - 6.0);
    let left = Pos2::new(c.x - 5.2, c.y + 5.0);
    let right = Pos2::new(c.x + 5.2, c.y + 5.0);
    let stroke = Stroke::new(2.0_f32, ink);
    painter.line_segment([top, left], stroke);
    painter.line_segment([top, right], stroke);
    painter.circle_filled(top, 2.5, ink);
    painter.circle_filled(left, 2.5, ink);
    painter.circle_filled(right, 2.5, ink);
    painter.circle_filled(top, 1.05, ACCENT_LIGHT);
    painter.circle_filled(left, 1.05, CYAN);
    painter.circle_filled(right, 1.05, SUCCESS);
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

/// Hand-tuned Luau highlighter (indigo keywords, mint types, warm strings).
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
            let color = if matches!(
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
            ) {
                SYN_KEYWORD
            } else if matches!(word, "true" | "false" | "nil") {
                SYN_CONSTANT
            } else if matches!(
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
            ) {
                SYN_TYPE
            } else if was_function_name {
                SYN_FUNCTION
            } else if matches!(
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
                    | "unpack"
            ) {
                SYN_BUILTIN
            } else if matches!(
                word,
                "workspace" | "game" | "script" | "task" | "math" | "os" | "debug"
            ) {
                SYN_BUILTIN
            } else if word.chars().next().is_some_and(|c| c.is_uppercase()) {
                SYN_TYPE
            } else if next_non_ws == Some('(') || next_non_ws == Some('{') {
                SYN_FUNCTION
            } else {
                SYN_TEXT
            };
            let is_function_kw = word == "function";
            push!(word, color);
            after_function = is_function_kw;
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
        push!(&text[i..i + ch_len], SYN_TEXT);
        i += ch_len;
    }
    flush!();
    job
}

// ---------------------------------------------------------------------------
// Canvas helpers
// ---------------------------------------------------------------------------

pub fn draw_dot_grid(painter: &Painter, rect: Rect, camera_pan: Vec2, zoom: f32) {
    let mut step = 26.0 * zoom;
    while step < 17.0 {
        step *= 2.0;
    }
    if step > 64.0 {
        step /= 2.0;
    }
    let alpha = if step < 28.0 { 95 } else { 70 };
    let dot = with_alpha(CANVAS_DOT, alpha);
    let center = rect.center();
    let origin = center + camera_pan * zoom;
    let start_x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
    let start_y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
    let mut x = start_x;
    while x <= rect.right() {
        let mut y = start_y;
        while y <= rect.bottom() {
            painter.circle_filled(Pos2::new(x, y), 1.15, dot);
            y += step;
        }
        x += step;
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
    let p1 = to - dir * size + perp * (size * 0.55);
    let p2 = to - dir * size - perp * (size * 0.55);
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

/// Draws a polished graph card node. Geometry comes from the graph layout.
pub fn paint_card_node(painter: &Painter, rect: Rect, v: &CardVisual<'_>) {
    let radius = if v.pill { rect.height() * 0.5 } else { 10.0 };
    let z = v.zoom;

    if v.current {
        painter.rect_stroke(
            rect.expand(4.0),
            radius + 3.0,
            Stroke::new(1.6_f32, with_alpha(WALKTHROUGH, 60)),
            StrokeKind::Outside,
        );
    } else if v.selected {
        painter.rect_stroke(
            rect.expand(4.0),
            radius + 3.0,
            Stroke::new(1.6_f32, with_alpha(ACCENT, 55)),
            StrokeKind::Outside,
        );
    }

    let fill = if v.current {
        Color32::from_rgb(34, 27, 56)
    } else if v.selected {
        Color32::from_rgb(25, 34, 62)
    } else if v.hovered {
        SURFACE_HOVER
    } else {
        Color32::from_rgb(19, 28, 43)
    };
    let border_color = if v.current {
        WALKTHROUGH
    } else if v.selected {
        ACCENT_LIGHT
    } else if v.warning {
        WARNING
    } else if v.visited {
        with_alpha(WALKTHROUGH, 170)
    } else if v.hovered {
        with_alpha(v.accent, 200)
    } else {
        BORDER
    };
    let border_w = if v.current || v.selected {
        1.8
    } else {
        1.1_f32
    };

    painter.rect_filled(
        rect.translate(Vec2::new(0.0, 2.5)),
        radius,
        Color32::from_black_alpha(70),
    );
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect.shrink(0.5),
        radius,
        Stroke::new(
            1.0_f32,
            with_alpha(Color32::WHITE, if v.selected || v.current { 16 } else { 7 }),
        ),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(border_w, border_color),
        StrokeKind::Inside,
    );

    let clip = painter.with_clip_rect(rect.intersect(v.clip));
    if v.pill {
        let text_size = (11.4 * z).clamp(7.8, 13.2);
        let font = font_semibold(text_size);
        let text_w = clip
            .layout_no_wrap(v.label.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let dot_r = (3.2 * z).clamp(2.4, 3.8);
        let gap = 7.0;
        let start_x = rect.center().x - (text_w + dot_r * 2.0 + gap) * 0.5;
        clip.circle_filled(Pos2::new(start_x + dot_r, rect.center().y), dot_r, v.accent);
        clip.text(
            Pos2::new(start_x + dot_r * 2.0 + gap, rect.center().y + 0.3),
            Align2::LEFT_CENTER,
            v.label,
            font,
            TEXT,
        );
    } else {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 1.0, rect.top() + 10.0),
            Vec2::new(3.0, (rect.height() - 20.0).max(8.0)),
        );
        painter.rect_filled(bar, 1.5, v.accent);

        let badge_size = (8.3 * z).clamp(6.6, 9.8);
        clip.text(
            Pos2::new(rect.left() + 15.0, rect.top() + rect.height() * 0.28),
            Align2::LEFT_CENTER,
            v.badge,
            font_semibold(badge_size),
            if v.warning {
                WARNING
            } else {
                with_alpha(v.accent, 235)
            },
        );
        let mut label_size = (11.2 * z).clamp(6.2, 13.0);
        // Guarantee the monospace label fits inside the card at every zoom level.
        let avail = (rect.width() - 28.0).max(8.0);
        let measured = clip
            .layout_no_wrap(v.label.to_owned(), font_mono(label_size), Color32::WHITE)
            .size()
            .x;
        if measured > avail {
            label_size = (label_size * avail / measured).max(4.2);
        }
        clip.text(
            Pos2::new(rect.left() + 15.0, rect.top() + rect.height() * 0.67),
            Align2::LEFT_CENTER,
            v.label,
            font_mono(label_size),
            if v.warning {
                Color32::from_rgb(242, 230, 214)
            } else {
                TEXT
            },
        );
    }
}

pub fn edge_label_chip(painter: &Painter, center: Pos2, text: &str, color: Color32, zoom: f32) {
    let size = (9.4 * zoom).clamp(8.0, 10.8);
    let font = font_semibold(size);
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let rect = Rect::from_center_size(
        center,
        Vec2::new(galley.size().x + 12.0, (17.0 * zoom).clamp(15.0, 20.0)),
    );
    painter.rect_filled(rect, 6.0, Color32::from_rgb(12, 18, 30));
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, with_alpha(color, 110)),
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
    p.circle_filled(rect.center(), size * 0.5, with_alpha(color, 38));
    p.circle_filled(rect.center(), size * 0.26, color);
}
