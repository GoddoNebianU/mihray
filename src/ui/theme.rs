//! Central design tokens and the one place that styles the whole app.
//!
//! Every UI file reads colors, spacing, radii and sizes from here. Do not add
//! `Color32::from_rgb` to individual widgets; extend this module instead.
//! `apply` runs once at startup (and after a theme change), never per frame.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Shadow, Stroke,
    TextStyle, Visuals,
};
use eframe::egui::style::WidgetVisuals;
use std::collections::BTreeMap;

// ---- 间距：4px 网格 --------------------------------------------------------

pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
pub const SPACE_XXL: f32 = 32.0;

// ---- 控件尺寸 --------------------------------------------------------------

pub const CONTROL_COMPACT: f32 = 24.0;
pub const CONTROL_H: f32 = 28.0;
pub const CONTROL_LARGE: f32 = 32.0;
pub const DIALOG_WIDTH: f32 = 460.0;
pub const PROPERTY_WIDTH: f32 = 380.0;

// ---- 圆角 ------------------------------------------------------------------

pub const RADIUS_SM: u8 = 3;
pub const RADIUS_MD: u8 = 4;
pub const RADIUS_LG: u8 = 6;

// ---- 字号层级 --------------------------------------------------------------

pub const FONT_SMALL: f32 = 11.0;
pub const FONT_BODY: f32 = 12.0;
pub const FONT_HEADING: f32 = 14.0;
pub const FONT_TITLE: f32 = 16.0;

/// 主题颜色 token。语义色只用于语义，不作为装饰。
pub mod color {
    use eframe::egui::Color32;

    // 四层表面：背景 / 面板 / raised / sunken，靠明度和 1px 边框分层。
    pub const BG: Color32 = Color32::from_rgb(0x12, 0x13, 0x17);
    pub const PANEL: Color32 = Color32::from_rgb(0x17, 0x18, 0x1d);
    pub const SURFACE: Color32 = Color32::from_rgb(0x1e, 0x20, 0x27);
    pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x26, 0x29, 0x33);
    pub const SUNKEN: Color32 = Color32::from_rgb(0x10, 0x11, 0x15);

    pub const BORDER: Color32 = Color32::from_rgb(0x2b, 0x2e, 0x38);
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x3a, 0x3e, 0x4b);

    pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe8, 0xee);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9a, 0xa1, 0xb0);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x85, 0x8c, 0x9b);

    pub const ACCENT: Color32 = Color32::from_rgb(0x6e, 0xa8, 0xff);
    pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x2f, 0x4f, 0x86);

    pub const SUCCESS: Color32 = Color32::from_rgb(0x4f, 0xb4, 0x77);
    pub const WARNING: Color32 = Color32::from_rgb(0xd9, 0xa4, 0x41);
    pub const ERROR: Color32 = Color32::from_rgb(0xe5, 0x64, 0x5f);

    /// 语义色的低饱和背景，用于 banner / chip / 状态底色。
    pub const SUCCESS_BG: Color32 = Color32::from_rgb(0x1a, 0x2e, 0x23);
    pub const ERROR_BG: Color32 = Color32::from_rgb(0x3a, 0x1f, 0x21);
    /// 危险按钮底色：比错误 banner 更实，确保白字可读。
    pub const DANGER_BG: Color32 = Color32::from_rgb(0x5a, 0x2a, 0x2c);
    pub const ACCENT_BG: Color32 = Color32::from_rgb(0x1b, 0x27, 0x3c);

    pub const PLAYHEAD: Color32 = Color32::from_rgb(0xff, 0x8a, 0x6b);
    pub const MUTE: Color32 = Color32::from_rgb(0xd4, 0x6a, 0x6a);
    pub const SOLO: Color32 = Color32::from_rgb(0x4f, 0xb4, 0x77);

    // 轨道/pattern 标识色：只用于 clip、缩略图和通道条首列。
    pub const TRACK_COLORS: [Color32; 8] = [
        Color32::from_rgb(0x5c, 0x8e, 0xd6),
        Color32::from_rgb(0xc4, 0x7a, 0x5c),
        Color32::from_rgb(0x62, 0xaa, 0x7c),
        Color32::from_rgb(0xb0, 0x72, 0xb0),
        Color32::from_rgb(0xc4, 0xa8, 0x55),
        Color32::from_rgb(0x4f, 0xa8, 0xac),
        Color32::from_rgb(0xcc, 0x6f, 0x8c),
        Color32::from_rgb(0x7e, 0x8b, 0xd0),
    ];

    pub const GRID_BAR: Color32 = Color32::from_rgb(0x39, 0x3d, 0x49);
    pub const GRID_BEAT: Color32 = Color32::from_rgb(0x27, 0x2a, 0x33);
}

/// 钢琴卷帘的 16 通道音符色板。同一 MIDI 通道永远同色。
pub mod note {
    use eframe::egui::Color32;

    pub const PALETTE: [Color32; 16] = [
        Color32::from_rgb(0x7a, 0x9c, 0xff),
        Color32::from_rgb(0xff, 0x8a, 0x5c),
        Color32::from_rgb(0x6d, 0xd4, 0x8a),
        Color32::from_rgb(0xe0, 0x6c, 0xc8),
        Color32::from_rgb(0xff, 0xd1, 0x66),
        Color32::from_rgb(0x59, 0xc9, 0xd6),
        Color32::from_rgb(0xff, 0x7b, 0x8f),
        Color32::from_rgb(0xa6, 0x8b, 0xff),
        Color32::from_rgb(0x8f, 0xc7, 0xff),
        Color32::from_rgb(0xff, 0xa6, 0x4d),
        Color32::from_rgb(0x9d, 0xe0, 0x6b),
        Color32::from_rgb(0xef, 0x8f, 0xb8),
        Color32::from_rgb(0x58, 0xd1, 0xa8),
        Color32::from_rgb(0xc9, 0x9b, 0x6a),
        Color32::from_rgb(0x86, 0xa8, 0xff),
        Color32::from_rgb(0xd0, 0xd0, 0xe0),
    ];
}

/// 钢琴卷帘专用表面。集中在主题里，编辑只改视觉时不用碰几何文件。
pub mod piano {
    use eframe::egui::Color32;

    use super::color;

    pub const GRID_BG: Color32 = color::SUNKEN;
    pub const ROW_BLACK: Color32 = Color32::from_rgb(0x15, 0x17, 0x1c);
    pub const ROW_WHITE: Color32 = Color32::from_rgb(0x1a, 0x1c, 0x22);
    pub const RULER_BG: Color32 = color::PANEL;
    pub const LANE_BG: Color32 = color::SUNKEN;
    pub const SPLITTER_BG: Color32 = color::SURFACE;
    pub const SPLITTER_HOVER: Color32 = color::BORDER_STRONG;

    pub const WHITE_KEY: Color32 = Color32::from_rgb(0xd6, 0xd8, 0xde);
    pub const BLACK_KEY: Color32 = Color32::from_rgb(0x22, 0x25, 0x2c);
    pub const WHITE_KEY_TEXT: Color32 = Color32::from_rgb(0x30, 0x33, 0x3a);
    pub const BLACK_KEY_TEXT: Color32 = Color32::from_rgb(0xd6, 0xd8, 0xde);

    pub const ROW_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 10);
    pub const ROW_LINE_STRONG: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 24);
    pub const SUB_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 8);
    pub const BEAT_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 18);
    pub const BAR_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 36);
    pub const NOTE_BORDER: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x10);
    pub const ANCHOR: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x10);
    pub const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 10);
    pub const GUIDE_STRONG: Color32 =
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 22);
    pub const OVERLAY_FILL: Color32 =
        Color32::from_rgba_unmultiplied_const(160, 180, 220, 24);
    pub const OVERLAY_STROKE: Color32 =
        Color32::from_rgba_unmultiplied_const(200, 215, 245, 120);
    pub const CUT_ACTIVE: Color32 = Color32::from_rgb(0xff, 0xd2, 0x78);
    pub const CUT_IDLE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 80);
}

/// 文字样式表：固定 11/12/14/16 四级，等宽用于数值读数。
pub fn text_styles() -> BTreeMap<TextStyle, FontId> {
    [
        (TextStyle::Small, FontId::new(FONT_SMALL, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(FONT_BODY, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(FONT_BODY, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(FONT_HEADING, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(FONT_SMALL, FontFamily::Monospace)),
        (
            TextStyle::Name("title".into()),
            FontId::new(FONT_TITLE, FontFamily::Proportional),
        ),
        (
            TextStyle::Name("numeric".into()),
            FontId::new(FONT_SMALL, FontFamily::Monospace),
        ),
    ]
    .into()
}

fn visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(color::TEXT);
    visuals.weak_text_color = Some(color::TEXT_MUTED);
    visuals.weak_text_alpha = 1.0;

    visuals.panel_fill = color::PANEL;
    visuals.window_fill = color::SURFACE;
    visuals.window_stroke = Stroke::new(1.0, color::BORDER_STRONG);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_highlight_topmost = false;
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.faint_bg_color = color::SURFACE;
    visuals.extreme_bg_color = color::SUNKEN;
    visuals.text_edit_bg_color = Some(color::SUNKEN);
    visuals.code_bg_color = color::SUNKEN;
    visuals.warn_fg_color = color::WARNING;
    visuals.error_fg_color = color::ERROR;
    visuals.hyperlink_color = color::ACCENT;
    visuals.selection = egui::style::Selection {
        bg_fill: color::ACCENT_DIM,
        stroke: Stroke::new(1.0, color::TEXT),
    };
    visuals.striped = false;
    visuals.button_frame = true;
    visuals.collapsing_header_frame = false;
    visuals.slider_trailing_fill = true;
    visuals.interact_cursor = Some(CursorIcon::PointingHand);
    visuals.disabled_alpha = 0.45;

    let base = WidgetVisuals {
        bg_fill: color::SUNKEN,
        weak_bg_fill: color::SURFACE,
        bg_stroke: Stroke::new(1.0, color::BORDER),
        corner_radius: CornerRadius::same(RADIUS_MD),
        fg_stroke: Stroke::new(1.0, color::TEXT),
        expansion: 0.0,
    };
    visuals.widgets.noninteractive = WidgetVisuals {
        bg_fill: color::PANEL,
        weak_bg_fill: color::PANEL,
        bg_stroke: Stroke::new(1.0, color::BORDER),
        fg_stroke: Stroke::new(1.0, color::TEXT),
        ..base
    };
    visuals.widgets.inactive = WidgetVisuals {
        bg_fill: color::BORDER,
        ..base
    };
    visuals.widgets.hovered = WidgetVisuals {
        bg_fill: color::SURFACE_HOVER,
        weak_bg_fill: color::SURFACE_HOVER,
        bg_stroke: Stroke::new(1.0, color::BORDER_STRONG),
        ..base
    };
    visuals.widgets.active = WidgetVisuals {
        bg_fill: color::ACCENT_DIM,
        weak_bg_fill: color::ACCENT_DIM,
        // 按下与键盘焦点都可见：更亮的强调边框，不依赖颜色单独表达。
        bg_stroke: Stroke::new(1.5, color::ACCENT),
        ..base
    };
    visuals.widgets.open = WidgetVisuals {
        bg_fill: color::SURFACE_HOVER,
        weak_bg_fill: color::SURFACE_HOVER,
        bg_stroke: Stroke::new(1.0, color::ACCENT),
        ..base
    };
    visuals
}

/// 应用全局主题。只在启动/主题切换时调用。
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(SPACE_SM, SPACE_XS);
        style.spacing.button_padding = egui::vec2(SPACE_SM, SPACE_XS);
        style.spacing.interact_size = egui::vec2(48.0, CONTROL_H);
        style.spacing.slider_width = 130.0;
        style.spacing.slider_rail_height = 4.0;
        style.spacing.combo_width = 120.0;
        style.spacing.icon_width = 14.0;
        style.spacing.icon_width_inner = 7.0;
        style.spacing.icon_spacing = 6.0;
        style.spacing.window_margin = Margin::same(SPACE_MD as i8);
        style.spacing.menu_margin = Margin::symmetric(SPACE_XS as i8, SPACE_XS as i8);
        style.spacing.menu_width = 240.0;
        style.spacing.tooltip_width = 420.0;
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 10.0;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.bar_outer_margin = 2.0;
        style.spacing.scroll.foreground_color = false;
        style.visuals = visuals();
        style.text_styles = text_styles();
    });
}

// ---- 共享 Frame ------------------------------------------------------------

/// 顶/底栏：面板底色 + 细边框。

/// 顶栏一行：无额外上下内边距，高度由控件自身决定。
pub fn frame_bar() -> egui::Frame {
    egui::Frame::new()
        .fill(color::PANEL)
        .inner_margin(Margin::symmetric(SPACE_SM as i8, 0))
        .stroke(Stroke::new(1.0, color::BORDER))
}

/// 棋盘的“LCD”读数条，比普通下沉框更矮。
pub fn frame_readout() -> egui::Frame {
    egui::Frame::new()
        .fill(color::SUNKEN)
        .inner_margin(Margin::symmetric(SPACE_XS as i8, 1))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .stroke(Stroke::new(1.0, color::BORDER))
}

/// 视图标签行：更深的底色，和播放列表画布连续。
pub fn frame_tabs() -> egui::Frame {
    egui::Frame::new()
        .fill(color::BG)
        .inner_margin(Margin::symmetric(SPACE_SM as i8, 0))
        .stroke(Stroke::new(1.0, color::BORDER))
}

/// 状态栏：紧凑，底部不需要额外内边距。
pub fn frame_status() -> egui::Frame {
    egui::Frame::new()
        .fill(color::PANEL)
        .inner_margin(Margin::symmetric(SPACE_SM as i8, 2))
        .stroke(Stroke::new(1.0, color::BORDER))
}

pub fn frame_panel() -> egui::Frame {
    egui::Frame::new()
        .fill(color::PANEL)
        .inner_margin(Margin::same(SPACE_SM as i8))
        .stroke(Stroke::new(1.0, color::BORDER))
}



pub fn shadow_modal() -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(140),
    }
}

pub fn frame_modal() -> egui::Frame {
    egui::Frame::new()
        .fill(color::SURFACE)
        .inner_margin(Margin::same(SPACE_LG as i8))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .stroke(Stroke::new(1.0, color::BORDER_STRONG))
        .shadow(shadow_modal())
}

/// 主按钮（确认/应用）。
pub fn primary_button(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(text)
        .fill(color::ACCENT_DIM)
        .stroke(Stroke::new(1.0, color::ACCENT))
}

/// 危险按钮（删除/覆盖）。
pub fn danger_button(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(text)
        .fill(color::DANGER_BG)
        .stroke(Stroke::new(1.0, color::ERROR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_is_on_a_4px_grid() {
        for value in [
            SPACE_XS,
            SPACE_SM,
            SPACE_MD,
            SPACE_LG,
            SPACE_XL,
            SPACE_XXL,
            CONTROL_COMPACT,
            CONTROL_H,
            CONTROL_LARGE,
        ] {
            assert_eq!(value % 4.0, 0.0, "{value} is off the 4px grid");
        }
        assert!(SPACE_XS < SPACE_SM && SPACE_SM < SPACE_MD && SPACE_MD < SPACE_LG);
    }

    #[test]
    fn font_scale_is_fixed_and_ordered() {
        assert!(FONT_SMALL < FONT_BODY);
        assert!(FONT_BODY < FONT_HEADING);
        assert!(FONT_HEADING < FONT_TITLE);
        let styles = text_styles();
        assert_eq!(styles[&TextStyle::Small].size, FONT_SMALL);
        assert_eq!(styles[&TextStyle::Body].size, FONT_BODY);
        assert_eq!(styles[&TextStyle::Button].size, FONT_BODY);
        assert_eq!(styles[&TextStyle::Heading].size, FONT_HEADING);
        assert_eq!(
            styles[&TextStyle::Name("title".into())].size,
            FONT_TITLE
        );
        assert_eq!(
            styles[&TextStyle::Name("numeric".into())].family,
            FontFamily::Monospace
        );
    }

    #[test]
    fn semantic_colors_stay_distinct() {
        let colors = [
            color::TEXT,
            color::TEXT_SECONDARY,
            color::TEXT_MUTED,
            color::ACCENT,
            color::SUCCESS,
            color::WARNING,
            color::ERROR,
            color::PLAYHEAD,
            color::MUTE,
        ];
        for (index, left) in colors.iter().enumerate() {
            for right in &colors[index + 1..] {
                assert_ne!(left, right, "semantic colors must not collapse");
            }
        }
    }

    #[test]
    fn note_palette_covers_every_midi_channel() {
        assert_eq!(note::PALETTE.len(), 16);
        assert_eq!(color::TRACK_COLORS.len(), 8);
    }
}
