//! Semantic colors for feedback surfaces: errors, hints, empty states, chips.

use super::super::theme::{self, color};
use eframe::egui::{self, Color32, RichText};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Error,
}

impl Tone {
    pub fn fg(self) -> Color32 {
        match self {
            Tone::Neutral => color::TEXT_SECONDARY,
            Tone::Accent => color::ACCENT,
            Tone::Success => color::SUCCESS,
            Tone::Error => color::ERROR,
        }
    }

    pub fn bg(self) -> Color32 {
        match self {
            Tone::Neutral => color::SURFACE_HOVER,
            Tone::Accent => color::ACCENT_BG,
            Tone::Success => color::SUCCESS_BG,
            Tone::Error => color::ERROR_BG,
        }
    }
}

/// Export status tone. Pure so the status bar cannot drift from the test.
pub fn export_tone(failed: bool, in_progress: bool) -> Tone {
    if failed {
        Tone::Error
    } else if in_progress {
        Tone::Accent
    } else {
        Tone::Success
    }
}

/// One-line muted hint. Never the only carrier of essential information.
pub fn hint(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(
        RichText::new(text.into())
            .size(theme::FONT_SMALL)
            .color(color::TEXT_MUTED),
    );
}

/// Error banner: icon + text, so color is not the only signal.
pub fn error_banner(ui: &mut egui::Ui, message: &str) {
    egui::Frame::new()
        .fill(color::ERROR_BG)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .stroke(egui::Stroke::new(1.0, color::ERROR))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 4.0).max(120.0));
            ui.label(
                RichText::new(format!("⚠ {message}"))
                    .size(theme::FONT_SMALL)
                    .color(color::ERROR),
            );
        });
}

/// Centered empty state: title + optional detail.
pub fn empty_state(ui: &mut egui::Ui, title: &str, detail: Option<&str>) {
    ui.vertical_centered(|ui| {
        ui.add_space(theme::SPACE_XXL);
        ui.label(
            RichText::new(title)
                .size(theme::FONT_HEADING)
                .color(color::TEXT_SECONDARY),
        );
        if let Some(detail) = detail {
            ui.add_space(theme::SPACE_XS);
            ui.label(
                RichText::new(detail)
                    .size(theme::FONT_SMALL)
                    .color(color::TEXT_MUTED),
            );
        }
        ui.add_space(theme::SPACE_XXL);
    });
}

/// Small non-interactive status chip (badge with a semantic tone).
pub fn tone_chip(ui: &mut egui::Ui, text: &str, tone: Tone) {
    egui::Frame::new()
        .fill(tone.bg())
        .inner_margin(egui::Margin::symmetric(6, 2))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .stroke(egui::Stroke::new(1.0, tone.fg()))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(theme::FONT_SMALL)
                    .color(tone.fg()),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_tone_marks_failures_and_progress() {
        assert_eq!(export_tone(true, false), Tone::Error);
        assert_eq!(export_tone(false, true), Tone::Accent);
        assert_eq!(export_tone(false, false), Tone::Success);
    }

    #[test]
    fn every_tone_has_a_readable_foreground() {
        for tone in [
            Tone::Neutral,
            Tone::Accent,
            Tone::Success,
            Tone::Error,
        ] {
            assert_ne!(tone.fg(), tone.bg(), "{tone:?} has no contrast");
        }
    }
}
