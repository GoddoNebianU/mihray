//! Buttons, tabs, faders, chips and dialog footers.

use super::super::theme::{self, color};
use eframe::egui::{
    self, Align, Button, Color32, Layout, Response, RichText, Stroke, Ui, Vec2,
};
use std::ops::RangeInclusive;

/// 22px square icon button with a tooltip.
pub fn icon_button(ui: &mut Ui, glyph: &str, tooltip: &str) -> Response {
    let response = ui.add_sized(
        [theme::CONTROL_COMPACT, theme::CONTROL_COMPACT],
        Button::new(
            RichText::new(glyph)
                .size(13.0)
                .color(color::TEXT_SECONDARY),
        ),
    );
    response.on_hover_text(tooltip)
}

/// Text button sized for a toolbar row.
pub fn toolbar_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        Button::new(RichText::new(text).size(theme::FONT_BODY))
            .min_size(Vec2::new(0.0, theme::CONTROL_COMPACT)),
    )
}

/// View/tool tab: raised background plus a 2px accent underline when selected.
pub fn tab(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let text = RichText::new(text).size(theme::FONT_BODY).color(if selected {
        color::TEXT
    } else {
        color::TEXT_SECONDARY
    });
    let fill = if selected {
        color::SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(1.0, color::BORDER)
    } else {
        Stroke::NONE
    };
    let response = ui.add(
        Button::new(text)
            .fill(fill)
            .stroke(stroke)
            .frame(selected)
            .min_size(Vec2::new(0.0, theme::CONTROL_H - 2.0)),
    );
    if selected {
        let rect = response.rect;
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + theme::SPACE_XS, rect.bottom() - 2.0),
                egui::pos2(rect.right() - theme::SPACE_XS, rect.bottom()),
            ),
            0.0,
            color::ACCENT,
        );
    }
    response
}

/// Compact link-style tab used inside the piano-roll second toolbar row.
pub fn chip_tab(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let text = RichText::new(text)
        .size(theme::FONT_SMALL)
        .color(if selected {
            color::TEXT
        } else {
            color::TEXT_SECONDARY
        });
    ui.add(
        Button::new(text)
            .fill(if selected {
                color::ACCENT_BG
            } else {
                Color32::TRANSPARENT
            })
            .stroke(if selected {
                Stroke::new(1.0, color::ACCENT)
            } else {
                Stroke::NONE
            })
            .frame(selected)
            .min_size(Vec2::new(0.0, theme::CONTROL_COMPACT)),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipStyle {
    Mute,
    Solo,
}

impl ChipStyle {
    fn tone(self) -> Color32 {
        match self {
            ChipStyle::Mute => color::MUTE,
            ChipStyle::Solo => color::SOLO,
        }
    }
}

/// Mute/Solo-style latching chip.
pub fn status_chip(ui: &mut Ui, on: bool, label: &str, style: ChipStyle) -> Response {
    let tone = style.tone();
    let fill = if on {
        tone.gamma_multiply(0.28)
    } else {
        color::SUNKEN
    };
    ui.add_sized(
        [40.0, theme::CONTROL_COMPACT],
        Button::new(
            RichText::new(label)
                .size(theme::FONT_SMALL)
                .color(if on { color::TEXT } else { color::TEXT_SECONDARY }),
        )
        .fill(fill)
        .stroke(Stroke::new(
            1.0,
            if on { tone } else { color::BORDER_STRONG },
        )),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SliderOutcome {
    pub changed: bool,
    pub commit: bool,
}

/// Volume/pan row: fixed label, rail, right-aligned numeric readout.
/// Commits on release, matching the old per-widget persist semantics.
pub fn level_slider(
    ui: &mut Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    label: &str,
    pan: bool,
) -> SliderOutcome {
    let mut outcome = SliderOutcome::default();
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(30.0, theme::CONTROL_COMPACT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(label)
                        .size(theme::FONT_SMALL)
                        .color(color::TEXT_MUTED),
                );
            },
        );
        let value_width = 42.0;
        let slider_width =
            (ui.available_width() - value_width - theme::SPACE_XS).max(48.0);
        let response = ui.add_sized(
            [slider_width, theme::CONTROL_COMPACT],
            egui::Slider::new(value, range).show_value(false),
        );
        if response.changed() {
            outcome.changed = true;
            if !response.dragged() {
                outcome.commit = true;
            }
        }
        if response.drag_stopped() {
            outcome.commit = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format_level(*value, pan))
                    .monospace()
                    .size(theme::FONT_SMALL)
                    .color(color::TEXT_SECONDARY),
            );
        });
    });
    outcome
}

/// Volume and pan readouts stay short so the fader row never wraps.
pub fn format_level(value: f32, pan: bool) -> String {
    if pan {
        let value = value.clamp(-1.0, 1.0);
        if value.abs() < 0.005 {
            "C".to_owned()
        } else if value < 0.0 {
            format!("L{:02}", (value.abs() * 100.0).round() as i32)
        } else {
            format!("R{:02}", (value * 100.0).round() as i32)
        }
    } else {
        format!("{:.0}%", value.clamp(0.0, 1.0) * 100.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FooterAction {
    Cancel,
    Confirm,
}

/// Title + optional subtitle for a modal.
pub fn dialog_title(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.label(
        RichText::new(title)
            .size(theme::FONT_TITLE)
            .strong()
            .color(color::TEXT),
    );
    if let Some(subtitle) = subtitle {
        ui.add_space(theme::SPACE_XS);
        super::feedback::hint(ui, subtitle);
    }
    ui.add_space(theme::SPACE_MD);
}

/// Right-aligned Cancel + primary/danger confirm. One implementation so the
/// destructive action always reads the same.
pub fn dialog_footer(ui: &mut Ui, confirm_label: &str, destructive: bool) -> Option<FooterAction> {
    ui.add_space(theme::SPACE_SM);
    ui.separator();
    let mut action = None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let confirm = if destructive {
            theme::danger_button(confirm_label)
        } else {
            theme::primary_button(confirm_label)
        };
        if ui
            .add_sized([104.0, theme::CONTROL_LARGE], confirm)
            .clicked()
        {
            action = Some(FooterAction::Confirm);
        }
        if ui
            .add_sized([80.0, theme::CONTROL_LARGE], Button::new("取消"))
            .clicked()
        {
            action = Some(FooterAction::Cancel);
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_reads_as_percent() {
        assert_eq!(format_level(0.8, false), "80%");
        assert_eq!(format_level(0.0, false), "0%");
        assert_eq!(format_level(1.0, false), "100%");
        assert_eq!(format_level(1.7, false), "100%");
    }

    #[test]
    fn pan_reads_as_center_left_or_right() {
        assert_eq!(format_level(0.0, true), "C");
        assert_eq!(format_level(-0.5, true), "L50");
        assert_eq!(format_level(0.25, true), "R25");
        assert_eq!(format_level(2.0, true), "R100");
    }

    #[test]
    fn chip_styles_have_distinct_tones() {
        assert_ne!(ChipStyle::Mute.tone(), ChipStyle::Solo.tone());
    }
}
