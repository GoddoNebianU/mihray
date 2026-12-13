//! Channel strip controls shared by the Channel Rack and the Mixer.
//!
//! Both screens used to duplicate program/volume/pan/mute/solo/articulation.
//! Layout differs (rack is a wide row, mixer is a narrow strip) but the controls
//! and their persist semantics are identical.

use super::controls::{level_slider, status_chip, ChipStyle};
use crate::ui::program_select::program_combo;
use crate::ui::theme::{self, color};
use eframe::egui::{self, RichText, Ui};
use mihray::project::{Articulation, Channel};

pub const MIXER_STRIP_W: f32 = 156.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelLayout {
    Rack,
    Mixer,
}

impl ChannelLayout {
    fn id_prefix(self) -> &'static str {
        match self {
            ChannelLayout::Rack => "rack-channel",
            ChannelLayout::Mixer => "mixer-channel",
        }
    }

    pub fn strip_width(self) -> f32 {
        match self {
            ChannelLayout::Rack => f32::INFINITY,
            ChannelLayout::Mixer => MIXER_STRIP_W,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelStripOutcome {
    /// 控件值变了，需要重算调度/同步编辑器。
    pub changed: bool,
    /// 拖动结束或点击切换，需要持久化。
    pub commit: bool,
}

/// Draw the editable controls of one channel.
///
/// Callers own the header (name/select/rename/gear) and decide what to do with
/// `changed`/`commit`; this keeps the existing per-screen data flow intact.
pub fn channel_strip(
    ui: &mut Ui,
    channel: &mut Channel,
    layout: ChannelLayout,
) -> ChannelStripOutcome {
    let mut outcome = ChannelStripOutcome::default();
    if layout == ChannelLayout::Mixer {
        ui.set_width(layout.strip_width());
    }
    let midi_channel = channel.midi_channel;
    let prefix = layout.id_prefix();
    let channel_id = channel.id;

    if program_combo(
        ui,
        (prefix, "program", channel_id),
        midi_channel,
        &mut channel.program,
    ) {
        outcome.changed = true;
        outcome.commit = true;
    }

    let volume = level_slider(ui, &mut channel.volume, 0.0..=1.0, "VOL", false);
    apply_slider(&mut outcome, volume);
    let pan = level_slider(ui, &mut channel.pan, -1.0..=1.0, "PAN", true);
    apply_slider(&mut outcome, pan);

    match layout {
        ChannelLayout::Rack => {
            ui.horizontal(|ui| {
                if status_chip(ui, channel.muted, "Mute", ChipStyle::Mute)
                    .on_hover_text("静音该通道")
                    .clicked()
                {
                    channel.muted = !channel.muted;
                    outcome.changed = true;
                    outcome.commit = true;
                }
                if status_chip(ui, channel.solo, "Solo", ChipStyle::Solo)
                    .on_hover_text("独奏该通道（其他通道静音）")
                    .clicked()
                {
                    channel.solo = !channel.solo;
                    outcome.changed = true;
                    outcome.commit = true;
                }
                ui.add_space(theme::SPACE_XS);
                let width = ui.available_width().clamp(84.0, 120.0);
                if articulation_combo(
                    ui,
                    (prefix, "articulation", channel_id),
                    &mut channel.articulation,
                    width,
                ) {
                    outcome.changed = true;
                    outcome.commit = true;
                }
            });
        }
        ChannelLayout::Mixer => {
            ui.horizontal(|ui| {
                if status_chip(ui, channel.muted, "Mute", ChipStyle::Mute)
                    .on_hover_text("静音该通道")
                    .clicked()
                {
                    channel.muted = !channel.muted;
                    outcome.changed = true;
                    outcome.commit = true;
                }
                if status_chip(ui, channel.solo, "Solo", ChipStyle::Solo)
                    .on_hover_text("独奏该通道（其他通道静音）")
                    .clicked()
                {
                    channel.solo = !channel.solo;
                    outcome.changed = true;
                    outcome.commit = true;
                }
            });
            if articulation_combo(
                ui,
                (prefix, "articulation", channel_id),
                &mut channel.articulation,
                MIXER_STRIP_W - theme::SPACE_SM as f32 * 2.0,
            ) {
                outcome.changed = true;
                outcome.commit = true;
            }
        }
    }

    outcome
}

fn apply_slider(outcome: &mut ChannelStripOutcome, slider: super::controls::SliderOutcome) {
    if slider.changed {
        outcome.changed = true;
    }
    if slider.commit {
        outcome.commit = true;
    }
}

fn articulation_combo(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    articulation: &mut Articulation,
    width: f32,
) -> bool {
    let before = *articulation;
    egui::ComboBox::from_id_salt(id_salt)
        .width(width)
        .selected_text(
            RichText::new(articulation.label())
                .size(theme::FONT_BODY)
                .color(color::TEXT),
        )
        .show_ui(ui, |ui| {
            for candidate in Articulation::ALL {
                ui.selectable_value(articulation, candidate, candidate.label());
            }
        });
    *articulation != before
}

/// Minimal channel header used by both screens: selectable name + Ch badge.
pub fn channel_title(ui: &mut Ui, name: &str, midi_channel: u8, selected: bool) -> egui::Response {
    ui.horizontal(|ui| {
        let name_width = (ui.available_width() - 46.0).max(60.0);
        let shown = super::panel::elide(name, name_width, theme::FONT_BODY);
        let response = ui
            .selectable_label(
                selected,
                RichText::new(shown).size(theme::FONT_BODY).strong(),
            )
            .on_hover_text(name);
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label(
                    RichText::new(format!("Ch {}", midi_channel + 1))
                        .size(theme::FONT_SMALL)
                        .color(color::TEXT_MUTED),
                );
            },
        );
        response
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_widths_are_stable() {
        assert_eq!(ChannelLayout::Mixer.strip_width(), MIXER_STRIP_W);
        assert_eq!(ChannelLayout::Rack.strip_width(), f32::INFINITY);
        assert!(MIXER_STRIP_W >= 120.0);
    }

    #[test]
    fn layouts_use_distinct_widget_ids() {
        assert_ne!(
            ChannelLayout::Rack.id_prefix(),
            ChannelLayout::Mixer.id_prefix()
        );
    }
}
