//! Human-readable GM program / drum-kit selector shared by the channel rack,
//! mixer strip, and Channel Properties dialog.

use super::theme;
use crate::program_label;
use eframe::egui::{self, RichText};
use mihray::project::clamp_program_for_channel;
use std::hash::Hasher;

/// Names selectable for a channel: 128 GM programs, or 9 drum kits on MIDI
/// channel 9.
pub fn program_names(midi_channel: u8) -> &'static [&'static str] {
    if midi_channel == 9 {
        &crate::DRUM_KITS
    } else {
        &crate::GM_NAMES
    }
}

/// Draw the program ComboBox. Returns true when the selection changed (the
/// value is clamped to the channel's legal range before returning).
pub fn program_combo(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    midi_channel: u8,
    program: &mut u8,
) -> bool {
    let before = *program;
    let names = program_names(midi_channel);
    let width = ui.available_width().clamp(120.0, 190.0);

    // egui 0.35 salts need Hash + Debug; fold the caller's Hash-only salt
    // into a stable Id so the public signature stays minimal.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id_salt.hash(&mut hasher);
    let id = egui::Id::new(("program-combo", hasher.finish()));

    egui::ComboBox::from_id_salt(id)
        .selected_text(
            RichText::new(program_label(midi_channel, *program))
                .size(theme::FONT_BODY)
                .color(theme::color::TEXT),
        )
        .width(width)
        .show_ui(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (index, name) in names.iter().enumerate() {
                        let value = index as u8;
                        ui.selectable_value(program, value, format!("{} {}", index + 1, name));
                    }
                });
        });

    *program = clamp_program_for_channel(midi_channel, *program);
    *program != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use mihray::project::clamp_program_for_channel;

    #[test]
    fn program_names_melodic_has_128_gm_programs() {
        assert_eq!(program_names(0).len(), 128);
    }

    #[test]
    fn program_names_drum_channel_has_9_kits() {
        assert_eq!(program_names(9).len(), 9);
    }

    #[test]
    fn program_names_use_the_expected_first_names() {
        assert_eq!(program_names(0)[0], "Piano");
        assert_eq!(program_names(9)[3], "Electronic");
    }

    #[test]
    fn drum_program_clamps_to_kit_range() {
        assert_eq!(clamp_program_for_channel(9, 42), 8);
        assert_eq!(clamp_program_for_channel(0, 42), 42);
    }
}
