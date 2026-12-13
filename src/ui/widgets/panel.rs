//! Panel chrome: headers, cards, badges and form grids.

use super::super::theme::{self, color};
use eframe::egui::{self, Align, Layout, RichText, Stroke};

/// Panel title with a right-aligned action area and a hairline under it.
pub fn panel_header(ui: &mut egui::Ui, title: &str, right: impl FnOnce(&mut egui::Ui)) {
    let response = ui
        .horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(theme::FONT_HEADING)
                    .color(color::TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        })
        .response;
    let y = response.rect.bottom() + theme::SPACE_XS * 0.5;
    ui.painter().line_segment(
        [
            egui::pos2(response.rect.left(), y),
            egui::pos2(response.rect.right(), y),
        ],
        Stroke::new(1.0, color::BORDER),
    );
    ui.add_space(theme::SPACE_XS);
}

/// 1px horizontal rule at the current cursor, then a small gap.
pub fn hairline(ui: &mut egui::Ui) {
    let top = ui.available_rect_before_wrap().top();
    let left = ui.max_rect().left();
    let right = ui.max_rect().right();
    ui.painter().line_segment(
        [egui::pos2(left, top), egui::pos2(right, top)],
        Stroke::new(1.0, color::BORDER),
    );
    ui.add_space(theme::SPACE_XS);
}


/// Raised card used by the channel rack and mixer strips.
///
/// Selected cards get an accent surface and border; both states share the same
/// radius, stroke width and padding model so the two screens cannot drift.
pub fn card_frame(selected: bool, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(if selected {
            color::ACCENT_BG
        } else {
            color::SURFACE
        })
        .inner_margin(margin)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
        .stroke(Stroke::new(
            1.0,
            if selected {
                color::ACCENT_DIM
            } else {
                color::BORDER
            },
        ))
}

/// Non-interactive rounded badge ("Ch 1", "3 音符", "钢琴卷帘").
pub fn badge(ui: &mut egui::Ui, text: impl Into<String>) {
    super::feedback::tone_chip(ui, &text.into(), super::feedback::Tone::Neutral);
}

/// Elide text to an approximate pixel width.
///
/// egui has no pre-layout text measurement available to callers, so this uses
/// a conservative per-glyph estimate: ASCII 0.62em, everything else 1em.
/// It keeps long channel/pattern names from overlapping the badges next to them.
pub fn elide(text: &str, max_width: f32, font_size: f32) -> String {
    let capacity = (max_width / font_size.max(1.0)).max(1.0);
    let units = |c: char| if c.is_ascii() { 0.62 } else { 1.0 };
    let total: f32 = text.chars().map(units).sum();
    if total <= capacity {
        return text.to_owned();
    }
    let budget = (capacity - 1.0).max(0.0);
    let mut out = String::new();
    let mut used = 0.0;
    for c in text.chars() {
        let width = units(c);
        if used + width > budget {
            break;
        }
        out.push(c);
        used += width;
    }
    out.push('…');
    out
}

/// Monospace numeric readout.
pub fn numeric(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(
        RichText::new(text.into())
            .monospace()
            .size(theme::FONT_SMALL)
            .color(color::TEXT_SECONDARY),
    );
}

/// Two-column property grid with the theme's row rhythm.
pub fn form_grid(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut egui::Ui),
) {
    egui::Grid::new(id_salt)
        .num_columns(2)
        .spacing([theme::SPACE_MD, theme::SPACE_SM])
        .min_col_width(86.0)
        .striped(false)
        .show(ui, add);
}

/// Muted property label for a form grid's first column.
pub fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(theme::FONT_BODY)
            .color(color::TEXT_SECONDARY),
    );
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_frame_tracks_selection() {
        let idle = card_frame(false, egui::Margin::same(8));
        let selected = card_frame(true, egui::Margin::same(8));
        assert_ne!(idle.fill, selected.fill);
        assert_ne!(idle.stroke.color, selected.stroke.color);
        assert_eq!(idle.corner_radius, selected.corner_radius);
        assert_eq!(idle.stroke.width, selected.stroke.width);
    }

    #[test]
    fn elide_keeps_short_text() {
        assert_eq!(elide("Piano", 200.0, 12.0), "Piano");
        assert_eq!(elide("", 20.0, 12.0), "");
    }

    #[test]
    fn elide_truncates_long_text_with_an_ellipsis() {
        let long = "Lead Synth Pad Wide Ensemble Layer";
        let out = elide(long, 120.0, 12.0);
        assert!(out.ends_with('…'), "{out}");
        assert!(out.chars().count() < long.chars().count());
        assert!(out.starts_with("Lead Synth"));
    }

    #[test]
    fn elide_counts_cjk_as_full_width() {
        let latin = elide("aaaaaaaaaaaaaaaaaaaa", 100.0, 12.0);
        let cjk = elide("一二三四五六七八九十一二三四五六七八九十", 100.0, 12.0);
        assert!(
            cjk.chars().count() < latin.chars().count(),
            "cjk={} latin={}",
            cjk.chars().count(),
            latin.chars().count()
        );
    }

    #[test]
    fn form_grid_spacing_stays_on_the_theme_scale() {
        let spacing = [theme::SPACE_MD, theme::SPACE_SM];
        assert!(spacing.iter().all(|v| v % 4.0 == 0.0));
        assert!(spacing[0] > spacing[1]);
    }
}
