#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor;
mod files;
mod music;
mod timeline;

use editor::{Edit, Editor, Preview, TrackId, View};
use std::sync::Mutex;
use tauri::State;

#[tauri::command]
fn viewport(
    editor: State<'_, Mutex<Editor>>,
    files: State<'_, files::Files>,
    from: u32,
    through: u32,
    cursor: Option<u32>,
    track_id: TrackId,
    edit: Option<Edit>,
) -> Result<View, String> {
    let mut editor = editor.lock().map_err(|_| "Editor state is unavailable.")?;
    if through < from
        || through - from > 512
        || through > 16_896
        || cursor.is_some_and(|at| at > 16_384)
    {
        return Err("Invalid viewport.".into());
    }
    let mut meter_anchor = None;
    let mut edited_note = None;
    let mut transposition = None;
    if let Some(edit) = edit {
        if files.busy() {
            return Err("A file operation is in progress.".into());
        }
        if let Edit::MoveEvent {
            lane: timeline::METER,
            to,
            ..
        } = &edit
        {
            meter_anchor = editor.anchor_at(*to);
        }
        let target = match &edit {
            Edit::InsertNote { at, .. } => Some(*at),
            Edit::UpdateNote { start, .. } => Some(*start),
            Edit::SetNotePron { at, .. } => Some(*at),
            _ => None,
        };
        transposition = editor.edit_on_track(edit, track_id)?;
        edited_note = target.and_then(|at| editor.note_at(track_id, at));
    }
    let at = edited_note
        .as_ref()
        .map_or(cursor.unwrap_or(from), |note| note.start);
    let mut view = editor.view_track(from, through, at, track_id)?;
    view.meter_move_target = meter_anchor.and_then(|id| editor.anchor_position(id));
    view.edited_note = edited_note;
    view.transposition = transposition;
    Ok(view)
}

#[tauri::command]
fn playback(editor: State<'_, Mutex<Editor>>, start: u32) -> Result<Preview, String> {
    Ok(editor
        .lock()
        .map_err(|_| "Editor state is unavailable.")?
        .preview_from(start))
}

#[tauri::command]
fn restart_app(app: tauri::AppHandle) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err(
            "Full restart is not available in dev mode. Stop the dev process and run `pnpm tauri dev` again."
                .into(),
        );
    }
    app.restart()
}

fn main() {
    let editor = Editor::default();
    tauri::Builder::default()
        .manage(files::Files::new(&editor))
        .manage(Mutex::new(editor))
        .invoke_handler(tauri::generate_handler![
            viewport,
            playback,
            restart_app,
            files::open_project,
            files::save_project
        ])
        .run(tauri::generate_context!())
        .expect("failed to run desktop");
}
