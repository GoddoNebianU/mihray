use super::dialogs::Dialog;
use super::MainView;
use crate::DawApp;
use eframe::egui::{self, Button};

pub fn show(app: &mut DawApp, ui: &mut egui::Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        file_menu(app, ui);
        edit_menu(app, ui);
        view_menu(app, ui);
        channel_menu(app, ui);
        pattern_menu(app, ui);
        track_menu(app, ui);
    });
}

fn file_menu(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.menu_button("File", |ui| {
        let open = app.project_path.is_some();
        if ui.button("New Project…").clicked() {
            app.open_new_dialog();
            ui.close();
        }
        if ui.button("Open Project…").clicked() {
            app.open_open_dialog();
            ui.close();
        }
        if ui.add_enabled(open, Button::new("Save As…")).clicked() {
            app.open_save_as_dialog();
            ui.close();
        }
        if ui
            .add_enabled(open, Button::new("Project Settings…"))
            .clicked()
        {
            app.open_settings_dialog();
            ui.close();
        }
        if ui.add_enabled(open, Button::new("Export Audio…")).clicked() {
            app.open_export_dialog();
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(open, Button::new("Close Project")).clicked() {
            app.close_project();
            ui.close();
        }
        if ui.button("Quit").clicked() {
            if app.project_path.is_some() {
                app.persist();
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    });
}

fn edit_menu(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.menu_button("Edit", |ui| {
        let has_editor = app.editor.is_some();
        let can_undo = app.can_undo();
        let can_redo = app.can_redo();
        let has_selection = app
            .editor
            .as_ref()
            .is_some_and(|editor| editor.selected.is_some());
        if ui.add_enabled(can_undo, Button::new("Undo")).clicked() {
            app.undo();
            ui.close();
        }
        if ui.add_enabled(can_redo, Button::new("Redo")).clicked() {
            app.redo();
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(has_editor, Button::new("Select All"))
            .clicked()
        {
            app.menu_select_all();
            ui.close();
        }
        if ui
            .add_enabled(has_editor && has_selection, Button::new("Delete"))
            .clicked()
        {
            app.menu_delete();
            ui.close();
        }
    });
}

fn view_menu(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.menu_button("View", |ui| {
        if ui
            .selectable_label(app.main_view == MainView::Playlist, "Playlist")
            .clicked()
        {
            app.switch_view(MainView::Playlist);
            ui.close();
        }
        if ui
            .selectable_label(app.main_view == MainView::Mixer, "Mixer")
            .clicked()
        {
            app.switch_view(MainView::Mixer);
            ui.close();
        }
        ui.separator();
        if ui.button("Zoom In").clicked() {
            app.playlist.zoom_by(1.25);
            ui.close();
        }
        if ui.button("Zoom Out").clicked() {
            app.playlist.zoom_by(0.8);
            ui.close();
        }
        if ui.button("Fit").clicked() {
            app.fit_playlist();
            ui.close();
        }
    });
}

fn channel_menu(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.menu_button("Channel", |ui| {
        let open = app.project_path.is_some();
        let selected = app.selected_channel;
        if ui.add_enabled(open, Button::new("Add Channel")).clicked() {
            app.add_channel();
            ui.close();
        }
        if ui
            .add_enabled(
                open && selected.is_some(),
                Button::new("Delete Selected Channel"),
            )
            .clicked()
        {
            if let Some(index) = selected {
                if let Some(channel) = app.project.channels.get(index) {
                    app.dialog = Some(Dialog::ConfirmDeleteChannel {
                        id: channel.id,
                        name: channel.name.clone(),
                    });
                }
            }
            ui.close();
        }
        if ui
            .add_enabled(
                open && selected.is_some(),
                Button::new("Channel Properties…"),
            )
            .clicked()
        {
            if let Some(index) = selected {
                app.open_channel_dialog(index);
            }
            ui.close();
        }
    });
}

fn pattern_menu(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.menu_button("Pattern", |ui| {
        let open = app.project_path.is_some();
        let selected = app.selected_pattern;
        if ui.add_enabled(open, Button::new("Add Pattern")).clicked() {
            if let Err(error) = app.add_pattern() {
                app.error = Some(error);
            }
            ui.close();
        }
        if ui
            .add_enabled(
                open && selected.is_some(),
                Button::new("Open in Piano Roll"),
            )
            .clicked()
        {
            if let Some(id) = selected {
                app.open_editor(id);
            }
            ui.close();
        }
        if ui
            .add_enabled(
                open && selected.is_some(),
                Button::new("Pattern Properties…"),
            )
            .clicked()
        {
            if let Some(id) = selected {
                app.open_pattern_dialog_by_id(id);
            }
            ui.close();
        }
        if ui
            .add_enabled(open && selected.is_some(), Button::new("Delete Pattern"))
            .clicked()
        {
            if let Some(id) = selected {
                if let Some(pattern) = app.project.patterns.iter().find(|pattern| pattern.id == id)
                {
                    app.dialog = Some(Dialog::ConfirmDeletePattern {
                        id,
                        name: pattern.name.clone(),
                    });
                }
            }
            ui.close();
        }
    });
}

fn track_menu(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.menu_button("Track", |ui| {
        let open = app.project_path.is_some();
        let selected = app.selected_track;
        if ui.add_enabled(open, Button::new("Add Track")).clicked() {
            app.add_track();
            ui.close();
        }
        if ui
            .add_enabled(
                open && selected.is_some() && app.selected_pattern.is_some(),
                Button::new("Add Clip to Selected Track"),
            )
            .clicked()
        {
            if let Err(error) = app.add_clip_to_selected() {
                app.error = Some(error);
            }
            ui.close();
        }
        if ui
            .add_enabled(
                open && selected.is_some(),
                Button::new("Delete Selected Track"),
            )
            .clicked()
        {
            if let Some(index) = selected {
                app.delete_track(index);
            }
            ui.close();
        }
    });
}
