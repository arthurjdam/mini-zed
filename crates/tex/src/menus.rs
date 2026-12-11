use gpui::{App, Menu, MenuItem, OsAction};
use workspace::MultiWorkspace;
use zed_actions::Quit;

use crate::{
    ActivateWindow, ClearRecentDocuments, CycleWindows, CycleWindowsBackward, Hide, HideOthers,
    NewDocument, OpenDefaultKeymap, OpenDefaultSettings, OpenKeymap, OpenRecentDocument,
    OpenSettings, ReopenClosedWindow, ShowAll, recent_documents,
    window::{Minimize, ToggleFullScreen, Zoom},
};

pub fn set_menus(cx: &mut App) {
    let menus = app_menus(cx);
    cx.set_menus(menus);
}

fn app_menus(cx: &mut App) -> Vec<Menu> {
    let mut window_items = vec![
        MenuItem::action("Minimize", Minimize),
        MenuItem::action("Zoom", Zoom),
        MenuItem::action("Toggle Full Screen", ToggleFullScreen),
        MenuItem::separator(),
        MenuItem::action("Cycle Through Windows", CycleWindows),
        MenuItem::action("Cycle Backwards Through Windows", CycleWindowsBackward),
    ];
    let documents = open_documents(cx);
    if !documents.is_empty() {
        window_items.push(MenuItem::separator());
        window_items.extend(
            documents
                .into_iter()
                .map(|(title, window_id)| MenuItem::action(title, ActivateWindow { window_id })),
        );
    }

    vec![
        Menu::new("Tex").items([
            MenuItem::submenu(Menu::new("Settings").items([
                MenuItem::action("Open Settings", OpenSettings),
                MenuItem::action("Open Default Settings", OpenDefaultSettings),
                MenuItem::separator(),
                MenuItem::action("Open Keymap", OpenKeymap),
                MenuItem::action("Open Default Key Bindings", OpenDefaultKeymap),
                MenuItem::separator(),
                MenuItem::action(
                    "Select Theme…",
                    zed_actions::theme_selector::Toggle::default(),
                ),
            ])),
            MenuItem::separator(),
            #[cfg(target_os = "macos")]
            MenuItem::os_submenu("Services", gpui::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Tex", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Tex", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New", NewDocument),
            MenuItem::action("Open…", workspace::OpenFiles),
            MenuItem::submenu(open_recent_menu(cx)),
            MenuItem::action("Reopen Closed Window", ReopenClosedWindow),
            MenuItem::separator(),
            MenuItem::action("Save", workspace::Save { save_intent: None }),
            MenuItem::action("Save As…", workspace::SaveAs),
            MenuItem::action("Revert", workspace::Reload),
            MenuItem::separator(),
            MenuItem::action("Close", workspace::CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", editor::actions::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", editor::actions::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", editor::actions::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", editor::actions::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", editor::actions::Paste, OsAction::Paste),
            MenuItem::os_action(
                "Select All",
                editor::actions::SelectAll,
                OsAction::SelectAll,
            ),
            MenuItem::separator(),
            MenuItem::action("Find", zed_actions::buffer_search::Deploy::find()),
            MenuItem::action(
                "Find and Replace",
                zed_actions::buffer_search::Deploy::replace(),
            ),
            MenuItem::action("Find Next", search::SelectNextMatch),
            MenuItem::action("Find Previous", search::SelectPreviousMatch),
            MenuItem::separator(),
            MenuItem::action(
                "Toggle Line Comment",
                editor::actions::ToggleComments::default(),
            ),
        ]),
        Menu::new("Selection").items([
            MenuItem::action(
                "Add Cursor Above",
                editor::actions::AddSelectionAbove::default(),
            ),
            MenuItem::action(
                "Add Cursor Below",
                editor::actions::AddSelectionBelow::default(),
            ),
            MenuItem::action(
                "Select Next Occurrence",
                editor::actions::SelectNext {
                    replace_newest: false,
                },
            ),
            MenuItem::action("Select All Occurrences", editor::actions::SelectAllMatches),
            MenuItem::separator(),
            MenuItem::action("Move Line Up", editor::actions::MoveLineUp),
            MenuItem::action("Move Line Down", editor::actions::MoveLineDown),
            MenuItem::action("Duplicate Selection", editor::actions::DuplicateLineDown),
        ]),
        Menu::new("View").items([
            MenuItem::action(
                "Zoom In",
                zed_actions::IncreaseBufferFontSize { persist: false },
            ),
            MenuItem::action(
                "Zoom Out",
                zed_actions::DecreaseBufferFontSize { persist: false },
            ),
            MenuItem::action(
                "Reset Zoom",
                zed_actions::ResetBufferFontSize { persist: false },
            ),
            MenuItem::separator(),
            MenuItem::action("Toggle Soft Wrap", editor::actions::ToggleSoftWrap),
            MenuItem::action("Toggle Line Numbers", editor::actions::ToggleLineNumbers),
            MenuItem::action("Toggle Indent Guides", editor::actions::ToggleIndentGuides),
            MenuItem::action("Fold", editor::actions::Fold),
            MenuItem::action("Unfold", editor::actions::UnfoldLines),
            MenuItem::separator(),
            MenuItem::action("Toggle Vim Mode", vim::ToggleVimMode),
        ]),
        Menu::new("Go").items([
            MenuItem::action("Command Palette…", zed_actions::command_palette::Toggle),
            MenuItem::action("Go to Line/Column…", editor::actions::ToggleGoToLine),
        ]),
        Menu::new("Window").items(window_items),
    ]
}

/// Returns the title and id of every document window, in a stable order.
fn open_documents(cx: &mut App) -> Vec<(String, u64)> {
    let mut documents = cx
        .windows()
        .into_iter()
        .filter_map(|window| {
            let window = window.downcast::<MultiWorkspace>()?;
            let title = window
                .read(cx)
                .ok()?
                .workspace()
                .read(cx)
                .active_item(cx)
                .map(|item| item.tab_content_text(0, cx).to_string())
                .unwrap_or_else(|| "Untitled".to_string());
            Some((title, window.window_id().as_u64()))
        })
        .collect::<Vec<_>>();
    documents.sort();
    documents
}

fn open_recent_menu(cx: &App) -> Menu {
    let mut items = recent_documents::paths(cx)
        .iter()
        .map(|path| {
            let title = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            MenuItem::action(title, OpenRecentDocument { path: path.clone() })
        })
        .collect::<Vec<_>>();
    if !items.is_empty() {
        items.push(MenuItem::separator());
    }
    items.push(MenuItem::action("Clear Menu", ClearRecentDocuments));
    Menu::new("Open Recent").items(items)
}
