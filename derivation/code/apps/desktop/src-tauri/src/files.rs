use crate::editor::Editor;
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tauri::{State, Window};

const MAX_PROJECT_BYTES: u64 = 16 * 1024 * 1024;

pub struct Files {
    active: AtomicBool,
    saved: Mutex<Saved>,
}

struct Saved {
    path: Option<PathBuf>,
    bytes: Vec<u8>,
}

impl Files {
    pub fn new(editor: &Editor) -> Self {
        Self {
            active: AtomicBool::new(false),
            saved: Mutex::new(Saved {
                path: None,
                bytes: editor.encode().expect("empty project serializes"),
            }),
        }
    }

    pub fn busy(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    fn begin(&self) -> Result<FileOperation<'_>, String> {
        self.active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "Another file operation is in progress.")?;
        Ok(FileOperation(&self.active))
    }

    fn record(&self, path: PathBuf, bytes: Vec<u8>, window: &Window) -> Result<FileResult, String> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Project")
            .to_owned();
        *self
            .saved
            .lock()
            .map_err(|_| "File state is unavailable.")? = Saved {
            path: Some(path),
            bytes,
        };
        let title_updated = window.set_title(&format!("{name} — Derivation")).is_ok();
        Ok(FileResult::Done {
            name,
            title_updated,
        })
    }
}

struct FileOperation<'a>(&'a AtomicBool);
impl Drop for FileOperation<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FileResult {
    Confirm,
    Cancelled,
    Done { name: String, title_updated: bool },
}

fn chooser(window: &Window) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
        .set_parent(window)
        .add_filter("Derivation project", &["derivation"])
}

fn read_project(path: &Path) -> Result<Editor, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_PROJECT_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Could not read project: {error}"))?;
    if bytes.len() as u64 > MAX_PROJECT_BYTES {
        return Err("Project exceeds 16 MiB.".into());
    }
    Editor::decode(&bytes)
}

fn write_project(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[tauri::command]
pub async fn open_project(
    window: Window,
    files: State<'_, Files>,
    editor: State<'_, Mutex<Editor>>,
    discard: bool,
) -> Result<FileResult, String> {
    let _operation = files.begin()?;
    if !discard {
        let bytes = editor
            .lock()
            .map_err(|_| "Editor state is unavailable.")?
            .encode()?;
        if bytes
            != files
                .saved
                .lock()
                .map_err(|_| "File state is unavailable.")?
                .bytes
        {
            return Ok(FileResult::Confirm);
        }
    }
    let Some(handle) = chooser(&window).set_title("Open project").pick_file().await else {
        return Ok(FileResult::Cancelled);
    };
    let path = handle.path().to_owned();
    let source = path.clone();
    let (loaded, canonical) = tauri::async_runtime::spawn_blocking(move || {
        let loaded = read_project(&source)?;
        let canonical = loaded.encode()?;
        Ok::<_, String>((loaded, canonical))
    })
    .await
    .map_err(|error| error.to_string())??;
    *editor.lock().map_err(|_| "Editor state is unavailable.")? = loaded;
    files.record(path, canonical, &window)
}

#[tauri::command]
pub async fn save_project(
    window: Window,
    files: State<'_, Files>,
    editor: State<'_, Mutex<Editor>>,
    save_as: bool,
) -> Result<FileResult, String> {
    let _operation = files.begin()?;
    let current = files
        .saved
        .lock()
        .map_err(|_| "File state is unavailable.")?
        .path
        .clone();
    let path = match (&current, save_as) {
        (Some(path), false) => path.clone(),
        _ => {
            let mut dialog = chooser(&window).set_title("Save project");
            let name = current
                .as_ref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str());
            dialog = dialog.set_file_name(name.unwrap_or("Untitled.derivation"));
            let Some(handle) = dialog.save_file().await else {
                return Ok(FileResult::Cancelled);
            };
            handle.path().to_owned()
        }
    };
    let bytes = editor
        .lock()
        .map_err(|_| "Editor state is unavailable.")?
        .encode()?;
    if bytes.len() as u64 > MAX_PROJECT_BYTES {
        return Err("Project exceeds 16 MiB.".into());
    }
    let destination = path.clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        write_project(&destination, &bytes)
            .map_err(|error| format!("Could not save project: {error}"))?;
        Ok::<_, String>(bytes)
    })
    .await
    .map_err(|error| error.to_string())??;
    files.record(path, bytes, &window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_replaces_project_at_unicode_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("作曲テスト.derivation");
        let mut editor = Editor::default();
        write_project(&path, &editor.encode().unwrap()).unwrap();
        editor
            .edit(crate::editor::Edit::SetInitialTempo { value: 123 })
            .unwrap();
        let bytes = editor.encode().unwrap();
        write_project(&path, &bytes).unwrap();
        assert_eq!(read_project(&path).unwrap().encode().unwrap(), bytes);
    }
}
