use futures::{StreamExt as _, channel::mpsc};
use gpui::{App, KeyBinding, Task};
use settings::{KeybindSource, KeymapFile, KeymapFileLoadResult, Settings as _, SettingsStore};
use vim_mode_setting::VimModeSetting;

use crate::menus;

#[cfg(target_os = "macos")]
const TEX_KEYMAP_PATH: &str = "keymaps/tex-macos.json";
#[cfg(not(target_os = "macos"))]
const TEX_KEYMAP_PATH: &str = "keymaps/tex-linux.json";

/// The user's key bindings as last loaded, so they can be re-applied when the
/// built-in bindings change (for example when vim mode is toggled).
#[derive(Default)]
struct UserKeyBindings(Vec<KeyBinding>);

impl gpui::Global for UserKeyBindings {}

pub fn init(
    mut user_keymap_rx: mpsc::UnboundedReceiver<String>,
    user_keymap_watcher: Task<()>,
    cx: &mut App,
) {
    cx.set_global(UserKeyBindings::default());
    load_keymaps(cx);

    let mut vim_enabled = VimModeSetting::get_global(cx).0;
    cx.observe_global::<SettingsStore>(move |cx| {
        let now_enabled = VimModeSetting::get_global(cx).0;
        if now_enabled != vim_enabled {
            vim_enabled = now_enabled;
            load_keymaps(cx);
        }
    })
    .detach();

    cx.spawn(async move |cx| {
        let _user_keymap_watcher = user_keymap_watcher;
        while let Some(content) = user_keymap_rx.next().await {
            cx.update(|cx| {
                let key_bindings = match KeymapFile::load(&content, cx) {
                    KeymapFileLoadResult::Success { key_bindings } => key_bindings,
                    KeymapFileLoadResult::SomeFailedToLoad {
                        key_bindings,
                        error_message,
                    } => {
                        log::error!("some user key bindings failed to load: {error_message}");
                        key_bindings
                    }
                    KeymapFileLoadResult::JsonParseFailure { error } => {
                        log::error!("failed to parse the user keymap: {error}");
                        return;
                    }
                };
                cx.set_global(UserKeyBindings(key_bindings));
                load_keymaps(cx);
            });
        }
    })
    .detach();
}

fn load_keymaps(cx: &mut App) {
    cx.clear_key_bindings();
    bind_asset(settings::DEFAULT_KEYMAP_PATH, KeybindSource::Default, cx);
    bind_asset(TEX_KEYMAP_PATH, KeybindSource::Default, cx);
    if VimModeSetting::get_global(cx).0 {
        bind_asset(settings::VIM_KEYMAP_PATH, KeybindSource::Vim, cx);
    }
    bind_asset(
        settings::SPECIFIC_OVERRIDES_KEYMAP_PATH,
        KeybindSource::Default,
        cx,
    );

    let mut user_key_bindings = cx.global::<UserKeyBindings>().0.clone();
    for key_binding in &mut user_key_bindings {
        key_binding.set_meta(KeybindSource::User.meta());
    }
    cx.bind_keys(user_key_bindings);

    menus::set_menus(cx);
    cx.set_dock_menu(vec![gpui::MenuItem::action(
        "New Document",
        crate::NewDocument,
    )]);
}

fn bind_asset(asset_path: &str, source: KeybindSource, cx: &mut App) {
    // Zed's default keymaps still bind actions from features Tex leaves out;
    // those bindings are skipped and the rest are kept.
    match KeymapFile::load_asset_allow_partial_failure(asset_path, cx) {
        Ok(mut key_bindings) => {
            for key_binding in &mut key_bindings {
                key_binding.set_meta(source.meta());
            }
            cx.bind_keys(key_bindings);
        }
        Err(error) => log::error!("failed to load {asset_path}: {error:#}"),
    }
}
