use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Global, TaskExt as _};
use util::ResultExt as _;
use workspace::AppState;

use crate::menus;

const LIMIT: usize = 10;

/// Most recently opened documents first.
#[derive(Default)]
struct RecentDocuments(Vec<PathBuf>);

impl Global for RecentDocuments {}

fn storage_path() -> PathBuf {
    paths::data_dir().join("recent_documents.json")
}

pub fn init(cx: &mut App) {
    let documents = match std::fs::read_to_string(storage_path()) {
        Ok(content) => serde_json::from_str(&content).log_err().unwrap_or_default(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            log::error!("failed to read recent documents: {error}");
            Vec::new()
        }
    };
    cx.set_global(RecentDocuments(documents));
}

pub fn paths(cx: &App) -> &[PathBuf] {
    cx.try_global::<RecentDocuments>()
        .map_or(&[], |recent| recent.0.as_slice())
}

pub fn add(path: &Path, cx: &mut App) {
    cx.add_recent_document(path);
    let documents = &mut cx.default_global::<RecentDocuments>().0;
    if documents.first().map(PathBuf::as_path) == Some(path) {
        return;
    }
    documents.retain(|document| document != path);
    documents.insert(0, path.to_path_buf());
    documents.truncate(LIMIT);
    save(cx);
}

pub fn clear(cx: &mut App) {
    cx.default_global::<RecentDocuments>().0.clear();
    save(cx);
}

fn save(cx: &mut App) {
    cx.defer(menus::set_menus);
    let content = match serde_json::to_string_pretty(paths(cx)) {
        Ok(content) => content,
        Err(error) => {
            log::error!("failed to serialize recent documents: {error}");
            return;
        }
    };
    let fs = AppState::global(cx).fs.clone();
    cx.background_spawn(async move { fs.atomic_write(storage_path(), content).await })
        .detach_and_log_err(cx);
}
