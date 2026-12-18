use super::*;

fn note(key: u8, start: f64) -> MidiNote {
    MidiNote {
        channel: 0,
        key,
        velocity: 100,
        start,
        length: 1.0,
    }
}

fn snap(notes: Vec<MidiNote>) -> Snapshot {
    Snapshot { notes, ppq: 480 }
}

fn test_view() -> View {
    View {
        grid: Rect::from_min_size(Pos2::new(64.0, 22.0), Vec2::new(800.0, 500.0)),
        left_beat: 0.0,
        ppb: 70.0,
        key_height: KEY_HEIGHT,
        scroll_y: 0.0,
    }
}

#[test]
fn history_undo_redo_roundtrip() {
    let mut history = History::new();
    let a = snap(vec![note(60, 0.0)]);
    let b = snap(vec![note(60, 0.0), note(64, 1.0)]);

    history.record(a.clone());
    assert_eq!(history.undo(b.clone()), Some(a.clone()));
    assert_eq!(history.undo(a.clone()), None);
    assert_eq!(history.redo(a), Some(b.clone()));
    assert_eq!(history.redo(b), None);
}

#[test]
fn history_caps_at_100() {
    let mut history = History::new();
    for i in 0..101 {
        history.record(snap(vec![note(60, i as f64)]));
    }
    assert_eq!(history.undo.len(), HISTORY_LIMIT);
    assert_eq!(
        history.undo.first().map(|(_, snapshot)| snapshot),
        Some(&snap(vec![note(60, 1.0)]))
    );
    assert_eq!(
        history.undo.last().map(|(_, snapshot)| snapshot),
        Some(&snap(vec![note(60, 100.0)]))
    );
}

#[test]
fn history_redo_cleared_on_record() {
    let mut history = History::new();
    history.record(snap(vec![note(60, 0.0)]));
    assert_eq!(
        history.undo(snap(vec![note(61, 0.0)])),
        Some(snap(vec![note(60, 0.0)]))
    );
    assert_eq!(history.redo.len(), 1);

    history.record(snap(vec![note(62, 0.0)]));
    assert!(history.redo.is_empty());
}

#[test]
fn editor_history_stamps_monotonic_seq() {
    let mut history = History::new();
    history.record(snap(vec![note(60, 0.0)]));
    history.record(snap(vec![note(61, 0.0)]));

    let first = history.undo[0].0;
    let second = history.undo[1].0;
    assert!(first >= 1, "首个序号必须 >= 1，实际 {first}");
    assert!(second > first, "第二个序号必须更大：{first} -> {second}");
}

#[test]
fn editor_history_record_marks_clock_editor_write() {
    let mut editor = editor_with(vec![note(60, 0.0)]);
    let clock = Rc::new(HistoryClock::new());
    editor.set_clock(clock.clone());

    editor.history.record(editor.snapshot());

    assert!(clock.take_editor_write(), "记录后应标记编辑器写入");
}

#[test]
fn editor_history_undo_reuses_entry_seq() {
    let mut history = History::new();
    let a = snap(vec![note(60, 0.0)]);
    let b = snap(vec![note(60, 0.0), note(64, 1.0)]);
    history.record(a);

    let before = history.top_undo_seq();
    assert!(before.is_some(), "撤销栈顶应有序号");
    let _ = history.undo(b);
    assert_eq!(history.top_redo_seq(), before);
}

#[test]
fn editor_history_redo_reuses_entry_seq() {
    let mut history = History::new();
    let a = snap(vec![note(60, 0.0)]);
    let b = snap(vec![note(60, 0.0), note(64, 1.0)]);
    history.record(a);

    let _ = history.undo(b.clone());
    let before = history.top_redo_seq();
    assert!(before.is_some(), "重做栈顶应有序号");
    let _ = history.redo(b);
    assert_eq!(history.top_undo_seq(), before);
}

#[test]
fn end_gesture_without_changes_records_no_step() {
    let mut editor = editor_with(vec![note(60, 0.0)]);
    editor.gesture_snapshot = Some(editor.snapshot());
    editor.gesture_dirty = true;

    assert!(!editor.end_gesture());
    assert!(editor.history.undo.is_empty());
}

fn editor_with(notes: Vec<MidiNote>) -> EditorState {
    EditorState::new(0, "Pattern".to_owned(), Color32::RED, notes, 120.0, 480)
}

#[test]
fn external_notes_record_one_undo_step() {
    let old = vec![note(60, 0.0)];
    let new = vec![note(62, 1.0)];
    let mut editor = editor_with(old.clone());

    assert!(editor.apply_external_notes(new.clone(), 120.0, 480));
    assert_eq!(editor.notes, new);
    assert_eq!(editor.history.undo.len(), 1);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.notes, old);

    let current = editor.snapshot();
    let redone = editor.history.redo(current).unwrap();
    editor.restore_snapshot(redone);
    assert_eq!(editor.notes, new);
}

#[test]
fn external_notes_identical_is_noop() {
    let notes = vec![note(60, 0.0)];
    let mut editor = editor_with(notes.clone());

    assert!(!editor.apply_external_notes(notes.clone(), 120.0, 480));
    assert!(editor.history.undo.is_empty());
    assert_eq!(editor.notes, notes);
}

#[test]
fn two_external_steps_two_undos() {
    let a = vec![note(60, 0.0)];
    let b = vec![note(62, 1.0)];
    let c = vec![note(64, 2.0)];
    let mut editor = editor_with(a.clone());

    assert!(editor.apply_external_notes(b.clone(), 120.0, 480));
    assert!(editor.apply_external_notes(c.clone(), 120.0, 480));
    assert_eq!(editor.history.undo.len(), 2);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.notes, b);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.notes, a);
}

#[test]
fn retarget_keeps_history() {
    let a = vec![note(60, 0.0)];
    let b = vec![note(62, 1.0)];
    let mut editor = editor_with(a.clone());
    assert!(editor.apply_external_notes(b.clone(), 120.0, 480));

    editor.retarget(2, "Other Pattern".to_owned(), Color32::BLUE);
    assert_eq!(editor.pattern_id, 2);
    assert_eq!(editor.name, "Other Pattern");
    assert_eq!(editor.color, Color32::BLUE);
    assert!(editor.selected.is_none());
    assert_eq!(editor.history.undo.len(), 1);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.notes, a);
}

#[test]
fn undo_does_not_restore_bpm() {
    let mut editor = editor_with(vec![note(60, 0.0)]);
    editor.history.record(editor.snapshot());

    editor.notes = vec![note(64, 2.0)];
    editor.bpm = 90.0;
    editor.ppq = 960;
    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);

    assert_eq!(editor.notes, vec![note(60, 0.0)]);
    assert_eq!(editor.bpm, 90.0);
    assert_eq!(editor.ppq, 480);
}

#[test]
fn external_file_bpm_is_ignored() {
    let notes = vec![note(60, 0.0)];
    let mut editor = editor_with(notes.clone());

    assert!(!editor.apply_external_notes(notes.clone(), 90.0, 480));
    assert_eq!(editor.bpm, 120.0);
    assert!(editor.history.undo.is_empty());

    assert!(editor.apply_external_notes(notes.clone(), 90.0, 960));
    assert_eq!(editor.bpm, 120.0);
    assert_eq!(editor.ppq, 960);
    assert_eq!(editor.history.undo.len(), 1);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.ppq, 480);
    assert_eq!(editor.bpm, 120.0);
}

fn erase_pointer(pos: Pos2, down: bool, released: bool) -> PointerFrame {
    PointerFrame {
        primary_pressed: false,
        primary_released: false,
        primary_down: false,
        secondary_pressed: false,
        secondary_down: down,
        secondary_released: released,
        middle_pressed: false,
        middle_released: false,
        middle_down: false,
        press_pos: Some(pos),
        hover_pos: Some(pos),
        interact_pos: Some(pos),
        modifiers: Modifiers::NONE,
        time: 1.0,
    }
}

fn ch_note(channel: u8, key: u8, start: f64) -> MidiNote {
    MidiNote {
        channel,
        key,
        velocity: 100,
        start,
        length: 1.0,
    }
}

fn press_erase(editor: &mut EditorState, view: View, pos: Pos2) {
    editor.begin_gesture(Gesture::Erase);
    if editor.erase_at(view, pos) {
        editor.gesture_dirty = true;
    } else {
        editor.clear_selection();
    }
}

#[test]
fn stacked_note_right_click_erases_all_in_one_undo() {
    let mut editor = editor_with(vec![
        note(60, 0.0),
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 90,
            start: 0.0,
            length: 1.0,
        },
        note(64, 1.0),
    ]);
    let view = test_view();
    let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

    press_erase(&mut editor, view, pos);
    assert_eq!(editor.notes, vec![note(64, 1.0)]);
    assert!(editor.history.undo.is_empty());
    assert!(editor.end_gesture());
    assert_eq!(editor.history.undo.len(), 1);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.notes.len(), 3);
}

#[test]
fn right_click_empty_space_clears_selection_without_undo() {
    let mut editor = editor_with(vec![note(60, 0.0)]);
    editor.set_selection(vec![0]);
    let view = test_view();
    let pos = Pos2::new(view.x_of(4.0), view.row_top(60) + 2.0);

    press_erase(&mut editor, view, pos);
    assert!(!editor.end_gesture());
    assert!(editor.selection.is_empty());
    assert!(editor.history.undo.is_empty());
    assert_eq!(editor.notes.len(), 1);
}

#[test]
fn held_erase_across_frames_is_one_undo() {
    let mut editor = editor_with(vec![note(100, 0.0), note(102, 1.0), note(104, 2.0)]);
    let view = test_view();
    let p1 = Pos2::new(view.x_of(0.25), view.row_top(100) + 2.0);
    let p2 = Pos2::new(view.x_of(1.25), view.row_top(102) + 2.0);

    press_erase(&mut editor, view, p1);
    assert_eq!(editor.notes.len(), 2);
    assert!(editor.history.undo.is_empty());

    let gesture = editor.gesture.take().expect("erase gesture");
    let (next, changed) = editor.step_gesture(
        gesture,
        &erase_pointer(p2, true, false),
        view,
        Rect::NOTHING,
        Rect::NOTHING,
    );
    assert!(!changed);
    editor.gesture = next;
    assert_eq!(editor.notes.len(), 1);
    assert_eq!(editor.notes[0].key, 104);
    assert!(editor.history.undo.is_empty());

    let gesture = editor.gesture.take().expect("erase gesture");
    let (next, changed) = editor.step_gesture(
        gesture,
        &erase_pointer(p2, false, true),
        view,
        Rect::NOTHING,
        Rect::NOTHING,
    );
    assert!(next.is_none());
    assert!(changed);
    assert_eq!(editor.history.undo.len(), 1);

    let current = editor.snapshot();
    let restored = editor.history.undo(current).unwrap();
    editor.restore_snapshot(restored);
    assert_eq!(editor.notes.len(), 3);
}

#[test]
fn erase_ignores_inactive_channel() {
    let mut editor = editor_with(vec![ch_note(0, 60, 0.0), ch_note(9, 60, 0.0)]);
    editor.selected_channel = 0;
    let view = test_view();
    let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

    press_erase(&mut editor, view, pos);
    assert!(editor.end_gesture());
    assert_eq!(editor.notes.len(), 1);
    assert_eq!(editor.notes[0].channel, 9);
}

#[test]
fn delete_and_move_ignore_inactive_channel() {
    let mut editor = editor_with(vec![ch_note(0, 60, 0.0), ch_note(9, 62, 1.0)]);
    editor.selected_channel = 0;
    editor.set_selection(vec![0, 1]);
    assert!(editor.delete_selection());
    assert_eq!(editor.notes.len(), 1);
    assert_eq!(editor.notes[0].channel, 9);

    let mut editor = editor_with(vec![ch_note(0, 60, 0.0), ch_note(9, 60, 0.0)]);
    editor.selected_channel = 0;
    editor.set_selection(vec![0, 1]);
    let view = test_view();
    editor.begin_move(Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0));
    let gesture = editor.gesture.take().expect("move gesture");
    let moved = Pos2::new(view.x_of(0.25), view.row_top(62) + 2.0);
    let mut pointer = preview_pointer(1.0, moved);
    pointer.primary_pressed = false;
    let _ = editor.step_gesture(gesture, &pointer, view, Rect::NOTHING, Rect::NOTHING);
    assert_eq!(editor.notes[0].channel, 0);
    assert_eq!(editor.notes[0].key, 62);
    assert_eq!(editor.notes[1].channel, 9);
    assert_eq!(editor.notes[1].key, 60);
}

#[test]
fn creation_stamps_selected_channel() {
    let mut editor = editor_with(Vec::new());
    editor.selected_channel = 3;
    let view = test_view();
    let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

    editor.press_grid(view, pos, &preview_pointer(1.0, pos));
    assert_eq!(editor.notes.len(), 1);
    assert_eq!(editor.notes[0].channel, 3);
}

#[test]
fn velocity_bars_only_include_active_channel() {
    let notes = vec![ch_note(0, 60, 0.0), ch_note(9, 60, 0.0)];
    let view = test_view();
    let lane = Rect::from_min_size(Pos2::new(64.0, 400.0), Vec2::new(800.0, 80.0));

    let bars = velocity_bar_rects(&notes, view, lane, 0);
    assert_eq!(bars.len(), 1);
    assert_eq!(bars[0].0, 0);
}

#[test]
fn channel_palette_is_deterministic_and_dims_inactive() {
    assert_eq!(channel_color(0), channel_color(0));
    assert_ne!(channel_color(0), channel_color(9));
    assert_eq!(channel_color(16), channel_color(0));

    let base = channel_color(0);
    let total = |color: Color32| color.r() as u32 + color.g() as u32 + color.b() as u32;
    let active = note_color(base, 100, true, false);
    let inactive = note_color(base, 100, false, false);
    let hovered = note_color(base, 100, true, true);
    assert!(total(inactive) < total(active));
    assert!(total(hovered) > total(active));
}

#[test]
fn articulation_change_reports_action() {
    let mut editor = editor_with(Vec::new());
    editor.set_channels(vec![EditorChannel {
        midi_channel: 2,
        name: "Lead".to_owned(),
        articulation: Articulation::Sustain,
    }]);
    editor.selected_channel = 2;

    assert_eq!(editor.active_channel().map(|channel| channel.name.as_str()), Some("Lead"));
    assert_eq!(
        editor.apply_articulation_change(Articulation::Staccato),
        Some((2, Articulation::Staccato))
    );
    assert_eq!(editor.channels[0].articulation, Articulation::Staccato);
    assert_eq!(editor.apply_articulation_change(Articulation::Staccato), None);

    let action = EditorAction::default();
    assert!(action.articulation.is_none());
}

fn preview_pointer(time: f64, pos: Pos2) -> PointerFrame {
    PointerFrame {
        primary_pressed: true,
        primary_released: false,
        primary_down: true,
        secondary_pressed: false,
        secondary_down: false,
        secondary_released: false,
        middle_pressed: false,
        middle_released: false,
        middle_down: false,
        press_pos: Some(pos),
        hover_pos: Some(pos),
        interact_pos: Some(pos),
        modifiers: Modifiers::NONE,
        time,
    }
}

#[test]
fn preview_emit_is_rate_limited() {
    let mut editor = editor_with(Vec::new());

    editor.emit_preview(60, 100, 1.0);
    assert_eq!(
        editor.preview_queue,
        vec![PreviewNote {
            key: 60,
            velocity: 100,
            sustained: false
        }]
    );

    editor.emit_preview(60, 100, 1.01);
    assert_eq!(editor.preview_queue.len(), 1);

    editor.emit_preview(60, 100, 1.2);
    assert_eq!(editor.preview_queue.len(), 2);
}

#[test]
fn key_press_holds_sustained_preview() {
    let mut editor = editor_with(Vec::new());
    let view = test_view();
    let pos = Pos2::new(view.x_of(0.0), view.row_top(60) + 2.0);

    editor.press_key(view, pos, 1.0);

    assert_eq!(editor.held_key, Some(60));
    assert_eq!(
        editor.preview_queue,
        vec![PreviewNote {
            key: 60,
            velocity: 100,
            sustained: true
        }]
    );
}

#[test]
fn key_release_emits_note_off() {
    let mut editor = editor_with(Vec::new());
    let view = test_view();
    let pos = Pos2::new(view.x_of(0.0), view.row_top(60) + 2.0);

    editor.press_key(view, pos, 1.0);
    editor.preview_off_queue.clear();

    assert!(editor.release_held_key());
    assert_eq!(editor.held_key, None);
    assert_eq!(editor.preview_off_queue, vec![60]);
    assert!(!editor.release_held_key());
    assert_eq!(editor.preview_off_queue, vec![60]);
}

#[test]
fn pressing_another_key_releases_previous() {
    let mut editor = editor_with(Vec::new());
    let view = test_view();
    let pos60 = Pos2::new(view.x_of(0.0), view.row_top(60) + 2.0);
    let pos62 = Pos2::new(view.x_of(0.0), view.row_top(62) + 2.0);

    editor.press_key(view, pos60, 1.0);
    editor.preview_queue.clear();
    editor.preview_off_queue.clear();

    editor.press_key(view, pos62, 1.1);

    assert_eq!(editor.preview_off_queue, vec![60]);
    assert_eq!(editor.held_key, Some(62));
    assert_eq!(
        editor.preview_queue.last(),
        Some(&PreviewNote {
            key: 62,
            velocity: 100,
            sustained: true
        })
    );
}

#[test]
fn held_key_should_release_on_up_or_focus_loss() {
    assert!(held_key_should_release(true, false, true));
    assert!(held_key_should_release(true, true, false));
    assert!(!held_key_should_release(true, true, true));
    assert!(!held_key_should_release(false, false, true));
}

#[test]
fn preview_emits_on_note_creation() {
    let mut editor = editor_with(Vec::new());
    let view = test_view();
    let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

    editor.press_grid(view, pos, &preview_pointer(1.0, pos));
    assert_eq!(editor.notes.len(), 1);
    assert_eq!(
        editor.preview_queue,
        vec![PreviewNote {
            key: 60,
            velocity: 100,
            sustained: false
        }]
    );
}

#[test]
fn preview_emits_on_move_pitch_change() {
    let mut editor = editor_with(vec![note(60, 0.0)]);
    editor.set_selection(vec![0]);
    let view = test_view();
    editor.begin_move(Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0));
    let gesture = editor.gesture.take().expect("move gesture");

    let pos = Pos2::new(view.x_of(0.25), view.row_top(62) + 2.0);
    let mut pointer = preview_pointer(1.0, pos);
    pointer.primary_pressed = false;
    let (next, _) = editor.step_gesture(gesture, &pointer, view, Rect::NOTHING, Rect::NOTHING);

    assert!(next.is_some());
    assert_eq!(editor.notes[0].key, 62);
    assert!(editor
        .preview_queue
        .iter()
        .any(|preview| preview.key == 62));
}

#[test]
fn preview_not_emitted_on_resize() {
    let mut editor = editor_with(vec![note(60, 0.0)]);
    editor.set_selection(vec![0]);
    let view = test_view();
    editor.begin_resize(Pos2::new(view.x_of(0.9), view.row_top(60) + 2.0));
    let gesture = editor.gesture.take().expect("resize gesture");

    let pos = Pos2::new(view.x_of(1.5), view.row_top(60) + 2.0);
    let mut pointer = preview_pointer(1.0, pos);
    pointer.primary_pressed = false;
    editor.step_gesture(gesture, &pointer, view, Rect::NOTHING, Rect::NOTHING);

    assert!(editor.preview_queue.is_empty());
}

#[test]
fn ruler_seek_beat_clamps_negative() {
    let view = test_view();
    assert_eq!(ruler_seek_beat(view, view.grid.left() + 140.0), 2.0);
    assert_eq!(ruler_seek_beat(view, view.grid.left() - 500.0), 0.0);
}

#[test]
fn scrollbar_thumb_round_trips_beat() {
    let track = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(720.0, 8.0));
    let visible = 8.0;
    let total = 40.0;
    for left in [0.0, 5.0, 16.0, 32.0] {
        let thumb = scrollbar_thumb_rect(track, left, visible, total);
        let beat = scrollbar_beat_at_x(track, thumb.center().x, visible, total);
        assert!((beat - left).abs() < 1e-6, "left={left} got {beat}");
    }
}

#[test]
fn scrollbar_thumb_clamps() {
    let track = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(720.0, 8.0));
    let visible = 8.0;
    let total = 40.0;

    let thumb = scrollbar_thumb_rect(track, 999.0, visible, total);
    assert!((thumb.right() - track.right()).abs() < 1e-4);

    let beat = scrollbar_beat_at_x(track, track.right() + 100.0, visible, total);
    assert!((beat - (total - visible)).abs() < 1e-6);

    let drag = scrollbar_beat_from_drag(track, 10.0, -9999.0, visible, total);
    assert_eq!(drag, 0.0);
    let drag = scrollbar_beat_from_drag(track, 10.0, 9999.0, visible, total);
    assert!((drag - (total - visible)).abs() < 1e-6);

    let full = scrollbar_thumb_rect(track, 0.0, 40.0, 8.0);
    assert!((full.width() - track.width()).abs() < 1e-4);
    assert_eq!(scrollbar_beat_at_x(track, track.center().x, 40.0, 8.0), 0.0);
}

#[test]
fn vertical_drag_maps_to_pitch() {
    assert_eq!(key_from_vertical_drag(60, -KEY_HEIGHT * 2.0), 62);
    assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 3.0), 57);
    assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 0.4), 60);
    assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 0.6), 59);
    assert_eq!(key_from_vertical_drag(1, KEY_HEIGHT * 5.0), 0);
    assert_eq!(key_from_vertical_drag(126, -KEY_HEIGHT * 10.0), 127);
}

#[test]
fn snap_helpers_floor_ceil_round() {
    assert_eq!(snap_floor(0.3, 0.25), 0.25);
    assert_eq!(snap_ceil(0.3, 0.25), 0.5);
    assert_eq!(snap_round(0.3, 0.25), 0.25);
    assert_eq!(snap_round(0.4, 0.25), 0.5);
    assert_eq!(snap_floor(0.3, 0.0), 0.3);
    assert_eq!(snap_ceil(0.3, 0.0), 0.3);
    assert_eq!(snap_round(-0.2, 0.25), 0.0);
    assert_eq!(snap_delta_round(-0.3, 0.25), -0.25);
    assert_eq!(snap_delta_round(-0.4, 0.25), -0.5);
    assert_eq!(snap_delta_round(0.3, 0.0), 0.3);
    assert_eq!(snap_label(0.0), "无");
    assert_eq!(snap_label(0.125), "1/32");
    assert_eq!(snap_label(4.0), "1 小节");
}

#[test]
fn slice_note_preserves_velocity_and_drops_slivers() {
    let original = MidiNote {
        channel: 0,
        key: 60,
        velocity: 77,
        start: 1.0,
        length: 2.0,
    };
    let (left, right) = slice_note(&original, 2.0).unwrap();
    assert_eq!(left.start, 1.0);
    assert_eq!(left.length, 1.0);
    assert_eq!(right.start, 2.0);
    assert_eq!(right.length, 1.0);
    assert_eq!(left.velocity, 77);
    assert_eq!(right.velocity, 77);
    assert_eq!(left.key, 60);
    assert_eq!(right.key, 60);

    assert!(slice_note(&original, 1.0).is_none());
    assert!(slice_note(&original, 3.0).is_none());
    assert!(slice_note(&original, 1.0 + SLIVER * 0.5).is_none());
}

#[test]
fn slice_notes_splits_all_spanning_notes() {
    let mut notes = vec![
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 2.0,
        },
        MidiNote {
            channel: 0,
            key: 64,
            velocity: 90,
            start: 2.0,
            length: 1.0,
        },
    ];
    assert!(slice_notes(&mut notes, 1.0));
    assert_eq!(notes.len(), 3);
    assert!(notes.iter().any(|note| note.key == 60
        && (note.start - 0.0).abs() < 1e-9
        && (note.length - 1.0).abs() < 1e-9));
    assert!(notes.iter().any(|note| note.key == 60
        && (note.start - 1.0).abs() < 1e-9
        && (note.length - 1.0).abs() < 1e-9));
    assert!(!slice_notes(&mut notes, 4.0));
}

#[test]
fn glue_merges_touching_notes_on_same_key() {
    let mut notes = vec![
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 1.0,
        },
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 90,
            start: 1.0,
            length: 1.2,
        },
        MidiNote {
            channel: 0,
            key: 64,
            velocity: 80,
            start: 0.0,
            length: 1.0,
        },
    ];
    assert!(glue_notes(&mut notes, &[0, 1]));
    assert_eq!(notes.len(), 2);
    let merged = notes
        .iter()
        .find(|note| note.key == 60)
        .expect("merged note");
    assert!((merged.start - 0.0).abs() < 1e-9);
    assert!((merged.length - 2.2).abs() < 1e-9);
    assert!(notes.iter().any(|note| note.key == 64));
}

#[test]
fn glue_does_not_merge_gaps() {
    let mut notes = vec![
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 1.0,
        },
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 1.5,
            length: 1.0,
        },
    ];
    assert!(!glue_notes(&mut notes, &[0, 1]));
    assert_eq!(notes.len(), 2);
}

#[test]
fn quantize_keeps_positive_length() {
    let mut notes = vec![MidiNote {
        channel: 0,
        key: 60,
        velocity: 100,
        start: 0.1,
        length: 0.1,
    }];
    assert!(quantize_notes(&mut notes, &[0], 0.25));
    assert!((notes[0].start - 0.0).abs() < 1e-9);
    assert!(notes[0].length > 0.0);
    assert!((notes[0].length - 0.25).abs() < 1e-9);
}

#[test]
fn chop_splits_selected_note_at_grid_lines() {
    let mut notes = vec![MidiNote {
        channel: 0,
        key: 60,
        velocity: 100,
        start: 0.0,
        length: 2.0,
    }];
    assert!(chop_notes(&mut notes, &[], 0.5));
    assert_eq!(notes.len(), 4);
    for (index, note) in notes.iter().enumerate() {
        assert!((note.start - index as f64 * 0.5).abs() < 1e-9);
        assert!((note.length - 0.5).abs() < 1e-9);
    }
}

#[test]
fn key_y_roundtrip() {
    let view = test_view();
    for key in [0i32, 1, 60, 127] {
        let y = view.row_top(key) + view.key_height * 0.5;
        assert_eq!(view.key_at(y), key);
    }
}

#[test]
fn hit_test_prefers_topmost_note() {
    let view = test_view();
    let notes = vec![
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 1.0,
        },
        MidiNote {
            channel: 0,
            key: 60,
            velocity: 90,
            start: 0.0,
            length: 1.0,
        },
    ];
    let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);
    assert_eq!(hit_test_note(&notes, view, pos, 0), Some(1));
    assert_eq!(hit_test_note(&notes, view, pos, 9), None);
    let empty = Pos2::new(view.x_of(3.0), view.row_top(60) + 2.0);
    assert_eq!(hit_test_note(&notes, view, empty, 0), None);
}

#[test]
fn note_edge_hit_zone_is_on_the_right() {
    let view = test_view();
    let notes = vec![note(60, 0.0)];
    let rect = view.note_rect(&notes[0]);
    let right = Pos2::new(rect.right() - 2.0, rect.center().y);
    let middle = Pos2::new(rect.center().x - NOTE_EDGE_SLOP, rect.center().y);
    assert_eq!(note_edge_at(&notes, view, right, 0), Some(0));
    assert_eq!(note_edge_at(&notes, view, middle, 0), None);
}

#[test]
fn velocity_maps_full_range() {
    let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(100.0, 100.0));
    assert_eq!(velocity_from_y(lane, lane.top()), 127);
    assert_eq!(velocity_from_y(lane, lane.bottom()), 1);
    assert_eq!(velocity_y(lane, 127), lane.top() + 4.0);
    assert!((velocity_y(lane, 1) - (lane.bottom() - 3.0)).abs() < 1.0);
}

#[test]
fn velocity_hit_uses_full_column_height() {
    let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(100.0, 100.0));
    let bars = vec![(
        0,
        Rect::from_min_max(Pos2::new(20.0, 60.0), Pos2::new(26.0, lane.bottom() - 3.0)),
    )];
    assert_eq!(velocity_hit(&bars, Pos2::new(23.0, 10.0)), Some(0));
    assert_eq!(velocity_hit(&bars, Pos2::new(23.0, 90.0)), Some(0));
    assert_eq!(velocity_hit(&bars, Pos2::new(60.0, 50.0)), None);
}

#[test]
fn selection_mirror_tracks_last_index() {
    let mut editor = editor_with(vec![note(60, 0.0), note(62, 1.0)]);
    editor.set_selection(vec![0, 1]);
    assert_eq!(editor.selected, Some(1));
    editor.toggle_selection(1);
    assert_eq!(editor.selected, Some(0));
    editor.toggle_selection(0);
    assert_eq!(editor.selected, None);
}
